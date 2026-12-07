#!/usr/bin/env bash
# Build the fictional "acme" workspace the README recordings run on: a meta
# repo, four meta repos nested in it, and 38 small repos under those, all as
# local bare git remotes. Nothing is fetched or published.
#
#   scripts/demo-fixture.sh [DIR]            build DIR/remotes (default /tmp/acme)
#   scripts/demo-fixture.sh work [DIR]       in the clone at DIR/acme, leave an edit
#                                            in services/api and a commit in services/auth
#   scripts/demo-fixture.sh teammate [DIR]   push, as a teammate would, a commit
#                                            that adds services/reports
#
# Then try meta on it:
#
#   cd /tmp/acme && meta -r git clone remotes/acme.git
#
# Running it again rebuilds DIR from nothing. It refuses a DIR it did not make.
# shellcheck disable=SC2034  # the lists of names are read through ${!group}
set -euo pipefail

mode=build
case "${1:-}" in
work | teammate)
	mode=$1
	shift
	;;
esac
dir=${1:-/tmp/acme}
marker=.meta-demo-fixture

# git works on the repos this script names, whatever repo the caller's
# environment selects
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR GIT_PREFIX

# The same commits every run, whoever runs it: no user config, fixed author and dates
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME="Acme Dev" GIT_AUTHOR_EMAIL=dev@acme.example
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
export GIT_AUTHOR_DATE="2026-01-05T09:00:00Z" GIT_COMMITTER_DATE="2026-01-05T09:00:00Z"

services="api auth billing search notifications gateway payments users orders inventory analytics scheduler"
clients="web mobile desktop admin cli sdk-js sdk-python design-system"
infra="terraform helm ci monitoring runners secrets dns images"
libs="core proto logging config testing auth-client http errors"

# tags_of GROUP NAME: the project's tags
tags_of() {
	case "$1/$2" in
	services/analytics | services/scheduler | services/reports) echo "backend, python" ;;
	services/api | services/auth | services/billing | services/gateway | services/payments) echo "backend, rust" ;;
	services/*) echo "backend, go" ;;
	clients/sdk-python) echo "frontend, python" ;;
	clients/*) echo "frontend, typescript" ;;
	infra/*) echo "infra" ;;
	libs/*) echo "shared" ;;
	esac
}

# deps_of GROUP NAME: what the project depends on. A repo of the same meta
# repo by its name, one of another by its path from the workspace root.
deps_of() {
	case "$1/$2" in
	services/api) echo "auth, libs/proto" ;;
	services/auth | services/billing | services/users | services/orders) echo "libs/core" ;;
	services/gateway) echo "api" ;;
	services/payments) echo "billing" ;;
	clients/web | clients/mobile) echo "sdk-js" ;;
	clients/sdk-js | clients/sdk-python) echo "services/api" ;;
	clients/admin | clients/desktop) echo "design-system" ;;
	libs/http | libs/auth-client) echo "core" ;;
	esac
}

# yaml_str VALUE: VALUE as a double-quoted YAML string, so a path with a
# `#`, a `: ` or a quote in it stays one value
yaml_str() {
	local value=${1//\\/\\\\}
	printf '"%s"' "${value//\"/\\\"}"
}

# commit_and_publish WORK REMOTE MESSAGE: commit all of WORK, make REMOTE a bare copy
commit_and_publish() {
	git -C "$1" add -A
	git -C "$1" commit -q -m "$3"
	mkdir -p "$(dirname "$2")"
	git clone -q --bare "$1" "$2"
}

# files NAME GROUP WORK: a leaf repo's content
files() {
	local name=$1 group=$2 work=$3
	printf '# %s\n\nPart of the acme workspace (%s).\n' "$name" "$group" >"$work/README.md"
	mkdir -p "$work/src"
	case "$group/$name" in
	services/api)
		cat >"$work/openapi.yaml" <<'EOF'
openapi: 3.1.0
info: {title: acme api, version: 1.4.0}
components:
  schemas:
    User:
      type: object
      required: [id, user_name]
      properties:
        id: {type: string}
        user_name: {type: string}
        email: {type: string}
EOF
		cat >"$work/src/user.rs" <<'EOF'
pub struct User {
    pub id: String,
    pub user_name: String,
    pub email: String,
}
EOF
		;;
	clients/sdk-js)
		cat >"$work/src/user.ts" <<'EOF'
export interface User {
  id: string;
  user_name: string;
  email: string;
}

export async function getUser(id: string): Promise<User> {
  const res = await fetch(`/api/users/${id}`);
  return res.json();
}
EOF
		;;
	clients/web)
		cat >"$work/src/profile.ts" <<'EOF'
import { getUser } from "@acme/sdk";

export async function profileTitle(id: string): Promise<string> {
  const user = await getUser(id);
  return `Profile of ${user.user_name}`;
}
EOF
		;;
	clients/mobile)
		cat >"$work/src/greeting.ts" <<'EOF'
import { getUser } from "@acme/sdk";

export async function greeting(id: string): Promise<string> {
  const user = await getUser(id);
  return `Hello, ${user.user_name}!`;
}
EOF
		;;
	*)
		printf '// %s\n' "$name" >"$work/src/main.txt"
		;;
	esac
}

# group_config GROUP NAMES...: a nested meta repo's .meta.yaml
group_config() {
	local group=$1 name tags deps
	shift
	echo "projects:"
	for name in "$@"; do
		tags=$(tags_of "$group" "$name")
		deps=$(deps_of "$group" "$name")
		echo "  $name:"
		echo "    repo: $(yaml_str "$remotes/$group/$name.git")"
		echo "    tags: [$tags]"
		[ -z "$deps" ] || echo "    depends_on: [$deps]"
	done
}

build() {
	if [ -e "$dir" ] && [ ! -e "$dir/$marker" ]; then
		echo "demo-fixture: $dir exists and this script did not make it; choose another DIR or remove it" >&2
		exit 1
	fi
	rm -rf "$dir"
	mkdir -p "$dir"
	dir=$(cd "$dir" && pwd)
	remotes=$dir/remotes
	touch "$dir/$marker"
	tmp=$(mktemp -d)

	local group name work count=0
	for group in services clients infra libs; do
		local names=${!group}
		for name in $names reports; do
			# reports exists only in services, and no config lists it yet
			[ "$name" != reports ] || [ "$group" = services ] || continue
			work=$tmp/$group/$name
			git init -q -b main "$work"
			files "$name" "$group" "$work"
			commit_and_publish "$work" "$remotes/$group/$name.git" "feat: start $name"
			count=$((count + 1))
		done
		work=$tmp/$group/.self
		git init -q -b main "$work"
		# shellcheck disable=SC2086
		group_config "$group" $names >"$work/.meta.yaml"
		# shellcheck disable=SC2086
		printf '/%s/\n' $names >"$work/.gitignore"
		printf '# %s\n\nThe acme %s repos.\n' "$group" "$group" >"$work/README.md"
		commit_and_publish "$work" "$remotes/$group.git" "chore: list the $group repos"
		count=$((count + 1))
	done

	for name in docs handbook; do
		work=$tmp/$name
		git init -q -b main "$work"
		printf '# %s\n' "$name" >"$work/README.md"
		commit_and_publish "$work" "$remotes/$name.git" "docs: start $name"
		count=$((count + 1))
	done

	work=$tmp/acme
	git init -q -b main "$work"
	{
		echo "projects:"
		for group in services clients infra libs; do
			echo "  $group:"
			echo "    repo: $(yaml_str "$remotes/$group.git")"
			echo "    meta: true"
		done
		for name in docs handbook; do
			echo "  $name:"
			echo "    repo: $(yaml_str "$remotes/$name.git")"
			echo "    tags: [docs]"
		done
	} >"$work/.meta.yaml"
	printf '/%s/\n' services clients infra libs docs handbook >"$work/.gitignore"
	printf '/.worktrees/\n' >>"$work/.gitignore"
	printf '# acme\n\nThe acme workspace: every acme repo, as one graph.\n' >"$work/README.md"
	cat >"$work/AGENTS.md" <<'EOF'
# acme workspace

A meta workspace: `meta -r project list` shows every repo.

- The checkout you start in stays on `main`. Make every change in a meta
  worktree set that holds only the repos the change touches; the
  `meta-worktree` skill says how.
- Name the set, and so its branch, for the change.
EOF
	echo '@AGENTS.md' >"$work/CLAUDE.md"
	commit_and_publish "$work" "$remotes/acme.git" "chore: start the acme workspace"
	count=$((count + 1))

	echo "Built $count repos in $remotes"
	printf 'Try: cd %q && meta -r git clone remotes/acme.git\n' "$dir"
}

work() {
	if [ ! -e "$dir/$marker" ] || [ ! -d "$dir/acme/services/auth" ]; then
		echo "demo-fixture: no clone at $dir/acme; build the fixture and clone it first" >&2
		exit 1
	fi
	sed -i.bak 's/pub email: String,/pub email: Option<String>,/' "$dir/acme/services/api/src/user.rs"
	rm "$dir/acme/services/api/src/user.rs.bak"
	echo "Tokens expire after one hour." >>"$dir/acme/services/auth/README.md"
	export GIT_AUTHOR_DATE="2026-01-06T10:00:00Z" GIT_COMMITTER_DATE="2026-01-06T10:00:00Z"
	git -C "$dir/acme/services/auth" commit -q -am "docs: say when tokens expire"
	echo "Left an edit in services/api and a commit in services/auth"
}

teammate() {
	dir=$(cd "$dir" && pwd)
	remotes=$dir/remotes
	if [ ! -e "$dir/$marker" ]; then
		echo "demo-fixture: $dir is not a fixture; build it first" >&2
		exit 1
	fi
	tmp=$(mktemp -d)
	git clone -q "$remotes/services.git" "$tmp/services"
	if grep -q '^  reports:' "$tmp/services/.meta.yaml"; then
		echo "services/reports is already listed"
		return
	fi
	{
		echo "  reports:"
		echo "    repo: $(yaml_str "$remotes/services/reports.git")"
		echo "    tags: [$(tags_of services reports)]"
	} >>"$tmp/services/.meta.yaml"
	echo "/reports/" >>"$tmp/services/.gitignore"
	export GIT_AUTHOR_DATE="2026-01-06T09:00:00Z" GIT_COMMITTER_DATE="2026-01-06T09:00:00Z"
	git -C "$tmp/services" commit -q -am "chore: add the reports service"
	git -C "$tmp/services" push -q origin main
	echo "Pushed: services now lists reports"
}

tmp=
trap '[ -z "$tmp" ] || rm -rf "$tmp"' EXIT
"$mode"
