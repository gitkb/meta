#!/usr/bin/env bats

load "${BATS_TEST_DIRNAME}/helpers/git_environment.bash"
bats_require_minimum_version 1.5.0

# Integration tests for `meta project list` / `meta project ls`

setup() {
    sandbox
    cat > "$TEST_DIR/.meta.yaml" <<'EOF'
{
    "projects": {
        "frontend": "git@github.com:org/frontend.git",
        "backend": "git@github.com:org/backend.git",
        "shared": "git@github.com:org/shared.git"
    }
}
EOF
    make_workspace --init-only frontend backend shared
    cd "$TEST_DIR"
}

@test "meta project list shows all projects" {
    run "$META_BIN" project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"frontend"* ]]
    [[ "$output" == *"backend"* ]]
    [[ "$output" == *"shared"* ]]
}

@test "meta project ls is an alias for list" {
    run "$META_BIN" project ls
    [ "$status" -eq 0 ]
    [[ "$output" == *"frontend"* ]]
    [[ "$output" == *"backend"* ]]
    [[ "$output" == *"shared"* ]]
}

@test "meta project list --json outputs valid JSON" {
    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    # Validate it's parseable JSON
    echo "$output" | python3 -c "import sys, json; json.load(sys.stdin)"
}

@test "meta project list --json contains project data" {
    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
names = [p['name'] for p in projects]
assert 'frontend' in names, f'frontend not in {names}'
assert 'backend' in names, f'backend not in {names}'
assert 'shared' in names, f'shared not in {names}'
"
}

@test "meta -r --json project list gives a project's branch: and none for the remote's default" {
    printf '%s\n' '{"projects": {"frontend": "git@github.com:org/frontend.git",' \
        '"backend": {"repo": "git@github.com:org/backend.git", "branch": "release/1.x"},' \
        '"shared": "git@github.com:org/shared.git"}}' > .meta.yaml
    run "$META_BIN" -r --json project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data | {(.name): .branch}] | add == {".": null, "frontend": null, "backend": "release/1.x", "shared": null}' <<<"$output"
    # absent, not null, for the remote's default
    jq -e '[.results[].data | select(.name == "frontend") | has("branch")] == [false]' <<<"$output"
}

@test "a branch: git doesn't take for a branch name is a warning naming the project" {
    printf '%s\n' '{"projects": {"backend": {"repo": "git@github.com:org/backend.git", "branch": "a..b"}}}' > .meta.yaml
    run "$META_BIN" project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"warning: Invalid branch of project 'backend' in "*"branch 'a..b' is not a name git takes for a branch"* ]]
}

@test "meta project list --json includes repo URLs" {
    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
repos = {p['name']: p.get('repo') for p in projects}
assert repos['frontend'] == 'git@github.com:org/frontend.git'
assert repos['backend'] == 'git@github.com:org/backend.git'
"
}

@test "meta project list --recursive discovers nested projects" {
    # Create a nested .meta.yaml inside frontend
    cat > "$TEST_DIR/frontend/.meta.yaml" <<'EOF'
{
    "projects": {
        "frontend-lib": "git@github.com:org/frontend-lib.git"
    }
}
EOF
    mkdir -p "$TEST_DIR/frontend/frontend-lib"

    run "$META_BIN" --recursive project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"frontend"* ]]
    [[ "$output" == *"frontend-lib"* ]]
}

@test "meta project list --recursive --json includes nested projects" {
    cat > "$TEST_DIR/frontend/.meta.yaml" <<'EOF'
{
    "projects": {
        "frontend-lib": "git@github.com:org/frontend-lib.git"
    }
}
EOF
    mkdir -p "$TEST_DIR/frontend/frontend-lib"

    run "$META_BIN" --recursive --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
# Find the frontend project
frontend = next(p for p in projects if p['name'] == 'frontend')
assert frontend.get('is_meta') == True, 'frontend should be marked as meta'
child = next(p for p in projects if p['name'] == 'frontend-lib')
assert child['path'] == 'frontend/frontend-lib', child
"
}

@test "meta project list with extended format shows tags" {
    cat > "$TEST_DIR/.meta.yaml" <<'EOF'
{
    "projects": {
        "frontend": {
            "repo": "git@github.com:org/frontend.git",
            "tags": ["ui", "react"]
        },
        "backend": {
            "repo": "git@github.com:org/backend.git",
            "tags": ["api"]
        }
    }
}
EOF

    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
frontend = next(p for p in projects if p['name'] == 'frontend')
assert 'ui' in frontend['tags']
assert 'react' in frontend['tags']
backend = next(p for p in projects if p['name'] == 'backend')
assert 'api' in backend['tags']
"
}

@test "meta project list with no .meta.yaml file shows error" {
    rm "$TEST_DIR/.meta.yaml"
    run "$META_BIN" project list
    [ "$status" -ne 0 ]
    [[ "$output" == *".meta.yaml"* ]]
    run --separate-stderr "$META_BIN" --json project list
    [ "$status" -ne 0 ]
    jq -e '.success == false and .error.code == "not-found"' <<<"$output"
}

@test "meta project list with YAML config" {
    cat > "$TEST_DIR/.meta.yaml" <<'EOF'
projects:
  frontend:
    repo: "git@github.com:org/frontend.git"
    tags: ["ui"]
  backend:
    repo: "git@github.com:org/backend.git"
EOF

    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
names = [p['name'] for p in projects]
assert 'frontend' in names
assert 'backend' in names
"
}

@test "meta project list handles nested meta repos" {
    # Verify nested meta repo entries (repo + meta: true) are handled correctly
    cat > "$TEST_DIR/.meta.yaml" <<'EOF'
{
    "projects": {
        "backend": "git@github.com:org/backend.git",
        "vendor": {"repo": "git@github.com:org/vendor.git", "meta": true}
    }
}
EOF
    mkdir -p "$TEST_DIR/vendor"

    run "$META_BIN" project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"vendor"* ]]
    [[ "$output" == *"backend"* ]]
}

@test "meta project list --json includes nested meta repos" {
    cat > "$TEST_DIR/.meta.yaml" <<'EOF'
{
    "projects": {
        "backend": "git@github.com:org/backend.git",
        "vendor": {"repo": "git@github.com:org/vendor.git", "meta": true}
    }
}
EOF
    mkdir -p "$TEST_DIR/vendor"

    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
names = [p['name'] for p in projects]
assert 'vendor' in names, f'vendor not in {names}'
assert 'backend' in names, f'backend not in {names}'
# vendor should have a repo (nested meta repos are regular repos that happen to contain .meta.yaml)
vendor = next(p for p in projects if p['name'] == 'vendor')
assert vendor.get('repo') == 'git@github.com:org/vendor.git', f'vendor should have repo: {vendor}'
"
}

@test "meta project list --recursive shows nested meta repo children" {
    # Setup: vendor is a nested meta repo with nested-lib inside
    cat > "$TEST_DIR/.meta.yaml" <<'EOF'
{
    "projects": {
        "backend": "git@github.com:org/backend.git",
        "vendor": {"repo": "git@github.com:org/vendor.git", "meta": true}
    }
}
EOF
    mkdir -p "$TEST_DIR/vendor/nested-lib"
    cat > "$TEST_DIR/vendor/.meta.yaml" <<'EOF'
{"projects": {"nested-lib": "git@github.com:org/nested-lib.git"}}
EOF

    run "$META_BIN" --recursive project list
    [ "$status" -eq 0 ]
    # Should show vendor's child project
    [[ "$output" == *"nested-lib"* ]]
    [[ "$output" == *"vendor"* ]]
    [[ "$output" == *"backend"* ]]
}

@test "meta -A project list from nested meta-repo shows root tree" {
    # Create a nested .meta.yaml inside frontend
    cat > "$TEST_DIR/frontend/.meta.yaml" <<'EOF'
{
    "projects": {
        "frontend-lib": "git@github.com:org/frontend-lib.git"
    }
}
EOF
    mkdir -p "$TEST_DIR/frontend/frontend-lib"

    # Run from inside the nested meta-repo (frontend/)
    cd "$TEST_DIR/frontend"
    run "$META_BIN" -A --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
# Should show ROOT's projects (frontend, backend, shared), not frontend's
names = [p['name'] for p in projects]
assert 'frontend' in names, f'frontend not in root projects: {names}'
assert 'backend' in names, f'backend not in root projects: {names}'
assert 'shared' in names, f'shared not in root projects: {names}'
# cwd field should be present and absolute
root = projects[0]
assert root['name'] == '.', root
import os
assert os.path.realpath(root['cwd']) == os.path.realpath(os.getcwd()), f'cwd should be where meta ran: {root}'
"
}

@test "meta project list --json includes cwd field" {
    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
assert projects[0]['name'] == '.', 'the root comes first'
cwd = projects[0]['cwd']
assert cwd.startswith('/'), f'cwd should be absolute path: {cwd}'
assert all('cwd' not in p for p in projects[1:])
"
}

@test "meta project list --recursive --json shows nested paths" {
    # Setup: vendor is a nested meta repo with nested-lib inside
    cat > "$TEST_DIR/.meta.yaml" <<'EOF'
{
    "projects": {
        "backend": "git@github.com:org/backend.git",
        "vendor": {"repo": "git@github.com:org/vendor.git", "meta": true}
    }
}
EOF
    mkdir -p "$TEST_DIR/vendor/nested-lib"
    cat > "$TEST_DIR/vendor/.meta.yaml" <<'EOF'
{"projects": {"nested-lib": "git@github.com:org/nested-lib.git"}}
EOF

    run "$META_BIN" --recursive --json project list
    [ "$status" -eq 0 ]
    echo "$output" | python3 -c "
import sys, json
data = json.load(sys.stdin)
projects = [r['data'] for r in data['results']]
# Find vendor node
vendor = next((p for p in projects if p['name'] == 'vendor'), None)
assert vendor is not None and vendor['is_meta'], f'vendor not found: {projects}'
# nested-lib is listed at its path under vendor
nested_lib = next((p for p in projects if p['name'] == 'nested-lib'), None)
assert nested_lib is not None, f'nested-lib not found: {projects}'
assert nested_lib['path'] == 'vendor/nested-lib', nested_lib
"
}

@test "meta project list takes a project path outside the workspace" {
    for path in "../../outside" "/abs/outside"; do
        printf '{"projects": {"sib": {"repo": "u", "path": "%s"}}}' "$path" > .meta.yaml
        run "$META_BIN" --json project list
        [ "$status" -eq 0 ]
        [[ "$output" == *"\"path\": \"$path\""* ]]
    done
    # but not the workspace's own folder, nor git's data
    for path in "." ".git/x"; do
        printf '{"projects": {"evil": {"repo": "u", "path": "%s"}}}' "$path" > .meta.yaml
        run "$META_BIN" project list
        [ "$status" -ne 0 ]
        [[ "$output" == *"Invalid project 'evil' in"* ]]
    done
}

@test "meta project list takes a project reached through a symlink out of the workspace" {
    OUTSIDE="$(cd "$(mktemp -d)" && pwd -P)"
    ln -s "$OUTSIDE" linked
    echo '{"projects": {"linked": "git@github.com:org/linked.git"}}' > .meta.yaml
    run "$META_BIN" project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"linked"* ]]
}

@test "meta project list never prints terminal escapes from .meta.yaml" {
    # Name, path and tag carry OSC/CSI sequences and a newline
    cat > .meta.yaml <<'J'
{"projects": {"x\u001b]0;TITLE\u0007": {"repo": "u", "path": "t\u001b[2J", "tags": ["n\nfake"]}}}
J
    run "$META_BIN" project list
    [ "$status" -ne 0 ]
    [[ "$output" != *$'\e'* ]]
    [[ "$output" != *$'\a'* ]]
    [[ "$output" == *'x\u{1b}]0;TITLE\u{7}'* ]]
}

@test "an unknown project subcommand is escaped on one line" {
    run "$META_BIN" project $'bad\033[2J\nFORGED'
    [[ "$output" != *$'\033'* ]]
    [[ "$output" != *$'\nFORGED'* ]]
    [[ "$output" == *"unrecognized command"* ]]
}

filtered_config() {
    cat > "$TEST_DIR/.meta.yaml" <<'YAML'
projects:
  frontend:
    repo: git@github.com:org/frontend.git
    tags: [ui, react]
  backend:
    repo: git@github.com:org/backend.git
    tags: [api, backend]
  shared:
    repo: git@github.com:org/shared.git
    tags: [api]
  api:
    repo: git@github.com:org/api.git
    tags: [api]
  api-legacy:
    repo: git@github.com:org/api-legacy.git
    tags: [legacy]
  core-lib:
    repo: git@github.com:org/core.git
    path: libs/core
YAML
}

@test "project list with no selector keeps printing every project" {
    filtered_config
    run "$META_BIN" --json project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == [".", "api", "api-legacy", "backend", "core-lib", "frontend", "shared"]' <<<"$output"
    jq -e '[.results[] | select(.data.name != ".") | .data | has("name") and has("path") and has("repo") and has("tags") and has("meta") and has("is_meta")] | all' <<<"$output"
    jq -e '.results[0].data | has("name") and has("path") and has("tags") and has("meta") and has("is_meta")' <<<"$output"
    jq -e '.results[0].data.meta == true and .results[0].data.is_meta == true' <<<"$output"
    jq -e '.results[] | select(.data.name == "core-lib") | .data.path == "libs/core"' <<<"$output"
    run "$META_BIN" project list
    [ "$status" -eq 0 ]
    [ "${lines[0]}" = ". (no remote)" ]
    [ "${#lines[@]}" -eq 7 ]
    [[ "$output" == *"core-lib → libs/core"* ]]
}

@test "project list --tag selects tagged projects and never the root" {
    filtered_config
    run "$META_BIN" --json --tag api project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["api", "backend", "shared"]' <<<"$output"
    run "$META_BIN" --tag api project list
    [ "$status" -eq 0 ]
    [[ "$output" != *". ("* ]]
    [[ "$output" != *"api-legacy"* && "$output" != *"frontend"* && "$output" != *"core-lib"* ]]
    [[ "$output" == *"api (git@github.com:org/api.git) [api]"* ]]
    run "$META_BIN" --json --tag api,ui project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["api", "backend", "frontend", "shared"]' <<<"$output"
}

@test "project list --include matches whole names and paths" {
    filtered_config
    run "$META_BIN" --json --include api project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["api"]' <<<"$output"
    run "$META_BIN" --include api project list
    [ "$status" -eq 0 ]
    [[ "$output" != *"api-legacy"* ]]
    for value in core-lib libs/core ./libs/core/; do
        run "$META_BIN" --json --include "$value" project list
        [ "$status" -eq 0 ]
        jq -e '[.results[] | {name: .data.name, path: .data.path}] == [{"name": "core-lib", "path": "libs/core"}]' <<<"$output"
    done
    run "$META_BIN" --json --include . project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["."]' <<<"$output"
    run "$META_BIN" --json --include frontend --include api project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["api", "frontend"]' <<<"$output"
}

@test "project list --exclude removes named projects and keeps the root" {
    filtered_config
    run "$META_BIN" --json --exclude api-legacy project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == [".", "api", "backend", "core-lib", "frontend", "shared"]' <<<"$output"
    run "$META_BIN" --json --exclude . project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["api", "api-legacy", "backend", "core-lib", "frontend", "shared"]' <<<"$output"
    run "$META_BIN" --exclude . project list
    [ "$status" -eq 0 ]
    [[ "$output" != *". ("* ]]
}

@test "project list combines tag, include and exclude" {
    filtered_config
    run "$META_BIN" --json --tag api --exclude shared project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["api", "backend"]' <<<"$output"
    run "$META_BIN" --json --include . --tag ui project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == [".", "frontend"]' <<<"$output"
    run "$META_BIN" --json --include frontend --tag api --exclude backend project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["api", "frontend", "shared"]' <<<"$output"
    run "$META_BIN" --json --include . --tag ui --exclude . project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["frontend"]' <<<"$output"
}

@test "project list errors on unknown tags and projects listing known values" {
    filtered_config
    run "$META_BIN" --tag nosuch project list
    [ "$status" -ne 0 ]
    [[ "$output" == *"--tag 'nosuch' is no project's tag"*"the tags are api, backend, legacy, react, ui"* ]]
    run "$META_BIN" --include nosuch project list
    [ "$status" -ne 0 ]
    [[ "$output" == *"--include 'nosuch' names none of the repos"*"The repos here are ., api, api-legacy, backend, core-lib (libs/core), frontend, shared."* ]]
    run "$META_BIN" --exclude nosuch project list
    [ "$status" -ne 0 ]
    [[ "$output" == *"--exclude 'nosuch' names none of the repos"*"The repos here are"*"api-legacy"* ]]
    run "$META_BIN" --include api --exclude api project list
    [ "$status" -ne 0 ]
    [[ "$output" == *"leave no repo"* ]]
    run --separate-stderr "$META_BIN" --json --tag nosuch project list
    [ "$status" -ne 0 ]
    jq -e '.success == false and (.error.message | contains("--tag \u0027nosuch\u0027 is no project\u0027s tag")) and (.error.message | contains("the tags are api, backend, legacy, react, ui"))' <<<"$output"
}

@test "project list --json keeps the project fields when filtered" {
    filtered_config
    run "$META_BIN" --json --tag api --exclude shared project list
    [ "$status" -eq 0 ]
    jq -e '.results | map(.project) == ["api", "backend"]' <<<"$output"
    jq -e '[.results[].data | has("name") and has("path") and has("repo") and has("tags") and has("meta") and has("is_meta")] | all' <<<"$output"
    jq -e '.results[0].data == {"name": "api", "path": "api", "repo": "git@github.com:org/api.git", "tags": ["api"], "meta": false, "is_meta": false}' <<<"$output"
    jq -e '.results[1].data.tags == ["api", "backend"]' <<<"$output"
    jq -e '[.results[].data | has("cwd")] | any | not' <<<"$output"
}

@test "project list filters nested projects with -r in tree and record order" {
    filtered_config
    mkdir -p "$TEST_DIR/frontend/frontend-lib"
    cat > "$TEST_DIR/frontend/.meta.yaml" <<'EOF'
{"projects": {"frontend-lib": {"repo": "git@github.com:org/frontend-lib.git", "tags": ["lib"]}}}
EOF
    run "$META_BIN" -r --json --tag lib project list
    [ "$status" -eq 0 ]
    jq -e '[.results[] | {project: .project, name: .data.name, path: .data.path}] == [{"project": "frontend/frontend-lib", "name": "frontend-lib", "path": "frontend/frontend-lib"}]' <<<"$output"
    run "$META_BIN" -r --tag lib project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"frontend-lib"*"frontend/frontend-lib"* ]]
    [[ "$output" != *". ("* && "$output" != *"frontend (git@"* ]]
    run "$META_BIN" -r --json --tag ui project list
    [ "$status" -eq 0 ]
    jq -e '[.results[].data.name] == ["frontend"]' <<<"$output"
    run "$META_BIN" -r --tag ui project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"frontend (git@github.com:org/frontend.git)"* ]]
    [[ "$output" != *"frontend-lib"* ]]
}

@test "project dependents still refuses include, exclude and tag" {
    filtered_config
    for flag in --tag --include --exclude; do
        value=frontend
        [ "$flag" = --tag ] && value=ui
        run "$META_BIN" "$flag" "$value" project dependents frontend
        [ "$status" -ne 0 ]
        [[ "$output" == *"meta project dependents finds its repos itself"*"it does not take --include/--exclude/--tag"* ]]
        run "$META_BIN" project dependents frontend "$flag" "$value"
        [ "$status" -eq 2 ]
        [[ "$output" == *"unexpected argument"*"doesn't take it"* ]]
    done
}

@test "meta options after project list get a tip with the line to run" {
    filtered_config
    for trailing in "--include frontend" "--include=frontend" "-ifrontend"; do
        run "$META_BIN" project list $trailing
        [ "$status" -eq 2 ]
        [[ "$output" == *"unexpected argument"*"is an option of meta itself: it goes before the command"* ]]
    done
}

@test "meta project check names the command that clones what is missing" {
    rm -rf "$TEST_DIR/shared"
    run "$META_BIN" project check
    [ "$status" -ne 0 ]
    [[ "$output" == *"shared: not cloned (run 'meta git update')"* ]]
    [[ "$output" != *"meta project update"* ]]
}

@test "project check checks only the projects a filter selects" {
    cat > "$TEST_DIR/.meta.yaml" <<'YAML'
projects:
  frontend:
    repo: git@github.com:org/frontend.git
    tags: [ui]
  gone:
    repo: git@github.com:org/gone.git
    tags: [api]
YAML
    git -C "$TEST_DIR/frontend" remote add origin git@github.com:org/frontend.git
    run "$META_BIN" --tag ui project check
    [ "$status" -eq 0 ]
    [[ "$output" == *"All projects are cloned"* ]]
    run "$META_BIN" --tag api project check
    [ "$status" -ne 0 ]
    [[ "$output" == *"gone: not cloned"* ]]
    run "$META_BIN" --tag api project dependents frontend
    [ "$status" -ne 0 ]
    [[ "$output" == *"does not take --include/--exclude/--tag"* ]]
    # a usage error's envelope names the command it is about
    run --separate-stderr "$META_BIN" --json project dependents
    [ "$status" -eq 2 ]
    [ "$(jq -r '.command + " " + .error.code' <<<"$output")" = "project dependents usage" ]
}

# root (frontend backend shared, platform) > platform (api, infra) > infra (tf)
reach_tree() {
    mkdir -p .meta/plugins
    cp "$META_BIN_DIR/meta-git" .meta/plugins/meta-git
    printf '{"projects": {"frontend": "git@github.com:org/frontend.git", "backend": "git@github.com:org/backend.git", "shared": "git@github.com:org/shared.git", "platform": {"repo": "git@github.com:org/platform.git", "meta": true}}}\n' > .meta.yaml
    mkdir -p platform/api platform/infra/tf
    printf '{"projects": {"api": {"repo": "git@github.com:org/api.git", "depends_on": ["infra"]}, "infra": {"repo": "git@github.com:org/infra.git", "meta": true}}}\n' > platform/.meta.yaml
    printf '{"projects": {"tf": "git@github.com:org/tf.git"}}\n' > platform/infra/.meta.yaml
    for repo in . frontend platform platform/api platform/infra platform/infra/tf; do
        git init --quiet "$repo"
        git -C "$repo" commit --quiet --allow-empty -m init
    done
}

paths() { jq -r '[.results[].project] | join(" ")'; }

@test "the -A tip comes only for a value or tag that names something outside" {
    reach_tree
    printf '{"projects": {"frontend": {"repo": "git@github.com:org/frontend.git", "tags": ["backend", "ui"]}, "platform": {"repo": "git@github.com:org/platform.git", "meta": true}}}\n' > .meta.yaml
    printf '{"projects": {"api": {"repo": "git@github.com:org/api.git", "tags": ["backend"]}, "infra": {"repo": "git@github.com:org/infra.git", "meta": true}}}\n' > platform/.meta.yaml
    cd platform
    # nothing outside was named: the backend repos here, less api, are none
    run "$META_BIN" -r --tag backend --exclude platform/api exec -- true
    [ "$status" -ne 0 ]
    [[ "$output" != *"-A reaches"* ]]
    [[ "$output" != *"outside platform"* ]]
    # a tag only a repo outside has: the tip, and its line runs there
    run "$META_BIN" -r --tag ui exec -- true
    [ "$status" -ne 0 ]
    [[ "$output" == *"names a repo or tag outside platform, where -r starts"*"as in meta -A --tag ui exec -- true"* ]]
    run "$META_BIN" -A --tag ui exec -- true
    [ "$status" -eq 0 ]
}

@test "plain reaches the nearest .meta.yaml, -r the meta repos under it, -A the whole workspace" {
    reach_tree
    cd platform
    run --separate-stderr "$META_BIN" --json exec -- true
    [ "$(paths <<<"$output")" = ". api infra" ]
    # -r goes down from here, not up to the root; repos named from the root
    run --separate-stderr "$META_BIN" -r --json exec -- true
    [ "$(paths <<<"$output")" = "platform platform/api platform/infra platform/infra/tf" ]
    # --depth counts from where -r starts
    run --separate-stderr "$META_BIN" -r --depth 0 --json exec -- true
    [ "$(paths <<<"$output")" = "platform platform/api platform/infra" ]
    run --separate-stderr "$META_BIN" -A --json exec -- true
    [[ "$(paths <<<"$output")" == ". backend frontend platform platform/api platform/infra platform/infra/tf shared" ]]
    # a repo outside where -r starts: the tip names -A, with the line
    run "$META_BIN" -r --include frontend exec -- true
    [ "$status" -ne 0 ]
    [[ "$output" == *"outside platform, where -r starts"*"as in meta -A --include frontend exec -- true"* ]]
    run --separate-stderr "$META_BIN" -r --include platform/infra/tf --json exec -- true
    [ "$(paths <<<"$output")" = "platform/infra/tf" ]
    # past --depth is not outside: no -A tip; the -A line keeps --depth
    run "$META_BIN" -r --depth 0 --include platform/infra/tf exec -- true
    [ "$status" -ne 0 ]
    [[ "$output" != *"-A reaches"* ]]
    run "$META_BIN" -r --depth 1 --include frontend exec -- true
    [[ "$output" == *"as in meta -A --depth 1 --include frontend exec -- true"* ]]
    # an --exclude of a repo outside gets it too
    run "$META_BIN" -r --include platform/api --exclude frontend exec -- true
    [[ "$output" == *"as in meta -A --include platform/api --exclude frontend exec -- true"* ]]
    # -r context names the first level as their config does, so depends_on holds
    run --separate-stderr "$META_BIN" -r --json context --no-status
    [ "$(jq -c '.results[0].data.dependencies' <<<"$output")" = '{"api":["infra"]}' ]
    # -r in a cluster: the -A line has it as -A
    run "$META_BIN" -rs --include frontend exec -- true
    [[ "$output" == *"as in meta -As --include frontend exec -- true"* ]]
    # the plugins that find their repos themselves reach as far
    run "$META_BIN" -r project list
    [[ "$output" == *"tf"* ]]
    [[ "$output" != *"frontend"* ]]
    run "$META_BIN" -A project list
    [[ "$output" == *"frontend"* && "$output" == *"tf"* ]]
    run "$META_BIN" project list
    [ "$status" -eq 0 ]
    [[ "$output" == *"api"* ]]
    [[ "$output" != *"tf"* && "$output" != *"frontend"* ]]
    mv infra/tf "$BATS_TEST_TMPDIR/tf"
    mv ../backend "$BATS_TEST_TMPDIR/backend"
    run "$META_BIN" -A --dry-run git update
    [ "$status" -eq 0 ]
    [[ "$output" == *"org/backend.git"* && "$output" == *"org/tf.git"* ]]
    run "$META_BIN" -r --dry-run git update
    [ "$status" -eq 0 ]
    [[ "$output" == *"org/tf.git"* ]]
    [[ "$output" != *"backend"* ]]
    mv "$BATS_TEST_TMPDIR/tf" infra/tf
    mv "$BATS_TEST_TMPDIR/backend" ../backend
    # worktree create: --repo across the meta repos -r or -A reaches
    run "$META_BIN" -r --dry-run git worktree create t --repo infra/tf --no-deps
    [ "$status" -eq 0 ]
    run "$META_BIN" -r --dry-run git worktree create t --repo frontend --no-deps
    [ "$status" -ne 0 ]
    run "$META_BIN" -A --dry-run git worktree create t --repo frontend --no-deps
    [ "$status" -eq 0 ]
    # --depth limits how far down -r looks for --repo
    run "$META_BIN" -r --depth 0 --dry-run git worktree create t --repo infra/tf --no-deps
    [ "$status" -ne 0 ]
    # at the root, -r and -A reach the same repos
    cd "$TEST_DIR"
    # a nested project's depends_on names its siblings, by their paths here
    run --separate-stderr "$META_BIN" -r --json context --no-status
    [ "$(jq -c '.results[0].data.dependencies' <<<"$output")" = '{"platform/api":["platform/infra"]}' ]
    run --separate-stderr "$META_BIN" -r --json exec -- true
    r="$(paths <<<"$output")"
    run --separate-stderr "$META_BIN" -A --json exec -- true
    [ "$(paths <<<"$output")" = "$r" ]
}
