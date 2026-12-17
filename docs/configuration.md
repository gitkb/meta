# Configuration

Meta projects are configured by one YAML file at the top of the workspace: `.meta.yaml`. It is the only name meta looks for, in the current directory and then each one above it; `--config <FILE>` looks for another name the same way.

## Simple Format

Map project names to repository URLs:

```yaml
projects:
  api-service: git@github.com:org/api-service.git
  web-app: git@github.com:org/web-app.git
  shared-utils: git@github.com:org/shared-utils.git
```

## Extended Format

Add tags, custom paths, and dependency tracking:

```yaml
projects:
  api-service:
    repo: git@github.com:org/api-service.git
    tags: [backend, rust]

  web-app:
    repo: git@github.com:org/web-app.git
    path: apps/web
    tags: [frontend, typescript]

  shared-utils:
    repo: git@github.com:org/shared-utils.git
    tags: [shared]
```

**Extended format fields:**

| Field | Required | Description |
|-------|----------|-------------|
| `repo` | No | Git repository URL (without one the project is local-only: `meta git update` doesn't clone it) |
| `path` | No | Custom clone path (defaults to project name) |
| `branch` | No | The branch the project starts from: `meta git clone` and `meta git update` clone it on this branch (`git clone --branch`), and `meta git worktree create` starts a set's new branch from `origin/<branch>`. Without it, the remote's default branch. Nothing moves a repo that is already cloned to it: no pull, no checkout. `meta --json project list` gives it as `branch` (absent for the remote's default) |
| `tags` | No | Array of tags for filtering |
| `meta` | No | Set `true` if this project contains a nested `.meta.yaml` |
| `provides` | No | Array of capabilities this project provides |
| `depends_on` | No | Array of project names or provided capabilities this depends on |

A token in a `repo` URL (`https://user:token@host/org/repo.git`) works, and meta's own messages show it as `***`, but it is stored in plain text in `.meta.yaml` and in the clone's `.git/config`; prefer a git credential helper, such as `gh auth setup-git`.

**Rules for names and values.** meta checks every entry when it reads the config and stops with an error that names the file and the project:

- `path` (the name when it is omitted) is where the project lives, anywhere on disk: relative to the config's directory (`../shared-lib` is fine), absolute, or through a symlink that leads elsewhere. It may not be the config's directory itself or one around it, lead into `.git`, or lie under `.worktrees` or a `worktrees_dir` inside the workspace. In a relative path `\` reads as `/`, and `./`, `//` and a trailing `/` are dropped. In a worktree set, a project outside the workspace sits at its name.
- A project name is usually one word; a nested alias such as `vendor/lib` is fine. It must be a plain relative path in normal form.
- Names use only ASCII letters, digits, space and `._-+@`, so one config names the same projects on every platform (no Unicode that macOS or Windows would treat as another name, no `C:`, `<>:"|?*` or short names like `PROGRA~1`). They have no trailing dot or space, are not Windows device names (`CON`, `NUL`, `COM1`, ...) or `.git`, and do not start with `.worktrees` or lie under the configured `worktrees_dir`.
- No two projects share a path, and no project's path lies inside another's. Paths are compared after following existing symlinks, and without regard to case (some filesystems ignore it). Project names may not be equal or nested either, also without regard to case. A repo inside another repo goes in a nested meta config (`meta: true`).
- No name, path, repo, tag, `provides` or `depends_on` value is empty or contains a control character (such as an escape or a newline), a bidirectional-text control, or an invisible format character (such as a zero-width space).
- `repo` does not start with `-`.
- Tags contain no whitespace and no `,`.
- `worktrees_dir`, if set, may be anywhere (relative, `..`, absolute, or `.worktrees` a symlink to another disk), but not the config's directory itself, not inside a project and not in `.git`. `META_WORKTREES` overrides it.
- A key meta doesn't know at the top level, under `defaults` or under `worktree` is an error, so a misspelling isn't ignored. Project entries may carry keys of their own for other tools.
- A `branch` that isn't a name `git check-ref-format --branch` takes (a list, `..`, spaces, `@{-1}`, a leading `-`, ...) doesn't stop meta reading the config: `meta project list` warns about it (`--json`: that project's row has it as `branch_problem`; the listing is still complete, so it is no Envelope warning), and only the commands that would use it refuse that project: cloning it (`meta git clone`, `meta git update`) and starting a worktree set's branch for it.
- `worktree.hooks` names only `post-create`, `post-destroy` and `post-prune`, and each value is a command string (`false` or `123` is refused, not run).

The same rules apply to every meta config that a recursive command reads, including one inside a cloned project: a refused nested config stops the command rather than silently leaving out that part of the tree.

YAML anchors and merge keys (`<<: *defaults`) work as YAML defines them.

**A project is acted on only if its folder is its own repository.** `meta exec` and the per-repo `meta git` commands run in each selected project that is a git repository of its own, and name the others. `meta exec` then exits 1: `web: not cloned (run 'meta git update')`, or `r1: not a git repository (folder exists, no .git)`. The per-repo `meta git` commands (`meta git pull`, `meta git status`, …) name a project that isn't cloned yet as a warning ("web is not cloned; `meta git update` clones it"), which fails the command only with `--strict`, and exit 1 for a folder that is not a repository. git started for a project never looks above the project's folder, so it can't reach the workspace repository around it: meta sets `GIT_CEILING_DIRECTORIES` (added to any you set) for every command it runs in a project, the root included. `meta git update` clones a missing project, or into an empty folder, and names a folder that holds something else. `meta project check` names every project that is missing, not a repository, or cloned from another remote, and exits 1. Under `--json` each problem is a row whose `data` is `{"name", "path", "state", "reason", "repo"?, "actual"?}`, `state` being `missing`, `not_a_repo` or `wrong_remote` (`actual`: the checkout's origin, `null` without one).

You can mix simple and extended formats in the same file.

## Environment Variables

| Variable | Effect |
|----------|--------|
| `META_DATA_DIR` | meta's own folder, `~/.meta` by default: installed plugins, the registry config |
| `META_WORKTREES` | Where worktree sets go, instead of `worktrees_dir` or `.worktrees` |
| `META_PROJECT_INVENTORY` | Set to `1` for [linked Git membership](#linked-git-membership) in a full JSON project listing |
| `META_PLATFORM` | The platform `meta plugin install` downloads for (`linux-x64`, `darwin-arm64`, ...) |
| `RUST_LOG` | Debug logging on stderr: `RUST_LOG=debug meta git status` |
| `GIT_EDITOR`, `VISUAL`, `EDITOR` | The editor `meta git commit --edit` opens (the one git would, `core.editor` included) |
| `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE` | Colour off, off (`0`), or on even into a pipe (`1`); see [Advanced Usage](advanced_usage.md#colour) |
| `VERSION`, `INSTALL_DIR`, `META_DOWNLOAD_URL` | For the install scripts: the release (default `latest`), the target folder (`~/.local/bin`; `%USERPROFILE%\.meta\bin` on Windows), a mirror of `https://github.com/gitkb/meta/releases` |

## Linked Git membership

To read a linked set and its primary project declarations in one command, run
this in the set without a depth limit, field filter or custom config.

```sh
META_PROJECT_INVENTORY=1 meta -A --json project list
```

This opt-in listing skips the Git queries for the root remote in both
canonical and linked workspaces. Read the ordinary listing without the
environment variable if you need the root’s `data.repo`. Declared project
remotes still come from the manifests.

The first result retains its usual `data.worktree` context. Its additional
`data.inventory` object has `version` 1. An `observed` status includes
`canonical_root`, the primary workspace's project paths in `projects`
(starting with `.`), and a `set` containing `name`, `root` and `repos`.
Each realized checkout has an `alias` and `path`. The scan uses the same
Git link validation and traversal budget as strict metadata-only listing.
It omits branch, dirty state, set records and source repository paths.
The enclosing project list still describes the manifests visible in the set.

Check both the outer result and the inventory status. If discovery fails
or a different provider owns the set, the inventory has status `unavailable`
and no members. An absent inventory gives no coverage guarantee. It is
omitted outside a set, without opt-in, or on versions without this extension.
The scan reads live files and does not lock the workspace across reads.

## Nested Meta Repos

Meta repos can contain other meta repos, enabling hierarchical organization of large codebases:

```yaml
projects:
  infrastructure:
    repo: git@github.com:org/infrastructure.git
    meta: true  # This directory has its own .meta.yaml

  apps:
    repo: git@github.com:org/apps.git
    meta: true
```

When `meta: true` is set, a command can reach into the nested meta repo too. How far a command reaches is meta's choice, before the command, at three levels:

| Typed | Reaches |
|-------|---------|
| `meta git status` | the repos of the nearest `.meta.yaml` at or above the current folder |
| `meta -r git status` (`--recursive`) | those, and the meta repos nested under that same `.meta.yaml`, all the way down (`--depth N`: N levels down from there) |
| `meta -A git status` (`--all`) | the whole workspace, from its outermost `.meta.yaml`, wherever you are |

At the workspace root, `-r` and `-A` reach the same repos; from a nested meta repo, `-r` stays below it and `-A` reaches the whole workspace. With `-r` or `-A`, `--include`, `--exclude`, `--tag` and the output name repos by their path from the workspace root (`platform/api`), and a value that names a repo outside where `-r` starts is an error whose tip gives the line with `-A`. Inside a worktree set, the set is the scope: `-r` and `-A` add nothing to it.

```bash
# Clone everything, including nested meta repos
meta -r git clone https://github.com/org/top-level.git

# Bring what's cloned up to date, then clone what's missing, nested meta repos included
meta -r git pull --ff-only
meta -r git update
```

What `-r` and `-A` do, by command (`-r` from the nearest `.meta.yaml` down, `-A` from the workspace root):

| Command | With `meta -r` or `meta -A` |
|---------|----------------|
| loop commands (`meta -r git status`, `meta -A exec -- …`) and `project` | the projects of nested meta repos too (`--depth N` limits how deep) |
| `git update` | clone (and with `--prune` or `--prune-only`, prune) in nested meta repos too (`--depth N` before the command: how many levels) |
| `git clone` | clone the nested meta repos too; the new workspace is its own root, so `-r` and `-A` are the same (`git clone --depth N` after the command is git's history depth) |
| `git worktree create` | find `--repo` across the nested meta repos, and resolve dependencies there (`--every-repo`: every repo reached) |
| `context` | rows for the projects of nested meta repos |
| `git worktree list`, `status` | refused: they always show nested repos; the scan that fails on folders it can't read is `meta --strict git worktree list` |
| any command inside a worktree set | nothing: the set is the scope, its nested members included |

Keeping the clones to what the `.meta.yaml` files list:

| Command | What it does |
|---------|--------------|
| `meta git update` | Clone the projects the `.meta.yaml` files on disk list that aren't cloned; change no repo that is, and pull nothing |
| `meta git update --prune` | The same, then remove the repos no `.meta.yaml` lists that hold nothing unpushed; keep and name the others |
| `meta git update --prune-only` | Only remove them; clone nothing (not with `--prune`) |

It takes meta's `-r` for nested meta repos and `--dry-run`, before the command (`meta -r --dry-run git update --prune`). It reads the `.meta.yaml` files as they are on disk and pulls nothing, the workspace repo included: `meta git pull --ff-only` brings the cloned repos up to date, and a `.meta.yaml` it brings is read by the next `update`. Without `--prune` or `--prune-only`, `update` names each repo in a meta repo's folder that no `.meta.yaml` lists, with what deleting it would lose. It takes meta's `--include`, `--exclude` and `--tag` (the projects cloned, the meta repos searched for leftovers) and `--json` (one row per repo, its `project` the repo's path from the workspace root and its `data` `{"action", "reason"?}`, `action` being `cloned`, `removed`, `kept` or `failed`; a removed repo's `reason` names the ignored files deleted with it). `--prune` and `--prune-only` remove a repo only when git shows nothing in it that isn't on a remote when checked: no uncommitted or untracked files, stashes, commits that no branch or tag of a remote has, tags that no remote has under the same name, other refs (notes, `refs/wip/…`, always kept, as remotes are asked only for branches and tags), linked worktrees or repos inside it (bare ones too). It asks each configured remote which branches and tags it has, fetching nothing, since tracking refs can be stale (a remote that is the repo itself, or one stored in a repo being removed, vouches for nothing, and one on this machine by URL, such as `localhost` or a loopback address, can't be asked); it keeps the repo when one can't be asked, and keeps one whose remote has commits it lacks until you `git fetch` in it and prune again. A known limit: a remote that reaches this repository through a host name or service meta can't recognise as this machine vouches for it. Without `--prune`, what `update` names is told from the tracking refs, as of the last fetch. Files git ignores (`.env`, `target/`) are deleted with it and named first, as `git worktree remove` deletes them; commits only a reflog holds are not kept.

To remove a repo from a workspace, delete its entry from `.meta.yaml`, then run `meta git update --prune` (preview it with `meta --dry-run git update --prune`). The repo's folder goes only when it holds nothing a remote doesn't have; otherwise meta keeps it and says what it holds, so push or delete that first. Don't `rm -rf` the folder.

```bash
# List entire tree
meta -r project list
```

## Dependency Tracking

For impact analysis and build ordering:

```yaml
projects:
  shared-utils:
    repo: git@github.com:org/shared-utils.git
    provides: [utils-api]

  auth-service:
    repo: git@github.com:org/auth-service.git
    depends_on: [shared-utils]

  api-service:
    repo: git@github.com:org/api-service.git
    depends_on: [auth-service, utils-api]
```

This enables impact analysis ("what breaks if I change shared-utils?"), topological build ordering, and transitive dependency resolution.
