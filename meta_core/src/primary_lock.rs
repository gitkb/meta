//! Cooperative read-only lock for primary checkouts.
//!
//! A locked primary checkout has its files and directories stripped of the
//! owner write bit (on Windows, its files marked read-only), so an agent or
//! editor that edits it by mistake gets a permission error. It is
//! cooperative, not a security boundary: root, `chmod`, and other owners
//! bypass it, Windows leaves directories writable, and `.git` stays
//! writable so git keeps working.
//!
//! The lock state is a marker at `<checkout>/.git/meta-primary-lock.json`.
//! Only a primary checkout whose `.git` is a real directory is lockable:
//! linked worktree checkouts (`.git` file or symlink) are skipped, and the
//! walk never enters `.git`, nested git checkouts, the resolved worktree
//! root, or symlinks.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// The marker file, inside the checkout's `.git` directory.
pub const MARKER_FILE: &str = "meta-primary-lock.json";

/// The marker format's version.
pub const MARKER_VERSION: u32 = 1;

/// The owner write bit removed by a lock and restored by an unlock.
const OWNER_WRITE: u32 = 0o200;
/// The permission bits kept from a file's or directory's mode.
const PERMISSION_BITS: u32 = 0o7777;

/// What the marker file records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub version: u32,
    /// Unix time in seconds when the checkout was locked.
    pub locked_at: u64,
}

/// A checkout's lock state, as its marker says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The marker is present; `locked_at` is `None` when it can't be read.
    Locked { locked_at: Option<u64> },
    /// No marker: the checkout is not locked.
    Unlocked,
    /// Not a lockable primary checkout, and why.
    Skipped { reason: String },
}

impl Status {
    /// The wire name of the state (`locked`, `unlocked` or `skipped`).
    pub fn name(&self) -> &'static str {
        match self {
            Status::Locked { .. } => "locked",
            Status::Unlocked => "unlocked",
            Status::Skipped { .. } => "skipped",
        }
    }

    /// The marker's timestamp, when the checkout is locked and it is readable.
    pub fn locked_at(&self) -> Option<u64> {
        match self {
            Status::Locked { locked_at } => *locked_at,
            Status::Unlocked | Status::Skipped { .. } => None,
        }
    }

    /// Why the checkout is skipped, when it is.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Status::Skipped { reason } => Some(reason),
            Status::Locked { .. } | Status::Unlocked => None,
        }
    }
}

/// How many entries a sweep covered and how many changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sweep {
    /// Files in scope.
    pub files: usize,
    /// Directories in scope (none on platforms that leave directories
    /// writable, such as Windows).
    pub directories: usize,
    /// Entries whose permissions actually changed (or would, in a dry run).
    pub changed: usize,
}

/// What a lock or unlock did, or would do in a dry run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The checkout was lockable; the sweep ran (or would run).
    Applied { status: Status, sweep: Sweep },
    /// Not a lockable primary checkout.
    Skipped { reason: String },
}

/// The marker's path in `checkout`.
pub fn marker_path(checkout: &Path) -> PathBuf {
    checkout.join(".git").join(MARKER_FILE)
}

/// Why `checkout` is not a lockable primary checkout, or `None` when it is:
/// only a checkout directory whose `.git` is a real directory qualifies.
pub fn skip_reason(checkout: &Path) -> Option<String> {
    match std::fs::metadata(checkout) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Some("checkout path is not a directory".to_string()),
        Err(_) => return Some("checkout directory does not exist".to_string()),
    }
    match std::fs::symlink_metadata(checkout.join(".git")) {
        Ok(meta) if meta.is_dir() => None,
        Ok(meta) if meta.file_type().is_symlink() => Some(
            "linked worktree (.git is a symlink); run `meta --primary lock` from the primary workspace"
                .to_string(),
        ),
        Ok(meta) if meta.is_file() => Some(
            "linked worktree (.git is a file); run `meta --primary lock` from the primary workspace"
                .to_string(),
        ),
        Ok(_) => Some("`.git` is neither a directory nor a linked-worktree file".to_string()),
        Err(_) => Some("not a git checkout (no `.git` entry)".to_string()),
    }
}

/// `checkout`'s lock state, read from its marker without changing anything.
pub fn status(checkout: &Path) -> Status {
    if let Some(reason) = skip_reason(checkout) {
        return Status::Skipped { reason };
    }
    let marker = marker_path(checkout);
    match std::fs::read(&marker) {
        Ok(bytes) => {
            let locked_at = serde_json::from_slice::<Marker>(&bytes)
                .ok()
                .filter(|marker| marker.version == MARKER_VERSION)
                .map(|marker| marker.locked_at);
            Status::Locked { locked_at }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Status::Unlocked,
        Err(_) => Status::Locked { locked_at: None },
    }
}

/// Lock `checkout`: remove the owner write bit from every file and real
/// directory in scope, bottom-up, then write the marker. A dry run reports
/// what would change and changes nothing. On any error the checkout is
/// rolled back to owner-writable (best effort) and no marker is kept.
///
/// `worktree_root`, when it lies inside `checkout`, is excluded with its
/// whole subtree and is not itself changed.
pub fn lock(checkout: &Path, worktree_root: Option<&Path>, dry_run: bool) -> Result<Outcome> {
    if let Some(reason) = skip_reason(checkout) {
        return Ok(Outcome::Skipped { reason });
    }
    let marker = marker_path(checkout);
    let locked_at = unix_now();
    let entries = match collect(checkout, worktree_root) {
        Ok(entries) => entries,
        Err(error) => {
            if !dry_run {
                rollback(checkout, worktree_root);
                let _ = std::fs::remove_file(&marker);
            }
            return Err(error);
        }
    };
    let sweep = match apply_entries(entries.iter(), true, dry_run) {
        Ok(sweep) => sweep,
        Err(error) => {
            if !dry_run {
                rollback(checkout, worktree_root);
                let _ = std::fs::remove_file(&marker);
            }
            return Err(error);
        }
    };
    if !dry_run {
        if let Err(error) = write_marker(&marker, locked_at) {
            rollback(checkout, worktree_root);
            let _ = std::fs::remove_file(&marker);
            return Err(error);
        }
    }
    Ok(Outcome::Applied {
        status: Status::Locked {
            locked_at: Some(locked_at),
        },
        sweep,
    })
}

/// Unlock `checkout`: add the owner write bit back, top-down, even when no
/// marker is present (recovery), then remove the marker. A dry run reports
/// what would change and changes nothing.
///
/// Unlock makes every entry owner-writable: it does not restore modes that
/// were not writable before the lock.
pub fn unlock(checkout: &Path, worktree_root: Option<&Path>, dry_run: bool) -> Result<Outcome> {
    if let Some(reason) = skip_reason(checkout) {
        return Ok(Outcome::Skipped { reason });
    }
    let entries = collect(checkout, worktree_root)?;
    let sweep = apply_entries(entries.iter().rev(), false, dry_run)?;
    if !dry_run {
        let marker = marker_path(checkout);
        match std::fs::remove_file(&marker) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Cannot remove lock marker {}", marker.display()))
            }
        }
    }
    Ok(Outcome::Applied {
        status: Status::Unlocked,
        sweep,
    })
}

/// One file or directory in the lock's scope.
struct Entry {
    path: PathBuf,
    is_dir: bool,
}

/// Every entry in scope for `checkout`, children before their directories
/// and the checkout directory itself last (post-order).
fn collect(checkout: &Path, worktree_root: Option<&Path>) -> Result<Vec<Entry>> {
    let worktree = worktree_root.and_then(|root| {
        let (root, base) = match (root.canonicalize(), checkout.canonicalize()) {
            (Ok(root), Ok(base)) => (root, base),
            _ => (clean_path(root), clean_path(checkout)),
        };
        (root != base && root.starts_with(&base)).then_some(root)
    });
    let mut entries = Vec::new();
    walk(checkout, checkout, worktree.as_deref(), &mut entries)?;
    Ok(entries)
}

/// Recursively collect `dir`, skipping `.git`, nested git checkouts,
/// excluded worktree directories and symlinks.
fn walk(root: &Path, dir: &Path, worktree: Option<&Path>, entries: &mut Vec<Entry>) -> Result<()> {
    let mut children = Vec::new();
    for entry in std::fs::read_dir(dir)
        .with_context(|| format!("Cannot read directory {}", dir.display()))?
    {
        children.push(entry.with_context(|| format!("Cannot read an entry of {}", dir.display()))?);
    }
    children.sort_by_key(std::fs::DirEntry::file_name);
    for child in children {
        if child.file_name() == OsStr::new(".git") {
            continue;
        }
        let file_type = child
            .file_type()
            .with_context(|| format!("Cannot read the type of {}", child.path().display()))?;
        if file_type.is_symlink() {
            continue;
        }
        let path = child.path();
        if file_type.is_dir() {
            // a nested checkout: skip the directory and its whole subtree,
            // without changing the directory itself
            if path.join(".git").symlink_metadata().is_ok() {
                continue;
            }
            if let Some(worktree) = worktree {
                if same_path(&path, worktree) {
                    continue;
                }
            }
            walk(root, &path, worktree, entries)?;
            entries.push(Entry { path, is_dir: true });
        } else if file_type.is_file() {
            entries.push(Entry {
                path,
                is_dir: false,
            });
        }
    }
    if dir == root {
        entries.push(Entry {
            path: root.to_path_buf(),
            is_dir: true,
        });
    }
    Ok(())
}

/// Best-effort unlock sweep after a lock failed partway.
fn rollback(checkout: &Path, worktree_root: Option<&Path>) {
    if let Ok(entries) = collect(checkout, worktree_root) {
        let _ = apply_entries(entries.iter().rev(), false, false);
    }
}

/// Apply the lock (`lock`: remove owner write) or unlock to `entries` in the
/// order given. With `dry_run`, count what would change and change nothing.
fn apply_entries<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    lock: bool,
    dry_run: bool,
) -> Result<Sweep> {
    let mut sweep = Sweep::default();
    for entry in entries {
        sweep.apply(entry, lock, dry_run)?;
    }
    Ok(sweep)
}

impl Sweep {
    #[cfg(unix)]
    fn apply(&mut self, entry: &Entry, lock: bool, dry_run: bool) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;

        if entry.is_dir {
            self.directories += 1;
        } else {
            self.files += 1;
        }
        let meta = std::fs::symlink_metadata(&entry.path)
            .with_context(|| format!("Cannot read permissions of {}", entry.path.display()))?;
        let mode = meta.permissions().mode() & PERMISSION_BITS;
        let new_mode = match lock {
            true => mode & !OWNER_WRITE,
            false => mode | OWNER_WRITE,
        };
        if new_mode != mode {
            if !dry_run {
                let permissions = std::fs::Permissions::from_mode(new_mode);
                std::fs::set_permissions(&entry.path, permissions).with_context(|| {
                    format!("Cannot change permissions of {}", entry.path.display())
                })?;
            }
            self.changed += 1;
        }
        Ok(())
    }

    #[cfg(windows)]
    fn apply(&mut self, entry: &Entry, lock: bool, dry_run: bool) -> Result<()> {
        use_readonly(self, entry, lock, dry_run)
    }

    #[cfg(not(any(unix, windows)))]
    fn apply(&mut self, entry: &Entry, lock: bool, dry_run: bool) -> Result<()> {
        use_readonly(self, entry, lock, dry_run)
    }
}

/// The files-only fallback (Windows): directories are left untouched.
#[cfg(not(unix))]
fn use_readonly(sweep: &mut Sweep, entry: &Entry, lock: bool, dry_run: bool) -> Result<()> {
    if entry.is_dir {
        return Ok(());
    }
    sweep.files += 1;
    let meta = std::fs::symlink_metadata(&entry.path)
        .with_context(|| format!("Cannot read permissions of {}", entry.path.display()))?;
    if meta.permissions().readonly() != lock {
        if !dry_run {
            let mut permissions = meta.permissions();
            permissions.set_readonly(lock);
            std::fs::set_permissions(&entry.path, permissions).with_context(|| {
                format!("Cannot change permissions of {}", entry.path.display())
            })?;
        }
        sweep.changed += 1;
    }
    Ok(())
}

/// Write the marker with `locked_at`.
fn write_marker(marker: &Path, locked_at: u64) -> Result<()> {
    let marker_file = Marker {
        version: MARKER_VERSION,
        locked_at,
    };
    let json =
        serde_json::to_string_pretty(&marker_file).context("Cannot encode primary lock marker")?;
    std::fs::write(marker, format!("{json}\n"))
        .with_context(|| format!("Cannot write lock marker {}", marker.display()))
}

/// Unix time in seconds, or 0 before the epoch.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// `path` as an absolute path with `.` and `..` resolved lexically.
fn clean_path(path: &Path) -> PathBuf {
    let absolute = match path.is_absolute() {
        true => path.to_path_buf(),
        false => std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf()),
    };
    let mut clean = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !clean.pop() {
                    clean.push(component.as_os_str());
                }
            }
            other => clean.push(other.as_os_str()),
        }
    }
    clean
}

/// Whether `path` and `target` name the same directory.
fn same_path(path: &Path, target: &Path) -> bool {
    if path == target {
        return true;
    }
    if let Ok(real) = path.canonicalize() {
        if real == target {
            return true;
        }
    }
    clean_path(path) == target
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn checkout(root: &Path) {
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".git/config"), "[core]\n").unwrap();
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::symlink_metadata(path).unwrap().permissions().mode() & PERMISSION_BITS
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn applied(outcome: Outcome) -> (Status, Sweep) {
        match outcome {
            Outcome::Applied { status, sweep } => (status, sweep),
            Outcome::Skipped { reason } => {
                assert!(reason.is_empty(), "expected applied, got skipped: {reason}");
                (Status::Unlocked, Sweep::default())
            }
        }
    }

    #[test]
    fn marker_roundtrips_and_status_is_marker_based() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        assert_eq!(status(&root), Status::Unlocked);
        assert_eq!(skip_reason(&root), None);

        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let outcome = lock(&root, None, false).unwrap();
        assert!(matches!(
            outcome,
            Outcome::Applied {
                status: Status::Locked { locked_at: Some(_) },
                ..
            }
        ));
        let marker = fs::read_to_string(marker_path(&root)).unwrap();
        let parsed: Marker = serde_json::from_str(&marker).unwrap();
        assert_eq!(parsed.version, MARKER_VERSION);
        assert!(parsed.locked_at >= before);
        assert_eq!(
            status(&root),
            Status::Locked {
                locked_at: Some(parsed.locked_at)
            }
        );

        let outcome = unlock(&root, None, false).unwrap();
        assert!(matches!(
            outcome,
            Outcome::Applied {
                status: Status::Unlocked,
                ..
            }
        ));
        assert!(!marker_path(&root).exists());
        assert_eq!(status(&root), Status::Unlocked);
    }

    #[test]
    fn status_reads_without_changing_anything() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let before = fs::read_dir(root.join(".git")).unwrap().count();
        assert_eq!(status(&root), Status::Unlocked);
        assert_eq!(fs::read_dir(root.join(".git")).unwrap().count(), before);
        assert!(!marker_path(&root).exists());
        let outcome = lock(&root, None, false).unwrap();
        assert!(matches!(outcome, Outcome::Applied { .. }));
        let marker_before = fs::read(marker_path(&root)).unwrap();
        assert!(matches!(status(&root), Status::Locked { .. }));
        assert_eq!(fs::read(marker_path(&root)).unwrap(), marker_before);
    }

    #[test]
    fn malformed_marker_still_reads_as_locked_without_a_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        fs::write(marker_path(&root), "{not json").unwrap();
        assert_eq!(status(&root), Status::Locked { locked_at: None });
        fs::write(marker_path(&root), r#"{"version": 2, "locked_at": 1}"#).unwrap();
        assert_eq!(status(&root), Status::Locked { locked_at: None });
    }

    #[test]
    fn missing_non_git_and_git_file_checkouts_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let reason = skip_reason(&missing).unwrap();
        assert!(reason.contains("does not exist"), "{reason}");
        assert!(matches!(
            lock(&missing, None, false).unwrap(),
            Outcome::Skipped { .. }
        ));
        assert!(matches!(
            unlock(&missing, None, false).unwrap(),
            Outcome::Skipped { .. }
        ));
        assert!(matches!(status(&missing), Status::Skipped { .. }));

        let plain = dir.path().join("plain");
        fs::create_dir_all(&plain).unwrap();
        let reason = skip_reason(&plain).unwrap();
        assert!(reason.contains("not a git checkout"), "{reason}");
        assert!(matches!(status(&plain), Status::Skipped { .. }));

        let linked = dir.path().join("linked");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join(".git"), "gitdir: /elsewhere\n").unwrap();
        let reason = skip_reason(&linked).unwrap();
        assert!(reason.contains("linked worktree"), "{reason}");
        assert!(reason.contains("meta --primary lock"), "{reason}");

        let file = dir.path().join("file");
        fs::write(&file, "not a dir").unwrap();
        assert!(skip_reason(&file).unwrap().contains("not a directory"));
    }

    #[cfg(unix)]
    #[test]
    fn git_symlink_is_a_linked_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("linked");
        fs::create_dir_all(&root).unwrap();
        let elsewhere = dir.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, root.join(".git")).unwrap();
        let reason = skip_reason(&root).unwrap();
        assert!(reason.contains("linked worktree"), "{reason}");
        assert!(reason.contains("symlink"), "{reason}");
    }

    #[cfg(unix)]
    #[test]
    fn lock_and_unlock_change_only_the_owner_write_bit_and_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let file = root.join("top.txt");
        let sub_file = sub.join("nested.txt");
        fs::write(&file, "top").unwrap();
        fs::write(&sub_file, "nested").unwrap();
        set_mode(&root, 0o775);
        set_mode(&sub, 0o775);
        set_mode(&file, 0o664);
        set_mode(&sub_file, 0o644);
        let git_before = mode(&root.join(".git"));
        let git_config_before = mode(&root.join(".git/config"));

        let first = lock(&root, None, false).unwrap();
        let (_, sweep) = applied(first);
        assert_eq!(sweep.files, 2);
        assert_eq!(sweep.directories, 2);
        assert_eq!(sweep.changed, 4);
        assert_eq!(mode(&root), 0o575);
        assert_eq!(mode(&sub), 0o575);
        assert_eq!(mode(&file), 0o464);
        assert_eq!(mode(&sub_file), 0o444);
        assert_eq!(mode(&root.join(".git")), git_before);
        assert_eq!(mode(&root.join(".git/config")), git_config_before);

        // idempotent: a second lock changes nothing, and the marker stays
        let second = lock(&root, None, false).unwrap();
        let (_, sweep) = applied(second);
        assert_eq!(sweep.changed, 0);
        assert_eq!(mode(&file), 0o464);
        assert!(marker_path(&root).is_file());

        // unlock adds owner write and preserves the other bits
        let unlocked = unlock(&root, None, false).unwrap();
        let (_, sweep) = applied(unlocked);
        assert_eq!(sweep.changed, 4);
        assert_eq!(mode(&root), 0o775);
        assert_eq!(mode(&sub), 0o775);
        assert_eq!(mode(&file), 0o664);
        assert_eq!(mode(&sub_file), 0o644);
        assert!(!marker_path(&root).exists());
    }

    #[cfg(unix)]
    #[test]
    fn unlock_makes_non_writable_files_owner_writable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let read_only = root.join("was-0444");
        fs::write(&read_only, "x").unwrap();
        set_mode(&read_only, 0o444);
        let outcome = lock(&root, None, false).unwrap();
        let (_, sweep) = applied(outcome);
        assert_eq!(sweep.changed, 1, "only the root directory changed");
        assert_eq!(mode(&read_only), 0o444);
        unlock(&root, None, false).unwrap();
        assert_eq!(mode(&read_only), 0o644);
    }

    #[cfg(unix)]
    #[test]
    fn relocking_locks_files_added_after_the_first_lock() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let old = root.join("old.txt");
        fs::write(&old, "old").unwrap();
        set_mode(&old, 0o644);
        lock(&root, None, false).unwrap();
        assert_eq!(mode(&old), 0o444);

        // make the directory writable again just to add a new file
        set_mode(&root, 0o755);
        let new = root.join("new.txt");
        fs::write(&new, "new").unwrap();
        set_mode(&new, 0o644);
        let outcome = lock(&root, None, false).unwrap();
        let (_, sweep) = applied(outcome);
        assert_eq!(sweep.changed, 2, "the new file and the root directory");
        assert_eq!(mode(&old), 0o444);
        assert_eq!(mode(&new), 0o444);
        assert_eq!(mode(&root), 0o555);
    }

    #[cfg(unix)]
    #[test]
    fn lock_error_rolls_back_and_keeps_no_marker() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let file = root.join("file.txt");
        fs::write(&file, "x").unwrap();
        set_mode(&file, 0o644);
        // the marker path is a directory: writing the marker fails after the
        // mode sweep has run
        fs::create_dir(marker_path(&root)).unwrap();
        let error = lock(&root, None, false).unwrap_err();
        assert!(format!("{error:#}").contains("marker"), "{error:#}");
        assert_eq!(mode(&file), 0o644, "rolled back to owner-writable");
        assert_eq!(mode(&root), 0o755, "rolled back to owner-writable");
    }

    #[cfg(unix)]
    #[test]
    fn dry_run_changes_no_modes_or_markers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let file = root.join("file.txt");
        fs::write(&file, "x").unwrap();
        set_mode(&root, 0o755);
        set_mode(&file, 0o644);

        let outcome = lock(&root, None, true).unwrap();
        let (status, sweep) = applied(outcome);
        assert!(matches!(status, Status::Locked { locked_at: Some(_) }));
        assert_eq!(sweep.changed, 2);
        assert_eq!(mode(&root), 0o755);
        assert_eq!(mode(&file), 0o644);
        assert!(!marker_path(&root).exists());

        lock(&root, None, false).unwrap();
        assert_eq!(mode(&file), 0o444);
        let outcome = unlock(&root, None, true).unwrap();
        let (_, sweep) = applied(outcome);
        assert_eq!(sweep.changed, 2);
        assert_eq!(mode(&root), 0o555);
        assert_eq!(mode(&file), 0o444);
        assert!(marker_path(&root).exists());
    }

    #[cfg(unix)]
    #[test]
    fn nested_checkouts_are_skipped_without_changing_the_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let top = root.join("top.txt");
        fs::write(&top, "top").unwrap();
        set_mode(&top, 0o644);
        set_mode(&root, 0o755);

        let nested = root.join("nested");
        fs::create_dir_all(nested.join(".git")).unwrap();
        let nested_file = nested.join("child.txt");
        fs::write(&nested_file, "child").unwrap();
        fs::write(nested.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        set_mode(&nested, 0o755);
        set_mode(&nested_file, 0o644);
        set_mode(&nested.join(".git"), 0o755);
        set_mode(&nested.join(".git/HEAD"), 0o644);

        // a nested checkout with a .git file, too
        let linked = root.join("linked-child");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join(".git"), "gitdir: /elsewhere\n").unwrap();
        let linked_file = linked.join("child.txt");
        fs::write(&linked_file, "child").unwrap();
        set_mode(&linked, 0o755);
        set_mode(&linked_file, 0o644);

        lock(&root, None, false).unwrap();
        assert_eq!(mode(&top), 0o444);
        assert_eq!(mode(&root), 0o555);
        assert_eq!(mode(&nested), 0o755);
        assert_eq!(mode(&nested_file), 0o644);
        assert_eq!(mode(&nested.join(".git")), 0o755);
        assert_eq!(mode(&nested.join(".git/HEAD")), 0o644);
        assert_eq!(mode(&linked), 0o755);
        assert_eq!(mode(&linked_file), 0o644);

        unlock(&root, None, false).unwrap();
        assert_eq!(mode(&top), 0o644);
        assert_eq!(mode(&root), 0o755);
        assert_eq!(mode(&nested), 0o755);
        assert_eq!(mode(&nested_file), 0o644);
    }

    #[cfg(unix)]
    #[test]
    fn custom_worktree_root_from_the_workspace_config_is_skipped() {
        use crate::worktree::resolve_worktree_root;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        fs::write(
            root.join(".meta.yaml"),
            r#"{"projects": {}, "worktrees_dir": "custom-worktrees"}"#,
        )
        .unwrap();
        let worktree = root.join("custom-worktrees");
        let set = worktree.join("set");
        fs::create_dir_all(&set).unwrap();
        let worktree_file = set.join("note.txt");
        fs::write(&worktree_file, "note").unwrap();
        let top = root.join("top.txt");
        fs::write(&top, "top").unwrap();
        set_mode(&root, 0o755);
        set_mode(&top, 0o644);
        set_mode(&worktree, 0o755);
        set_mode(&set, 0o755);
        set_mode(&worktree_file, 0o644);

        let workspace = crate::config::Workspace::load(&root.join(".meta.yaml")).unwrap();
        let resolved = resolve_worktree_root(Some(&workspace), &workspace.dir).unwrap();
        assert_eq!(
            resolved.canonicalize().unwrap(),
            worktree.canonicalize().unwrap()
        );
        lock(&root, Some(&resolved), false).unwrap();
        assert_eq!(mode(&top), 0o444);
        assert_eq!(mode(&root), 0o555);
        // the worktree root directory itself and its subtree are untouched
        assert_eq!(mode(&worktree), 0o755);
        assert_eq!(mode(&set), 0o755);
        assert_eq!(mode(&worktree_file), 0o644);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed_or_changed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let outside = dir.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let outside_file = outside.join("outside.txt");
        fs::write(&outside_file, "outside").unwrap();
        set_mode(&outside, 0o755);
        set_mode(&outside_file, 0o644);

        let real = root.join("real.txt");
        fs::write(&real, "real").unwrap();
        set_mode(&real, 0o644);
        let link_dir = root.join("link-dir");
        let link_file = root.join("link-file.txt");
        std::os::unix::fs::symlink(&outside, &link_dir).unwrap();
        std::os::unix::fs::symlink(&outside_file, &link_file).unwrap();
        set_mode(&root, 0o755);

        lock(&root, None, false).unwrap();
        assert_eq!(mode(&real), 0o444);
        // a symlink itself has no meaningful mode change, and its targets
        // are untouched
        assert_eq!(mode(&outside), 0o755);
        assert_eq!(mode(&outside_file), 0o644);
        assert!(fs::symlink_metadata(&link_dir)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(fs::symlink_metadata(&link_file)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[cfg(windows)]
    #[test]
    fn windows_marks_files_readonly_and_leaves_directories_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("primary");
        checkout(&root);
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let file = root.join("file.txt");
        let sub_file = sub.join("nested.txt");
        fs::write(&file, "x").unwrap();
        fs::write(&sub_file, "y").unwrap();

        let outcome = lock(&root, None, false).unwrap();
        let (_, sweep) = applied(outcome);
        assert_eq!(sweep.files, 2);
        assert_eq!(sweep.directories, 0);
        assert!(fs::metadata(&file).unwrap().permissions().readonly());
        assert!(fs::metadata(&sub_file).unwrap().permissions().readonly());
        assert!(!fs::metadata(&sub).unwrap().permissions().readonly());
        assert!(!fs::metadata(&root).unwrap().permissions().readonly());

        unlock(&root, None, false).unwrap();
        assert!(!fs::metadata(&file).unwrap().permissions().readonly());
        assert!(!fs::metadata(&sub_file).unwrap().permissions().readonly());
    }
}
