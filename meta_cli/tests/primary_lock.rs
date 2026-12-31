//! `meta lock`, `meta lock --status` and `meta unlock` through the real
//! `meta` binary: selection, dry-run, JSON shape and exit codes, and status.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers: a panic is a failed test, and tests start the programs they test"
)]
#![cfg(unix)]

use meta_plugin::testing::{text, Sandbox};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

fn meta(sandbox: &Sandbox, root: &Path, args: &[&str]) -> Output {
    sandbox
        .command(env!("CARGO_BIN_EXE_meta"))
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn envelope(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "not a JSON envelope ({e}): stdout={:?} stderr={:?}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn owner_writable(path: &Path) -> bool {
    mode(path) & 0o200 != 0
}

fn marker(repo: &Path) -> PathBuf {
    repo.join(".git/meta-primary-lock.json")
}

/// Every path under `root` (the root included) and its permission bits.
fn modes(root: &Path) -> Vec<(PathBuf, u32)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u32)>) {
        out.push((dir.to_path_buf(), mode(dir)));
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            out.push((path.clone(), meta.permissions().mode() & 0o7777));
            if meta.file_type().is_dir() {
                walk(&path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out.sort();
    out
}

fn workspace(sandbox: &Sandbox) -> PathBuf {
    sandbox
        .workspace(&sandbox.work().join("ws"))
        .repo("a")
        .repo("b")
        .build()
}

#[test]
fn selection_locks_only_selected_repos_and_dry_run_changes_nothing() {
    let sandbox = Sandbox::new();
    let root = workspace(&sandbox);
    let a = root.join("a");
    let b = root.join("b");
    assert!(owner_writable(&a.join("README")));
    assert!(owner_writable(&b.join("README")));
    let before = modes(&root);

    let dry = meta(&sandbox, &root, &["--include", "a", "--dry-run", "lock"]);
    assert!(dry.status.success(), "{}", text(&dry));
    assert!(text(&dry).contains("would lock"), "{}", text(&dry));
    assert!(text(&dry).contains("a"), "{}", text(&dry));
    assert_eq!(modes(&root), before, "dry-run changed modes");
    assert!(!marker(&a).exists());
    assert!(!marker(&b).exists());

    let locked = meta(&sandbox, &root, &["--include", "a", "--json", "lock"]);
    assert!(locked.status.success(), "{}", text(&locked));
    let doc = envelope(&locked);
    assert_eq!(doc["success"], true);
    assert_eq!(doc["results"].as_array().unwrap().len(), 1);
    assert_eq!(doc["results"][0]["project"], "a");
    assert_eq!(doc["results"][0]["data"]["status"], "locked");
    assert_eq!(doc["results"][0]["data"]["action"], "lock");
    assert_eq!(doc["results"][0]["data"]["dry_run"], false);
    assert!(doc["results"][0]["data"]["files"].as_u64().unwrap() >= 1);
    assert!(marker(&a).is_file());
    assert!(!marker(&b).exists());
    assert!(!owner_writable(&a.join("README")));
    assert!(owner_writable(&b.join("README")));
    // the workspace root checkout was not selected
    assert!(owner_writable(&root.join(".meta.yaml")));

    // rerunning lock is idempotent and reports nothing changed
    let again = meta(&sandbox, &root, &["--include", "a", "--json", "lock"]);
    assert!(again.status.success(), "{}", text(&again));
    assert_eq!(envelope(&again)["results"][0]["data"]["changed"], 0);
    assert!(!owner_writable(&a.join("README")));

    // dry-run unlock changes neither modes nor the marker
    let locked_before = modes(&root);
    let marker_before = fs::read(marker(&a)).unwrap();
    let dry_unlock = meta(&sandbox, &root, &["--include", "a", "--dry-run", "unlock"]);
    assert!(dry_unlock.status.success(), "{}", text(&dry_unlock));
    assert!(
        text(&dry_unlock).contains("would unlock"),
        "{}",
        text(&dry_unlock)
    );
    assert_eq!(modes(&root), locked_before);
    assert_eq!(fs::read(marker(&a)).unwrap(), marker_before);

    let unlocked = meta(&sandbox, &root, &["--include", "a", "--json", "unlock"]);
    assert!(unlocked.status.success(), "{}", text(&unlocked));
    let doc = envelope(&unlocked);
    assert_eq!(doc["results"][0]["data"]["status"], "unlocked");
    assert!(!marker(&a).exists());
    assert!(owner_writable(&a.join("README")));
}

#[test]
fn status_is_read_only_and_reports_the_marker() {
    let sandbox = Sandbox::new();
    let root = workspace(&sandbox);
    let a = root.join("a");
    let before = modes(&root);

    let status = meta(
        &sandbox,
        &root,
        &["--include", "a", "--json", "lock", "--status"],
    );
    assert!(status.status.success(), "{}", text(&status));
    let doc = envelope(&status);
    assert_eq!(doc["success"], true);
    assert_eq!(doc["command"], "lock");
    assert_eq!(doc["results"][0]["data"]["action"], "status");
    assert_eq!(doc["results"][0]["data"]["status"], "unlocked");
    assert!(doc["results"][0]["data"].get("locked_at").is_none());
    assert_eq!(modes(&root), before);
    assert!(!marker(&a).exists());

    assert!(meta(&sandbox, &root, &["--include", "a", "lock"])
        .status
        .success());
    let marker_before = fs::read(marker(&a)).unwrap();
    let status = meta(
        &sandbox,
        &root,
        &["--include", "a", "--json", "lock", "--status"],
    );
    assert!(status.status.success(), "{}", text(&status));
    let doc = envelope(&status);
    assert_eq!(doc["results"][0]["data"]["status"], "locked");
    assert!(doc["results"][0]["data"]["locked_at"].is_u64());
    assert_eq!(fs::read(marker(&a)).unwrap(), marker_before);
    assert_eq!(doc["warnings"].as_array().unwrap().len(), 0);
}

#[test]
fn unlock_sweeps_without_a_marker_to_recover() {
    let sandbox = Sandbox::new();
    let root = workspace(&sandbox);
    let a = root.join("a");
    assert!(meta(&sandbox, &root, &["--include", "a", "lock"])
        .status
        .success());
    assert!(!owner_writable(&a.join("README")));
    fs::remove_file(marker(&a)).unwrap();

    let unlocked = meta(&sandbox, &root, &["--include", "a", "--json", "unlock"]);
    assert!(unlocked.status.success(), "{}", text(&unlocked));
    let doc = envelope(&unlocked);
    assert_eq!(doc["results"][0]["data"]["status"], "unlocked");
    assert!(owner_writable(&a.join("README")));
    assert!(!marker(&a).exists());
}

#[test]
fn lock_failure_exits_nonzero_and_other_repos_continue() {
    let sandbox = Sandbox::new();
    let root = workspace(&sandbox);
    let a = root.join("a");
    let b = root.join("b");
    // a directory where the marker should be: writing the marker fails after
    // the sweep, so the core rolls it back and the CLI reports it
    fs::create_dir(marker(&a)).unwrap();

    let out = meta(&sandbox, &root, &["--include", "a,b", "--json", "lock"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let doc = envelope(&out);
    assert_eq!(doc["success"], false);
    assert_eq!(doc["error"]["code"], "failed");
    let rows = doc["results"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["project"], "a");
    assert_eq!(rows[0]["error"]["code"], "failed");
    assert_eq!(rows[1]["project"], "b");
    assert_eq!(rows[1]["data"]["status"], "locked");
    assert!(owner_writable(&a.join("README")), "a was rolled back");
    assert!(!owner_writable(&b.join("README")));
    assert!(marker(&b).is_file());

    // a bad META_WORKTREES fails each checkout it can't resolve, still nonzero
    let out = sandbox
        .command(env!("CARGO_BIN_EXE_meta"))
        .args(["--include", "b", "--json", "unlock"])
        .current_dir(&root)
        .env("META_WORKTREES", "relative/path")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let doc = envelope(&out);
    assert_eq!(doc["success"], false);
    assert!(doc["results"][0]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("META_WORKTREES"));
}

#[test]
fn uncloned_and_linked_checkouts_are_reported_as_skipped() {
    let sandbox = Sandbox::new();
    let root = sandbox
        .workspace(&sandbox.work().join("ws"))
        .repo("a")
        .uncloned("missing")
        .uncloned("linked")
        .uncloned("plain")
        .build();
    let linked = root.join("linked");
    fs::create_dir_all(&linked).unwrap();
    fs::write(linked.join(".git"), "gitdir: /elsewhere\n").unwrap();
    let plain = root.join("plain");
    fs::create_dir_all(&plain).unwrap();

    let out = meta(
        &sandbox,
        &root,
        &["--include", "a,missing,linked,plain", "--json", "lock"],
    );
    assert!(out.status.success(), "{}", text(&out));
    let doc = envelope(&out);
    assert_eq!(doc["success"], true);
    let rows = doc["results"].as_array().unwrap();
    assert_eq!(rows.len(), 4, "{rows:?}");
    let row = |project: &str| {
        rows.iter()
            .find(|row| row["project"] == project)
            .unwrap_or_else(|| panic!("no row for {project}"))
    };
    assert_eq!(row("a")["data"]["status"], "locked");
    let missing = row("missing");
    assert_eq!(missing["data"]["status"], "skipped");
    assert!(missing["data"]["reason"]
        .as_str()
        .unwrap()
        .contains("does not exist"));
    let linked_reason = row("linked")["data"]["reason"].as_str().unwrap();
    assert!(linked_reason.contains("linked worktree"), "{linked_reason}");
    assert!(
        linked_reason.contains("meta --primary lock"),
        "{linked_reason}"
    );
    let plain_reason = row("plain")["data"]["reason"].as_str().unwrap();
    assert!(
        plain_reason.contains("not a git checkout"),
        "{plain_reason}"
    );

    let skipped = doc["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 3, "{skipped:?}");
    assert!(skipped
        .iter()
        .any(|s| s["project"] == "linked"
            && s["reason"].as_str().unwrap().contains("linked worktree")));
    assert!(!marker(&root).exists());
    assert!(!marker(&linked).exists());
    assert!(!marker(&plain).exists());
}

#[test]
fn locking_the_root_checkout_skips_nested_checkouts_and_the_worktree_dir() {
    let sandbox = Sandbox::new();
    let root = workspace(&sandbox);
    let note = root.join("note.txt");
    fs::write(&note, "root file\n").unwrap();
    let worktree = root.join(".worktrees");
    let worktree_file = worktree.join("set/note.txt");
    fs::create_dir_all(worktree_file.parent().unwrap()).unwrap();
    fs::write(&worktree_file, "worktree file\n").unwrap();
    let a = root.join("a");
    let a_readme_mode = mode(&a.join("README"));
    let a_dir_mode = mode(&a);
    let git_dir_mode = mode(&root.join(".git"));
    let git_head_mode = mode(&root.join(".git/HEAD"));
    let worktree_dir_mode = mode(&worktree);
    let worktree_file_mode = mode(&worktree_file);

    let out = meta(&sandbox, &root, &["--include", ".", "--json", "lock"]);
    assert!(out.status.success(), "{}", text(&out));
    let doc = envelope(&out);
    assert_eq!(doc["results"].as_array().unwrap().len(), 1);
    assert_eq!(doc["results"][0]["project"], ".");
    assert_eq!(doc["results"][0]["data"]["status"], "locked");

    assert!(!owner_writable(&note));
    assert!(!owner_writable(&root));
    // nested git checkouts are skipped whole, directory included
    assert_eq!(mode(&a), a_dir_mode);
    assert_eq!(mode(&a.join("README")), a_readme_mode);
    // .git is never entered or changed
    assert_eq!(mode(&root.join(".git")), git_dir_mode);
    assert_eq!(mode(&root.join(".git/HEAD")), git_head_mode);
    // the resolved worktree root and its subtree are excluded
    assert_eq!(mode(&worktree), worktree_dir_mode);
    assert_eq!(mode(&worktree_file), worktree_file_mode);

    let unlocked = meta(&sandbox, &root, &["--include", ".", "unlock"]);
    assert!(unlocked.status.success(), "{}", text(&unlocked));
    assert!(owner_writable(&note));
    assert!(owner_writable(&root));
}
