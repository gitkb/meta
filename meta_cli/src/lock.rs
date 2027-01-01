//! `meta lock` and `meta unlock`: a cooperative read-only lock for primary
//! checkouts.
//!
//! It is not a security boundary: root and `chmod` bypass it, Windows leaves
//! directories writable, and `.git` stays writable so git keeps working.
//! Each selected repo is handled on its own; one failing does not stop the
//! others, and the command exits nonzero if any failed.

use crate::invoke;
use crate::report::Report;
use crate::Cli;
use anyhow::Result;
use meta_core::primary_lock::{self, Outcome, Status};
use meta_core::repo_filter::repo_path;
use meta_plugin::display::{escape, escape_lines};
use meta_plugin::{errln, outln, ErrorCode, ErrorInfo, ProjectResult, Skipped, Warning};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Arguments for `meta lock`
#[derive(clap::Args)]
#[command(after_help = "Examples:\n  meta lock\n  meta --dry-run lock\n  \
                        meta lock --status\n  meta --json lock --status\n  meta unlock\n\n\
                        A linked worktree checkout (`.git` is a file) is skipped: \
                        run `meta --primary lock` from the primary workspace to lock it.")]
pub struct LockArgs {
    /// Show each selected checkout's lock state without changing anything
    #[arg(long)]
    pub status: bool,
}

/// What the command is doing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Lock,
    Unlock,
    Status,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Action::Lock => "lock",
            Action::Unlock => "unlock",
            Action::Status => "status",
        }
    }
}

/// One repo's row in `--json`.
#[derive(Serialize)]
struct Row {
    action: &'static str,
    status: &'static str,
    dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    locked_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    directories: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<usize>,
}

impl Row {
    fn new(action: Action, status: &'static str, dry_run: bool) -> Self {
        Row {
            action: action.name(),
            status,
            dry_run,
            reason: None,
            locked_at: None,
            files: None,
            directories: None,
            changed: None,
        }
    }
}

/// `meta lock`, or `meta lock --status` when `status_only`.
pub fn lock(cli: &Cli, status_only: bool, report: &mut Report) -> Result<()> {
    let action = match status_only {
        true => Action::Status,
        false => Action::Lock,
    };
    run(cli, action, report)
}

/// `meta unlock`.
pub fn unlock(cli: &Cli, report: &mut Report) -> Result<()> {
    run(cli, Action::Unlock, report)
}

fn run(cli: &Cli, action: Action, report: &mut Report) -> Result<()> {
    let start = cli.start_dir()?;
    let target = invoke::target(cli, &start)?;
    let text = !cli.json;
    let dry_run = cli.dry_run;
    for repo in &target.repos {
        let project = repo_path(&repo.dir, &target.root);
        if let Some(reason) = primary_lock::skip_reason(&repo.dir) {
            skip(
                report, text, cli.silent, action, &project, &repo.dir, &reason, dry_run,
            );
            continue;
        }
        match action {
            Action::Status => {
                let status = primary_lock::status(&repo.dir);
                show_status(
                    report, text, cli.silent, &project, &repo.dir, status, dry_run,
                )?;
            }
            Action::Lock | Action::Unlock => {
                let worktree_root = match worktree_root_for(&repo.dir, cli.config.as_ref()) {
                    Ok(root) => root,
                    Err(error) => {
                        fail(
                            report,
                            text,
                            &project,
                            &repo.dir,
                            ErrorInfo::new(ErrorCode::Failed, format!("{error:#}")),
                        );
                        continue;
                    }
                };
                let outcome = match action {
                    Action::Lock => primary_lock::lock(&repo.dir, Some(&worktree_root), dry_run),
                    _ => primary_lock::unlock(&repo.dir, Some(&worktree_root), dry_run),
                };
                match outcome {
                    Ok(Outcome::Skipped { reason }) => skip(
                        report, text, cli.silent, action, &project, &repo.dir, &reason, dry_run,
                    ),
                    Ok(Outcome::Applied { status, sweep }) => {
                        if text {
                            let verb = match (action, dry_run) {
                                (Action::Lock, true) => "would lock",
                                (Action::Lock, false) => "locked",
                                (Action::Unlock, true) => "would unlock",
                                (Action::Unlock, false) => "unlocked",
                                (Action::Status, _) => "status",
                            };
                            outln!(
                                "{}: {} ({} files, {} directories, {} changed)",
                                escape(&project),
                                verb,
                                sweep.files,
                                sweep.directories,
                                sweep.changed
                            )?;
                        }
                        let mut row = Row::new(action, status.name(), dry_run);
                        row.locked_at = status.locked_at();
                        row.files = Some(sweep.files);
                        row.directories = Some(sweep.directories);
                        row.changed = Some(sweep.changed);
                        report
                            .results
                            .push(ProjectResult::record(project, row).at(&repo.dir));
                    }
                    Err(error) => fail(
                        report,
                        text,
                        &project,
                        &repo.dir,
                        ErrorInfo::new(ErrorCode::Failed, format!("{error:#}")),
                    ),
                }
            }
        }
    }
    let failures: Vec<ErrorInfo> = report
        .results
        .iter()
        .filter_map(|row| row.error.clone())
        .collect();
    if let Some(first) = failures.first() {
        let error = match failures.len() {
            1 => first.clone(),
            count => ErrorInfo::new(
                first.code,
                format!("{count} of {} repos failed", target.repos.len()),
            ),
        };
        report.fail(error, text);
    }
    Ok(())
}

/// The worktree root of the workspace `repo` belongs to, so the walk can
/// exclude it when it lies inside the checkout.
fn worktree_root_for(repo: &Path, config: Option<&PathBuf>) -> Result<PathBuf> {
    let workspace = meta_core::config::Workspace::find(repo, config)?;
    let owner = workspace.as_ref().map(meta_core::worktree::owner);
    meta_core::worktree::resolve_worktree_root(owner.as_ref(), repo)
}

/// Report a checkout that is not lockable.
#[expect(
    clippy::too_many_arguments,
    reason = "the report, output flags, checkout and reason"
)]
fn skip(
    report: &mut Report,
    text: bool,
    silent: bool,
    action: Action,
    project: &str,
    dir: &Path,
    reason: &str,
    dry_run: bool,
) {
    let mut row = Row::new(action, "skipped", dry_run);
    row.reason = Some(reason.to_string());
    report
        .results
        .push(ProjectResult::record(project, row).at(dir));
    report.skipped.push(Skipped {
        project: project.to_string(),
        reason: reason.to_string(),
        quiet: false,
    });
    if text && !silent {
        errln!("skipped: {} ({})", escape(project), escape(reason));
    }
}

/// Report `meta lock --status` for a lockable checkout.
fn show_status(
    report: &mut Report,
    text: bool,
    silent: bool,
    project: &str,
    dir: &Path,
    status: Status,
    dry_run: bool,
) -> Result<()> {
    if let Status::Skipped { reason } = &status {
        skip(
            report,
            text,
            silent,
            Action::Status,
            project,
            dir,
            reason,
            dry_run,
        );
        return Ok(());
    }
    if matches!(status, Status::Locked { locked_at: None }) {
        let message = "lock marker is not readable (missing version or locked_at)";
        if text {
            meta_plugin::out::warn(format!("{}: {}", escape(project), escape(message)));
        }
        report.warnings.push(Warning::about(project, message));
    }
    if text {
        match &status {
            Status::Locked { .. } => outln!("{}: locked", escape(project))?,
            Status::Unlocked => outln!("{}: unlocked", escape(project))?,
            Status::Skipped { .. } => {}
        }
    }
    let mut row = Row::new(Action::Status, status.name(), dry_run);
    row.locked_at = status.locked_at();
    report
        .results
        .push(ProjectResult::record(project, row).at(dir));
    Ok(())
}

/// Report a failed checkout; the rest of the selection goes on.
fn fail(report: &mut Report, text: bool, project: &str, dir: &Path, error: ErrorInfo) {
    if text {
        errln!("{}: {}", escape(project), escape_lines(&error.message));
    }
    report
        .results
        .push(ProjectResult::error(project, error).at(dir));
}
