//! What a `meta git` line acts on, through real meta, the real meta-git and
//! real sets: the scope and set the host sends, whether the provider check
//! runs, and whether meta's filters are refused. Two spellings of one
//! command act alike.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers: a panic is a failed test, and tests start the programs they test"
)]
// Unix only: the plugin log is a shell script around meta-git
#![cfg(unix)]

use meta_plugin::testing::{script, text, Sandbox};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

/// A workspace with projects `a` and `b`, set `s` of both made by meta-git,
/// set `j` made by another provider (jj), and a `meta-git` first on PATH
/// that logs each start and request, then runs the real one.
struct Table {
    sandbox: Sandbox,
    ws: PathBuf,
    log: PathBuf,
    bin: PathBuf,
}

impl Table {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let ws = sandbox
            .workspace(&sandbox.work().join("ws"))
            .repo("a")
            .repo("b")
            .build();
        let log = sandbox.work().join("log");
        let bin = sandbox.work().join("bin");
        fs::create_dir_all(&log).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let real = Path::new(env!("CARGO_BIN_EXE_meta"))
            .with_file_name("meta-git")
            .display()
            .to_string();
        let wrapper = bin.join("meta-git");
        script(
            &wrapper,
            &format!(
                r#"echo "$1" >> "{log}/starts"
[ "$1" = --meta-plugin-exec ] && {{ cat "$META_REQUEST"; echo; }} >> "{log}/requests"
exec "{real}" "$@""#,
                log = log.display()
            ),
        );
        let table = Table {
            sandbox,
            ws,
            log,
            bin,
        };
        let made = table.meta(&table.ws, "git worktree create s --repo a --repo b", &[]);
        assert!(made.status.success(), "{}", text(&made));
        let jj = table.ws.join(".worktrees/j");
        for project in ["a", "b"] {
            fs::create_dir_all(jj.join(project).join(".jj")).unwrap();
        }
        meta_plugin::sets::create(&jj, "jj", &table.ws).unwrap();
        table.forget();
        table
    }

    /// `meta <line>` (words split at spaces) in `dir`, with `env` set
    fn meta(&self, dir: &Path, line: &str, env: &[(&str, &Path)]) -> Output {
        let mut command = self.sandbox.command(env!("CARGO_BIN_EXE_meta"));
        command
            .args(line.split_whitespace())
            .current_dir(dir)
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()));
        for (name, value) in env {
            command.env(name, value);
        }
        command.output().unwrap()
    }

    fn list_root(&self, cwd: &Path, version: &str) -> Value {
        let output = self.meta(
            cwd,
            "-A --json project list",
            &[("META_PROJECT_INVENTORY", Path::new(version))],
        );
        assert!(output.status.success(), "{}", text(&output));
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        response.pointer("/results/0/data").unwrap().clone()
    }

    /// The requests meta-git got since the last call, and whether it was
    /// called at all
    fn requests(&self) -> Vec<Value> {
        let requests = fs::read_to_string(self.log.join("requests")).unwrap_or_default();
        let starts = fs::read_to_string(self.log.join("starts")).unwrap_or_default();
        self.forget();
        let got: Vec<Value> = requests
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            starts.matches("--meta-plugin-exec").count(),
            got.len(),
            "{starts}"
        );
        got
    }

    fn forget(&self) {
        for file in ["requests", "starts"] {
            let _ = fs::remove_file(self.log.join(file));
        }
    }
}

/// What one line should do
enum Want {
    /// Reach meta-git with this scope, set and projects (their paths)
    Sent(
        &'static str,
        Option<&'static str>,
        Option<&'static [&'static str]>,
    ),
    /// Refused before meta-git is called, saying this
    Refused(&'static str),
    /// Fail saying this, wherever it is refused
    Fails(&'static str),
}

/// Each line run with `--dry-run` from the workspace: nothing changes.
#[test]
fn each_spelling_of_a_command_acts_on_what_clap_says_it_names() {
    use Want::*;
    let table = Table::new();
    let set = Some(&[".", "a", "b"][..]);
    let filters = "does not take --include/--exclude/--tag";
    #[rustfmt::skip]
    let rows: &[(&str, Want)] = &[
        ("git worktree remove s --force", Sent("named-set", Some("s"), set)),
        ("git worktree remove --force s", Sent("named-set", Some("s"), set)),
        ("git worktree remove -- s", Sent("named-set", Some("s"), set)),
        ("git worktree status s", Sent("named-set", Some("s"), set)),
        ("git worktree diff --stat s", Sent("named-set", Some("s"), set)),
        ("git worktree add --repo a s", Sent("named-set", Some("s"), set)),
        ("git worktree exec s -- x --ephemeral", Sent("named-set", Some("s"), set)),
        ("--include a git worktree exec s -- pwd", Sent("named-set", Some("s"), Some(&["a"]))),
        ("--include a git worktree remove --force s", Refused(filters)),
        ("--include a git worktree remove s --force", Refused(filters)),
        ("--tag x git worktree add --repo a s", Refused(filters)),
        ("--include a git worktree list", Refused(filters)),
        ("--include a git clone u", Refused(filters)),
        // a set another provider made: refused by name, in either spelling
        ("git worktree remove --force j", Refused("made by meta-jj")),
        ("git worktree remove j --force", Refused("made by meta-jj")),
        // a name that isn't one: refused before any workspace is read
        ("git worktree remove ../x", Refused("cannot start with '.'")),
        ("git worktree remove --force ../x", Refused("cannot start with '.'")),
        // a valid name of no set: the command says so
        ("git worktree remove nope", Fails("not found")),
        // worktree commands of the workspace, and raw git
        ("git worktree list", Sent("workspace", None, Some(&[]))),
        ("git update", Sent("selection", None, None)),
        ("--include a git update", Sent("selection", None, Some(&["a"]))),
        ("git -c x=y status", Sent("selection", None, None)),
        ("git --no-pager log -1", Sent("selection", None, None)),
        ("git help log", Sent("selection", None, None)),
        ("git -C d worktree remove s", Sent("selection", None, None)),
        ("--include a git -C d worktree remove s", Sent("selection", None, Some(&["a"]))),
        // what clap won't run: its own help or error, with no repos, and
        // filters not refused
        ("--include a git worktree", Sent("none", None, Some(&[]))),
        ("--include a git worktree remov s", Sent("none", None, Some(&[]))),
        ("git worktree exec --repo a s -- pwd", Sent("none", None, Some(&[]))),
    ];
    let mut wrong = Vec::new();
    for (line, want) in rows {
        let line = format!("--dry-run {line}");
        let out = table.meta(&table.ws, &line, &[]);
        let said = text(&out);
        let sent = table.requests();
        let problem = match want {
            Sent(scope, set, projects) => match sent.as_slice() {
                [request] => {
                    let got_set = request["set"]["name"].as_str();
                    let got_projects: Vec<&str> = request["projects"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|p| p["path"].as_str().unwrap())
                        .collect();
                    (request["scope"] != *scope
                        || got_set != *set
                        || projects.is_some_and(|p| got_projects != p))
                    .then(|| {
                        format!(
                            "sent scope {} set {got_set:?} projects {got_projects:?}",
                            request["scope"]
                        )
                    })
                }
                _ => Some(format!("{} requests: {said}", sent.len())),
            },
            Refused(says) => (!sent.is_empty() || out.status.success() || !said.contains(says))
                .then(|| format!("{} requests, {}: {said}", sent.len(), out.status)),
            Fails(says) => (out.status.success() || !said.contains(says))
                .then(|| format!("{}: {said}", out.status)),
        };
        if let Some(problem) = problem {
            wrong.push(format!("meta {line}\n  {problem}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // nothing was removed
    assert!(table.ws.join(".worktrees/s/a").is_dir());
    assert!(table.ws.join(".worktrees/j/a/.jj").is_dir());
}

/// Raw words after `--` belong to the command, and reach it as typed.
#[test]
fn the_words_after_the_double_dash_reach_the_command_unread() {
    let table = Table::new();
    let out = table
        .sandbox
        .command(env!("CARGO_BIN_EXE_meta"))
        .args([
            "git",
            "worktree",
            "exec",
            "s",
            "--",
            "sh",
            "-c",
            "echo --ephemeral > said",
        ])
        .current_dir(&table.ws)
        .env("PATH", format!("{}:/usr/bin:/bin", table.bin.display()))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    for project in ["a", "b"] {
        let said = fs::read_to_string(table.ws.join(".worktrees/s").join(project).join("said"));
        assert_eq!(said.unwrap(), "--ephemeral\n");
    }
}

/// Both spellings of removing set `s`
const REMOVE_S: [&str; 2] = [
    "git worktree remove --force s",
    "git worktree remove s --force",
];

/// `remove --force s` from inside set `s` removes it, as `remove s
/// --force` does: never a refusal about filters nobody typed.
#[test]
fn a_set_is_removed_from_inside_it_in_either_spelling() {
    for line in REMOVE_S {
        let table = Table::new();
        let out = table.meta(&table.ws.join(".worktrees/s/a"), line, &[]);
        assert!(out.status.success(), "{line}: {}", text(&out));
        assert!(!table.ws.join(".worktrees/s").exists(), "{line}");
    }
}

/// A checkout whose record can't be read is never deleted, in either
/// spelling, from inside the set or from another.
#[test]
fn a_checkout_with_an_unreadable_record_is_kept_in_either_spelling() {
    for from in ["s/a", "t/a"] {
        for line in REMOVE_S {
            let table = Table::new();
            let made = table.meta(&table.ws, "git worktree create t --repo a", &[]);
            assert!(made.status.success(), "{}", text(&made));
            let record = table.ws.join("a/.git/worktrees/a/meta-worktree.json");
            fs::write(record, "garbage").unwrap();
            let out = table.meta(&table.ws.join(".worktrees").join(from), line, &[]);
            let said = format!("{from} {line}: {}", text(&out));
            assert!(!out.status.success(), "{said}");
            assert!(table.ws.join(".worktrees/s/a").is_dir(), "{said}");
        }
    }
}

/// A set whose own `.meta.yaml` is broken is removed by no spelling, and
/// the error names that config.
#[test]
fn a_set_with_a_broken_config_is_refused_in_either_spelling() {
    for line in REMOVE_S {
        let table = Table::new();
        let config = table.ws.join(".worktrees/s/.meta.yaml");
        fs::write(&config, "{broken").unwrap();
        let out = table.meta(&table.ws, line, &[]);
        let said = format!("{line}: {}", text(&out));
        assert!(!out.status.success(), "{said}");
        assert!(said.contains(&config.display().to_string()), "{said}");
        assert!(table.ws.join(".worktrees/s/a").is_dir(), "{said}");
        assert!(table.requests().is_empty(), "{said}");
    }
}

/// With `.meta-sets` a symlink, every spelling of a command on the set is
/// refused alike, and nothing is added or run.
#[test]
fn a_symlinked_owner_folder_is_refused_in_every_spelling() {
    let table = Table::new();
    let made = table.meta(&table.ws, "git worktree create g --repo a", &[]);
    assert!(made.status.success(), "{}", text(&made));
    let owners = table.ws.join(".worktrees/.meta-sets");
    let moved = table.sandbox.work().join("owners");
    fs::rename(&owners, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &owners).unwrap();
    // exec has one spelling: its selection is meta's own
    let out = table.meta(
        &table.ws,
        "--include a git worktree exec g -- touch ran",
        &[],
    );
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("is a symlink"), "{}", text(&out));
    assert!(!table.ws.join(".worktrees/g/a/ran").exists());
    let (a, b) = ("git worktree add g --repo b", "git worktree add --repo b g");
    let (first, second) = (table.meta(&table.ws, a, &[]), table.meta(&table.ws, b, &[]));
    let said = format!("{a}: {}\n{b}: {}", text(&first), text(&second));
    assert!(
        !first.status.success() && !second.status.success(),
        "{said}"
    );
    assert_eq!(first.status.code(), second.status.code(), "{said}");
    assert!(!table.ws.join(".worktrees/g/b").exists(), "{said}");
    let out = table.meta(&table.ws, "git worktree add --repo b g", &[]);
    assert!(text(&out).contains("is a symlink"), "{}", text(&out));
}

/// `--include` chooses among the checkouts of an intact set: the one not
/// selected runs nothing.
#[test]
fn a_selected_exec_runs_only_in_the_selected_checkout() {
    let table = Table::new();
    let out = table.meta(
        &table.ws,
        "--include a git worktree exec s -- touch ran",
        &[],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(table.ws.join(".worktrees/s/a/ran").exists());
    assert!(!table.ws.join(".worktrees/s/b/ran").exists());
}

/// Outside any workspace, `exec` finds the set where sets go
/// (`META_WORKTREES`) and runs in every checkout of it.
#[test]
fn exec_outside_a_workspace_runs_in_every_checkout_of_the_set() {
    let table = Table::new();
    let sets = table.sandbox.work().join("sets");
    let env = [("META_WORKTREES", sets.as_path())];
    let made = table.meta(&table.ws, "git worktree create o --repo a --repo b", &env);
    assert!(made.status.success(), "{}", text(&made));
    let elsewhere = table.sandbox.work().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let out = table.meta(&elsewhere, "git worktree exec o -- touch f", &env);
    assert!(out.status.success(), "{}", text(&out));
    for project in ["a", "b"] {
        let made = sets.join("o").join(project).join("f");
        assert!(made.is_file(), "{project}: {}", text(&out));
    }
}

#[test]
fn membership_only_listing_skips_root_git_probes() {
    let table = Table::new();
    let remote = "https://example.org/project.git";
    table
        .sandbox
        .git(&table.ws, &["config", "remote.origin.url", remote]);
    let read = |cwd: &Path, version: &str| table.list_root(cwd, version);
    assert_eq!(read(&table.ws, "0").get("repo").unwrap(), remote);
    let calls = table.log.join("git");
    script(
        &table.bin.join("git"),
        &format!(
            r#"echo "$1" >> "{}"
exit 1"#,
            calls.display()
        ),
    );
    assert!(read(&table.ws, "1").get("repo").is_none_or(Value::is_null));
    let linked = read(&table.ws.join(".worktrees/s/a"), "1");
    assert_eq!(linked.pointer("/inventory/status").unwrap(), "observed");
    assert!(!calls.exists(), "membership launched Git");
    read(&table.ws, "0");
    assert!(calls.exists(), "control did not reach Git");
}

#[test]
fn project_inventory_is_opt_in_strict_and_does_not_start_the_plugin() {
    let table = Table::new();
    let set = table.ws.join(".worktrees/s");
    let read = |cwd: &Path, version: &str| table.list_root(cwd, version);
    assert!(read(&set, "0").get("inventory").is_none());
    assert!(read(&table.ws, "1").get("inventory").is_none());
    let listing = read(&set.join("a"), "1");
    let info = listing.get("inventory").unwrap();
    assert_eq!(info.get("version").unwrap(), 1);
    assert_eq!(info.get("status").unwrap(), "observed");
    assert_eq!(
        info.get("projects").unwrap(),
        &serde_json::json!([".", "a", "b"])
    );
    assert_eq!(info.pointer("/set/name").unwrap(), "s");
    let members = info.pointer("/set/repos").unwrap().as_array().unwrap();
    let names: Vec<_> = members
        .iter()
        .map(|m| m.get("alias").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(names, [".", "a", "b"]);
    assert!(members.iter().all(|m| m.as_object().unwrap().len() == 2));
    assert_eq!(
        read(&table.ws.join(".worktrees/j/a"), "1")
            .pointer("/inventory/status")
            .unwrap(),
        "unavailable"
    );
    // A record that would warn in the separate metadata listing must
    // also withhold the combined inventory, without publishing custom fields.
    let (admin, mut record) = meta_core::set_record::member(&set).unwrap().unwrap();
    record.ttl_seconds = Some(60);
    record.created_at = "invalid".into();
    record
        .custom
        .insert("private".into(), "not for projection".into());
    meta_core::set_record::write(&admin, &record).unwrap();
    let degraded = read(&set.join("a"), "1");
    assert_eq!(
        degraded.get("inventory").unwrap(),
        &serde_json::json!({"version":1,"status":"unavailable"})
    );
    record.ttl_seconds = None;
    meta_core::set_record::write(&admin, &record).unwrap();
    let restored = read(&set.join("a"), "1");
    assert_eq!(restored.get("inventory").unwrap(), info);
    fs::write(set.join("b/.git"), "invalid private gitfile value").unwrap();
    let output = table.meta(
        &set.join("a"),
        "-A --json project list",
        &[("META_PROJECT_INVENTORY", Path::new("1"))],
    );
    assert!(output.status.success(), "{}", text(&output));
    let warning = String::from_utf8(output.stderr).unwrap();
    assert!(
        warning.contains("Cannot validate linked checkout") && warning.contains("b/.git"),
        "{warning}"
    );
    assert!(!warning.contains("private gitfile value") && !warning.contains("not for projection"));
    let listing: Value = serde_json::from_slice(&output.stdout).unwrap();
    let broken = listing.pointer("/results/0/data").unwrap();
    assert_eq!(
        broken.get("inventory").unwrap(),
        &serde_json::json!({"version":1,"status":"unavailable"})
    );
    assert!(table.requests().is_empty());
}

#[test]
fn inventory_starts_at_the_nested_workspace_that_created_the_set() {
    let table = Table::new();
    let outer = table
        .sandbox
        .workspace(&table.sandbox.work().join("outer"))
        .nested("platform", |inner| inner.repo("service"))
        .build();
    let primary = outer.join("platform");
    let made = table.meta(&primary, "git worktree create feature --repo service", &[]);
    assert!(made.status.success(), "{}", text(&made));
    let set = primary.join(".worktrees/feature");
    let assert_nested = || {
        let listing = table.list_root(&set.join("service"), "1");
        let canonical = serde_json::json!(primary.canonicalize().unwrap());
        assert_eq!(listing["inventory"]["status"], "observed", "{listing}");
        assert_eq!(listing["inventory"]["canonical_root"], canonical);
        assert_eq!(listing["worktree"]["canonical_root"], canonical);
        assert_eq!(
            listing["inventory"]["projects"],
            serde_json::json!([".", "service"])
        );
    };
    assert_nested();
    // Both wire fields must be resolved even if the owner names a symlink.
    let alias = table.sandbox.work().join("platform-alias");
    std::os::unix::fs::symlink(&primary, &alias).unwrap();
    meta_plugin::sets::create(&set, "git", &alias).unwrap();
    assert_nested();
}

#[test]
fn inventory_does_not_replace_a_missing_recorded_primary_with_the_set() {
    let table = Table::new();
    let base = table.sandbox.work();
    let primary = table
        .sandbox
        .workspace(&base.join("primary"))
        .repo("child")
        .build();
    // A separate Git directory keeps every backlink valid after the
    // primary checkout goes away. Only the missing owner breaks the scan.
    let admin = base.join("separate.git");
    table.sandbox.git(
        &primary,
        &["init", "--separate-git-dir", admin.to_str().unwrap()],
    );
    let set = base.join("elsewhere/.worktrees/feature");
    fs::create_dir_all(set.parent().unwrap()).unwrap();
    table.sandbox.git(
        &primary,
        &["worktree", "add", "--detach", set.to_str().unwrap()],
    );
    meta_plugin::sets::create(&set, "git", &primary).unwrap();
    assert_eq!(
        table.list_root(&set, "1")["inventory"]["status"],
        "observed"
    );
    fs::rename(&primary, base.join("removed")).unwrap();
    assert_eq!(
        table.list_root(&set, "1")["inventory"],
        serde_json::json!({"version": 1, "status": "unavailable"})
    );
    // With no matching owner the same linked checkout is layout-only.
    fs::remove_file(set.parent().unwrap().join(".meta-sets/feature.json")).unwrap();
    let standalone = table.list_root(&set, "1");
    assert_eq!(standalone["inventory"]["status"], "observed");
    assert_eq!(
        standalone["inventory"]["canonical_root"],
        serde_json::json!(set.canonicalize().unwrap())
    );
}

#[test]
fn inventory_preserves_bare_root_remote() {
    let table = Table::new();
    let bare = table.sandbox.work().join("bare");
    fs::create_dir_all(&bare).unwrap();
    table.sandbox.git(&bare, &["init", "--bare"]);
    let remote = "https://example.org/bare.git";
    table
        .sandbox
        .git(&bare, &["config", "remote.origin.url", remote]);
    fs::write(bare.join(".meta.yaml"), "projects: {}\n").unwrap();
    for version in ["0", "1"] {
        assert_eq!(table.list_root(&bare, version)["repo"], remote);
    }
}

#[test]
fn inventory_recognizes_an_independent_primary_inside_a_layout_only_set() {
    let table = Table::new();
    let path = table.sandbox.work().join("relocated/.worktrees/old/clone");
    let primary = table.sandbox.workspace(&path).repo("service").build();
    let sets = table.sandbox.work().join("independent-sets");
    let made = table.meta(
        &primary,
        "git worktree create feature --repo service",
        &[("META_WORKTREES", &sets)],
    );
    assert!(made.status.success(), "{}", text(&made));
    let listing = table.list_root(&sets.join("feature/service"), "1");
    assert_eq!(listing["inventory"]["status"], "observed", "{listing}");
    assert_eq!(
        listing["inventory"]["canonical_root"],
        serde_json::json!(primary.canonicalize().unwrap())
    );
}

#[test]
fn inventory_accepts_a_layout_only_git_root_as_the_recorded_primary() {
    let table = Table::new();
    let base = table.sandbox.work();
    let relocated = base.join("relocated");
    let primary = relocated.join(".worktrees/old");
    fs::create_dir_all(primary.parent().unwrap()).unwrap();
    table.sandbox.git(
        &table.ws,
        &["worktree", "add", "--detach", primary.to_str().unwrap()],
    );
    // Outside projects are placed by name in a set. Leave that
    // checkout absent, as it would be for a root-only selection.
    fs::write(
        primary.join(".meta.yaml"),
        "projects:
  a:
    repo: https://example.org/a.git
  b:
    repo: https://example.org/b.git
  shared:
    repo: https://example.org/shared.git
    path: ../shared-src
",
    )
    .unwrap();
    let sets = base.join("other-sets");
    let made = table.meta(
        &primary,
        "git worktree create next --repo . --no-deps",
        &[("META_WORKTREES", &sets)],
    );
    assert!(made.status.success(), "{}", text(&made));
    let next = sets.join("next");
    let canonical = primary.canonicalize().unwrap();
    let separate = table.list_root(&next, "0");
    assert_eq!(
        Path::new(separate["worktree"]["canonical_root"].as_str().unwrap()),
        canonical
    );
    let combined = table.list_root(&next, "1");
    assert_eq!(combined["inventory"]["status"], "observed", "{combined}");
    assert_eq!(
        combined["inventory"]["canonical_root"],
        serde_json::json!(canonical)
    );
    let listed = table.meta(
        &primary,
        "-A --json project list",
        &[("META_PROJECT_INVENTORY", Path::new("0"))],
    );
    assert!(listed.status.success(), "{}", text(&listed));
    let declarations: Value = serde_json::from_slice(&listed.stdout).unwrap();
    let paths: Vec<_> = declarations["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["project"].as_str().unwrap())
        .collect();
    assert_eq!(paths, [".", "a", "b", "shared"]);
    let own = table.list_root(&primary, "1");
    for inventory in [&combined["inventory"], &own["inventory"]] {
        assert_eq!(inventory["projects"], serde_json::json!(paths));
    }

    let refused = || {
        assert_eq!(
            table.list_root(&next, "1")["inventory"],
            serde_json::json!({"version":1,"status":"unavailable"})
        )
    };
    // An enclosing workspace supplies an onward origin even without an owner.
    let manifest = relocated.join(".meta.yaml");
    fs::write(&manifest, "projects: {}\n").unwrap();
    refused();
    fs::remove_file(manifest).unwrap();
    // A matching owner remains authoritative even when its source has gone.
    meta_plugin::sets::create(&primary, "git", &base.join("missing")).unwrap();
    refused();
    meta_plugin::sets::create(&primary, "git", &table.ws).unwrap();
    refused();
}
