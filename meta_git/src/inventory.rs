//! Strict realized worktree membership shared by the host and Git plugin.
use crate::gitdir;
use anyhow::{Context, Result};
use meta_plugin::display::{escape, escape_path};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Realized membership without branch, dirty-state or ahead/behind probes.
/// This uses the same strict bounded traversal and Git backlink validation as
/// recursive status, but never launches Git. Consumers can observe Git once.
#[derive(Debug, Clone, Serialize)]
pub struct WorktreeMemberInfo {
    pub alias: String,
    pub path: PathBuf,
    pub source_path: PathBuf,
}

/// The set, resolved, that meta-git's record says the checkout at `dir` was
/// made for; `None` without a record, or when the set is gone.
fn recorded_set(dir: &Path) -> Result<Option<PathBuf>> {
    Ok(crate::set_record::member(dir)?.and_then(|(_, record)| record.set.canonicalize().ok()))
}

/// Which checkouts in a set are its members. `.git` and a nested
/// `.worktrees` hold none. Under another hidden directory, only a checkout
/// meta's record says it made for this set counts: a project may live at
/// `.deps/x`, but a tool's own worktrees (`.claude/worktrees/x`) are not the
/// set's.
pub struct ScannedDirs {
    set: PathBuf,
}

impl ScannedDirs {
    /// Resolve the root used for hidden member checks.
    pub fn of(task_dir: &Path) -> Self {
        ScannedDirs {
            set: task_dir
                .canonicalize()
                .unwrap_or_else(|_| task_dir.to_path_buf()),
        }
    }

    /// Whether to look for members inside `dir`.
    pub fn searched(dir: &Path) -> bool {
        dir.file_name()
            .is_none_or(|name| name != ".git" && name != meta_plugin::sets::WORKTREES_DIR)
    }

    /// Whether the checkout at `dir`, inside the set at `root`, is a member.
    pub fn member(&self, root: &Path, dir: &Path) -> Result<bool> {
        let hidden = dir.strip_prefix(root).is_ok_and(|place| {
            place
                .components()
                .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        });
        Ok(!hidden || recorded_set(dir)?.as_ref() == Some(&self.set))
    }
}

/// Every member of the set at `task_dir`, nested ones too, where a
/// traversal error is fatal. Under a hidden directory only checkouts meta
/// recorded in this set count (see `ScannedDirs`); directory symlinks are not
/// followed, so traversal never leaves the set. A finite entry budget
/// prevents unbounded scans of generated directory trees.
pub fn discover_worktree_members_strict(task_dir: &Path) -> Result<Vec<WorktreeMemberInfo>> {
    strict_members(task_dir, 2_000_000)
}

fn strict_members(task_dir: &Path, budget: usize) -> Result<Vec<WorktreeMemberInfo>> {
    let mut repos = Vec::new();
    let scanned = ScannedDirs::of(task_dir);
    let entries = walkdir::WalkDir::new(task_dir)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0
                || (entry.file_name() != meta_plugin::sets::WORKTREES_DIR
                    && (entry.file_type().is_file() || entry.file_name() != ".git"))
        });
    let mut count = 0;
    for entry in entries {
        // walkdir's error names the path it failed on: kept on one line
        let entry = entry.map_err(|e| {
            anyhow::anyhow!(
                "Cannot scan worktree {}: {}",
                escape_path(task_dir),
                escape(&e.to_string())
            )
        })?;
        // The walk already reads every directory. Inspect its gitfile only
        // when the directory listing has a candidate, avoiding one failed
        // metadata lookup per unrelated directory. Preserve the entry budget
        // that excluded .git markers and never descend into .git directories.
        if entry.depth() == 0 || entry.file_name() != ".git" {
            count += 1;
            anyhow::ensure!(
                count <= budget,
                "Recursive worktree discovery exceeded {budget} entries"
            );
        }
        if entry.depth() == 0
            || !entry.file_type().is_file()
            || !entry.file_name().eq_ignore_ascii_case(".git")
        {
            continue;
        }
        // Use the filesystem's own case rules, and recheck without following
        // symlinks before reading any candidate returned by the walk.
        let path = entry
            .path()
            .parent()
            .context("Missing checkout directory")?;
        let git_file = path.join(".git");
        let metadata = match git_file.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Cannot inspect {}", escape_path(&git_file)))
            }
        };
        if !metadata.is_file()
            || !scanned
                .member(task_dir, path)
                .with_context(|| format!("Cannot verify membership of {}", escape_path(path)))?
        {
            continue;
        }
        // A gitfile or record may contain private paths. Give callers a
        // checkout-specific outer diagnostic without echoing those fields.
        let (_, target) = gitdir::linked_with_target(path).with_context(|| {
            format!("Cannot validate linked checkout {}", escape_path(&git_file))
        })?;
        let source_path = source_from_target(path, target)
            .with_context(|| format!("Cannot resolve source of {}", escape_path(path)))?;
        let alias = if path == task_dir {
            ".".to_string()
        } else {
            path.strip_prefix(task_dir)?.to_string_lossy().to_string()
        };
        repos.push(WorktreeMemberInfo {
            alias,
            path: path.to_path_buf(),
            source_path,
        });
    }
    repos.sort_by(|a, b| a.alias.cmp(&b.alias));
    // A case-sensitive directory can contain both .git and .GIT.
    repos.dedup_by(|a, b| a.path == b.path);
    Ok(repos)
}

/// The checkout the linked worktree at `checkout` was made from: the
/// directory above the git directory that holds its admin directory
/// (`<repo>/.git/worktrees/<id>`). An absolute `gitdir:` is taken as written.
pub fn source_repo(checkout: &Path) -> Result<PathBuf> {
    let target = gitdir::read_gitfile(checkout)?
        .with_context(|| format!("{} has no .git file", escape_path(checkout)))?;
    source_from_target(checkout, target)
}

fn source_from_target(checkout: &Path, target: PathBuf) -> Result<PathBuf> {
    let admin = if target.is_absolute() {
        target
    } else {
        checkout
            .join(&target)
            .canonicalize()
            .with_context(|| format!("Cannot resolve gitdir of {}", escape_path(checkout)))?
    };
    admin
        .ancestors()
        .nth(3)
        .map(Path::to_path_buf)
        .with_context(|| {
            format!(
                "Cannot derive source repo from gitdir: {}",
                escape_path(&admin)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_inventory_uses_the_validated_gitfile_for_source_identity() {
        let sandbox = meta_plugin::testing::isolated!();
        let root = sandbox.work().join("set");
        let source = sandbox.work().join("source");
        sandbox.repo(&source);
        sandbox.git(
            &source,
            &["worktree", "add", "-qb", "example", root.to_str().unwrap()],
        );
        let admin = gitdir::linked(&root).unwrap().admin;
        let marker = root.join(".git");
        // Git and the sandbox can spell the same Windows path differently.
        let relative = Path::new("../source/.git/worktrees").join(admin.file_name().unwrap());
        assert_eq!(
            root.join(&relative).canonicalize().unwrap(),
            admin.canonicalize().unwrap()
        );
        std::fs::write(&marker, format!("gitdir: {}\n", relative.display())).unwrap();
        let members = discover_worktree_members_strict(&root).unwrap();
        assert_eq!(members[0].source_path, source.canonicalize().unwrap());

        let (_, validated) = gitdir::linked_with_target(&root).unwrap();
        std::fs::write(&marker, "gitdir: ../other/.git/worktrees/set\n").unwrap();
        assert_eq!(
            source_from_target(&root, validated).unwrap(),
            members[0].source_path
        );
        assert!(discover_worktree_members_strict(&root).is_err());

        std::fs::write(&marker, format!("gitdir: {}\n", admin.display())).unwrap();
        std::fs::write(admin.join("gitdir"), source.join(".git").to_str().unwrap()).unwrap();
        assert!(discover_worktree_members_strict(&root).is_err());
    }

    #[test]
    fn strict_budget_counts_entries_but_excludes_git_and_nested_sets() {
        let sandbox = meta_plugin::testing::isolated!();
        let root = sandbox.work().join("set");
        sandbox.repo(&sandbox.work().join("source"));
        sandbox.git(
            &sandbox.work().join("source"),
            &["worktree", "add", "-qb", "example", root.to_str().unwrap()],
        );

        std::fs::create_dir_all(root.join(".worktrees/another")).unwrap();
        let budget = std::fs::read_dir(&root)
            .unwrap()
            .filter(|e| ScannedDirs::searched(&e.as_ref().unwrap().path()))
            .count()
            + 1;
        assert_eq!(strict_members(&root, budget).unwrap().len(), 1);
        std::fs::write(root.join("extra"), "one over").unwrap();
        assert!(strict_members(&root, budget)
            .unwrap_err()
            .to_string()
            .contains("exceeded"));
    }
}
