# meta

[![Build Status](https://img.shields.io/github/actions/workflow/status/gitkb/meta/ci.yml?branch=main)](https://github.com/gitkb/meta/actions)
[![Version](https://img.shields.io/github/v/release/gitkb/meta)](https://github.com/gitkb/meta/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

Meta lets you clone and run commands across several Git repositories from one
workspace. The workspace is a Git repo with a `.meta.yaml` file that lists
its child repositories.

## Quick Start

### Installation

Install [Git](https://git-scm.com/downloads) and use the installer for your OS.
The installers download the latest published binaries from GitHub Releases.

**macOS or Linux**

```bash
curl -fsSL https://raw.githubusercontent.com/gitkb/meta/main/install.sh | bash
export PATH="$HOME/.local/bin:$PATH"
```

Add the `export` line to your shell startup file to keep it for new terminals.

**Windows (PowerShell)**

```powershell
irm https://raw.githubusercontent.com/gitkb/meta/main/install.ps1 | iex
```

Accept the prompt to add the install directory to `PATH` if it appears, then
open a new PowerShell window.

For a manual install, download the archive for your OS and CPU from
[GitHub Releases](https://github.com/gitkb/meta/releases/latest). Keep the
executables together in a directory on your `PATH`. See the
[installation guide](docs/installation.md) for Homebrew and source builds.

### Verify installation

```sh
meta --version
```

You should see a version such as `meta 0.4.1`. If the command is missing or
you have the old npm version on your `PATH`, use `command -v meta` on macOS
or Linux or `Get-Command meta` in PowerShell to see which copy your shell
finds. See [installation troubleshooting](docs/faq_troubleshooting.md#installation).

### Start a workspace

Create a directory to hold your repos, or start in the directory that already
contains them. Run `git init` there if it has no Git repository of its own.

```sh
mkdir my-workspace
cd my-workspace
git init
```

Create a file named `.meta.yaml` in this directory. Replace the example URL
with a repository you can clone. The key `api` is the name of its folder.

```yaml
projects:
  api: https://github.com/your-org/api.git
```

Add `/api/` to the workspace's `.gitignore` so the parent Git repo ignores
the child checkout. Then run these commands from the workspace directory.

```sh
meta git update
meta project list
```

Meta clones the repo into `my-workspace/api/` and lists it as a project.

### Add a repository you already cloned

Suppose there is already a Git checkout at `my-workspace/web/`. From the
workspace directory, get its clone URL.

```sh
git -C web remote get-url origin
```

Add one entry under the existing `projects:` key in `.meta.yaml`. Use the
folder name and the URL that Git printed.

```yaml
projects:
  api: https://github.com/your-org/api.git
  web: https://github.com/your-org/web.git
```

Add `/web/` to the workspace's `.gitignore` and run `meta project list` again.
The existing checkout is ready to use in place. Try `meta git status` to see
the Git status of the workspace and its child repos.

To share the workspace, commit `.meta.yaml` and `.gitignore` and push the parent
repo. A teammate can clone the workspace and its children with
`meta git clone https://github.com/your-org/my-workspace.git`, using the URL
of your parent repo.

## Documentation

- [Installation guide](docs/installation.md) · Homebrew, source builds, release options
- [Configuration reference](docs/configuration.md) · Custom layouts, nested repos, tags, dependencies
- [Advanced usage](docs/advanced_usage.md) · Filters, worktree sets, scripting, plugins
- [FAQs and troubleshooting](docs/faq_troubleshooting.md)
- [Workspace demos](docs/demo/README.md)
- [How Meta works](docs/architecture_overview.md) · [Plugin development](docs/plugin_development.md) · [Loop](docs/loop.md)
- [Agent skills](docs/agent_skills.md) · [MCP server](docs/mcp_server.md)

## Roadmap

- [x] Core CLI + plugin system
- [x] Git plugin with parallel clone
- [x] YAML configuration support
- [x] Project tags and filtering
- [x] JSON output mode
- [x] Nested meta repos (`--recursive`)
- [x] MCP server for AI agents
- [x] Multi-commit support (`meta git commit --edit`)
- [x] Plugin help system
- [x] Query DSL for agents (MCP `meta_query_repos`)
- [x] Dependency tracking and impact analysis
- [x] Claude Code skills integration
- [x] Windows support (PowerShell installer)
- [ ] Dependency graph visualization (CLI)
- [ ] GUI for visual management

See [.context/VISION_PLAN.md](.context/VISION_PLAN.md) for full details.

---

## Contributing

Contributions welcome! Please see [CONTRIBUTING.md](CONTRIBUTING.md).

---

## Community & Support

- **Issues:** [GitHub Issues](https://github.com/gitkb/meta/issues)
- **Discussions:** [GitHub Discussions](https://github.com/gitkb/meta/discussions)

---

## License

MIT License. See [LICENSE](LICENSE).

---

## Project History

Meta was first created for node in 2011: github.com/mateodelnorte/meta + https://www.npmjs.com/package/meta. Rewritten in rust, first as an extreme componentization POC (https://github.com/gitkb/meta-archive, https://github.com/gitkb/meta_project_cli, https://github.com/gitkb/meta_cli, https://github.com/gitkb/meta_mcp, https://github.com/gitkb/meta_git_cli, https://github.com/gitkb/meta_git_lib, https://github.com/gitkb/meta_core, https://github.com/gitkb/meta_rust_cli, https://github.com/gitkb/meta_plugin_protocol, https://github.com/gitkb/meta_plugin_api, https://github.com/gitkb/meta-plugins) and then consolidated, moving the combined multi-crate code into the original js repo, transferred to https://github.com/gitkb/meta.
