#!/usr/bin/env bats

load "${BATS_TEST_DIRNAME}/helpers/git_environment.bash"

# `meta lock`, `meta lock --status` and `meta unlock`: cooperative read-only
# locks on primary checkouts. Mode bits are checked from `ls -ld` (not
# `[ -w ]`), because the suite may run as root.

setup() {
    sandbox
    make_workspace --root-repo backend frontend
    cd "$TEST_DIR"
}

# The 10-character mode string of PATH (`-rw-r--r--`, `drwxr-xr-x`).
mode_string() {
    ls -ld "$1" | awk '{print substr($1, 1, 10)}'
}

# Fail unless PATH's owner write bit is cleared (mode character 3 is not w).
assert_readonly() {
    local mode
    mode="$(mode_string "$1")"
    case "$mode" in
        ??w*)
            echo "expected $1 to be read-only, got $mode" >&2
            return 1
            ;;
    esac
}

# Fail unless PATH's owner write bit is set (mode character 3 is w).
assert_writable() {
    local mode
    mode="$(mode_string "$1")"
    case "$mode" in
        ??w*) return 0 ;;
        *)
            echo "expected $1 to be writable, got $mode" >&2
            return 1
            ;;
    esac
}

assert_marker() {
    python3 - "$1" <<'EOF'
import json, sys
with open(sys.argv[1]) as f:
    data = json.load(f)
assert data["version"] == 1, data
assert isinstance(data["locked_at"], int), data
EOF
}

# Every path under TEST_DIR with its type, mode and (for files) content hash.
snapshot() {
    python3 - "$TEST_DIR" <<'EOF'
import hashlib, os, stat, sys
root = sys.argv[1]
for top, dirs, files in os.walk(root):
    dirs.sort()
    for name in sorted(dirs + files):
        path = os.path.join(top, name)
        st = os.lstat(path)
        line = f"{os.path.relpath(path, root)} {oct(stat.S_IMODE(st.st_mode))} {stat.S_IFMT(st.st_mode)}"
        if stat.S_ISREG(st.st_mode):
            with open(path, "rb") as f:
                line += " " + hashlib.sha256(f.read()).hexdigest()
        print(line)
EOF
}

@test "lock makes primary checkouts read-only and leaves .git and worktree dirs alone" {
    mkdir -p backend/src
    printf 'lib\n' > backend/src/lib.txt
    mkdir -p .worktrees/keep
    printf 'note\n' > .worktrees/keep/note.txt
    git_dir_before="$(mode_string backend/.git)"
    git_head_before="$(mode_string backend/.git/HEAD)"
    worktree_before="$(mode_string .worktrees)"
    worktree_file_before="$(mode_string .worktrees/keep/note.txt)"

    run "$META_BIN" lock
    [ "$status" -eq 0 ]

    assert_readonly backend/README.md
    assert_readonly backend/src/lib.txt
    assert_readonly backend/src
    assert_readonly backend
    assert_readonly frontend/README.md
    assert_readonly frontend
    assert_writable backend/.git
    assert_writable backend/.git/HEAD
    [ "$(mode_string backend/.git)" = "$git_dir_before" ]
    [ "$(mode_string backend/.git/HEAD)" = "$git_head_before" ]
    [ "$(mode_string .worktrees)" = "$worktree_before" ]
    [ "$(mode_string .worktrees/keep/note.txt)" = "$worktree_file_before" ]
    [ -f backend/.git/meta-primary-lock.json ]
    [ -f frontend/.git/meta-primary-lock.json ]
    assert_marker backend/.git/meta-primary-lock.json

    # lock is idempotent and re-applies the sweep
    run "$META_BIN" lock
    [ "$status" -eq 0 ]
    assert_readonly backend/README.md
    assert_marker backend/.git/meta-primary-lock.json

    run "$META_BIN" unlock
    [ "$status" -eq 0 ]
    assert_writable backend/README.md
    assert_writable backend/src
    assert_writable backend
    assert_writable frontend/README.md
    [ ! -e backend/.git/meta-primary-lock.json ]
    [ ! -e frontend/.git/meta-primary-lock.json ]
}

@test "meta git status still works while locked" {
    run "$META_BIN" lock
    [ "$status" -eq 0 ]

    run "$META_BIN" git status
    [ "$status" -eq 0 ]
    [[ "$output" == *"./backend"* ]]
    [[ "$output" == *"./frontend"* ]]

    run "$META_BIN" unlock
    [ "$status" -eq 0 ]
}

@test "unlock recovers without a marker" {
    run "$META_BIN" lock
    [ "$status" -eq 0 ]
    assert_readonly backend/README.md
    assert_readonly backend
    rm backend/.git/meta-primary-lock.json

    run "$META_BIN" unlock
    [ "$status" -eq 0 ]
    assert_writable backend/README.md
    assert_writable backend
    assert_writable frontend/README.md
    [ ! -e backend/.git/meta-primary-lock.json ]
    [ ! -e frontend/.git/meta-primary-lock.json ]
}

@test "locking the root checkout leaves nested child repos and the worktree dir writable" {
    printf 'root\n' > root.txt
    mkdir -p .worktrees/set
    printf 'wt\n' > .worktrees/set/note.txt
    backend_before="$(mode_string backend)"
    backend_readme_before="$(mode_string backend/README.md)"
    backend_git_before="$(mode_string backend/.git)"
    worktree_before="$(mode_string .worktrees)"
    worktree_set_before="$(mode_string .worktrees/set)"
    worktree_file_before="$(mode_string .worktrees/set/note.txt)"

    run "$META_BIN" --include . lock
    [ "$status" -eq 0 ]

    assert_readonly root.txt
    assert_readonly .
    assert_writable .git
    [ -f .git/meta-primary-lock.json ]
    [ "$(mode_string backend)" = "$backend_before" ]
    [ "$(mode_string backend/README.md)" = "$backend_readme_before" ]
    [ "$(mode_string backend/.git)" = "$backend_git_before" ]
    [ "$(mode_string .worktrees)" = "$worktree_before" ]
    [ "$(mode_string .worktrees/set)" = "$worktree_set_before" ]
    [ "$(mode_string .worktrees/set/note.txt)" = "$worktree_file_before" ]
    [ ! -e backend/.git/meta-primary-lock.json ]

    run "$META_BIN" --include . unlock
    [ "$status" -eq 0 ]
    assert_writable root.txt
    assert_writable .
    [ ! -e .git/meta-primary-lock.json ]
}

@test "--include selects only the named repos" {
    run "$META_BIN" --include backend lock
    [ "$status" -eq 0 ]
    assert_readonly backend/README.md
    assert_writable frontend/README.md
    assert_writable .
    [ -f backend/.git/meta-primary-lock.json ]
    [ ! -e frontend/.git/meta-primary-lock.json ]

    run "$META_BIN" --include backend unlock
    [ "$status" -eq 0 ]
    assert_writable backend/README.md
    [ ! -e backend/.git/meta-primary-lock.json ]
}

@test "dry-run lock and unlock change nothing" {
    before="$(snapshot)"
    run "$META_BIN" --dry-run lock
    [ "$status" -eq 0 ]
    [[ "$output" == *"would lock"* ]]
    [ "$(snapshot)" = "$before" ]
    [ ! -e backend/.git/meta-primary-lock.json ]
    [ ! -e frontend/.git/meta-primary-lock.json ]

    run "$META_BIN" lock
    [ "$status" -eq 0 ]
    locked="$(snapshot)"

    run "$META_BIN" --dry-run unlock
    [ "$status" -eq 0 ]
    [[ "$output" == *"would unlock"* ]]
    [ "$(snapshot)" = "$locked" ]
    [ -f backend/.git/meta-primary-lock.json ]

    run "$META_BIN" unlock
    [ "$status" -eq 0 ]
}

@test "lock --status reports state and changes nothing" {
    before="$(snapshot)"
    run "$META_BIN" --json lock --status
    [ "$status" -eq 0 ]
    jq -e '.success == true and ([.results[].data.status] | all(. == "unlocked"))' <<< "$output"
    [ "$(snapshot)" = "$before" ]
    [ ! -e backend/.git/meta-primary-lock.json ]

    run "$META_BIN" lock
    [ "$status" -eq 0 ]
    locked="$(snapshot)"
    run "$META_BIN" --json lock --status
    [ "$status" -eq 0 ]
    jq -e '.success == true and ([.results[].data | (.status == "locked" and (.locked_at | type) == "number")] | all)' <<< "$output"
    [ "$(snapshot)" = "$locked" ]

    run "$META_BIN" unlock
    [ "$status" -eq 0 ]
}
