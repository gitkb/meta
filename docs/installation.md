# Installation

## Install a release binary

These commands install the latest published release. Build from GitHub main
if you need changes made since that release.

**macOS/Linux**

```bash
curl -fsSL https://raw.githubusercontent.com/gitkb/meta/main/install.sh | bash
```

**Windows (PowerShell)**

```powershell
irm https://raw.githubusercontent.com/gitkb/meta/main/install.ps1 | iex
```

**Homebrew (macOS/Linux)**

```bash
brew install gitkb/tap/meta-cli
```

The scripts download the release archive for your platform and verify it
against its published `.sha256` before installing the programs.
`install.sh` needs `curl`, `tar` and `sha256sum` or `shasum`.

Set `VERSION`, `INSTALL_DIR` and `META_DOWNLOAD_URL` in the installer's
environment. See [Environment Variables](configuration.md#environment-variables).

```bash
curl -fsSL https://raw.githubusercontent.com/gitkb/meta/main/install.sh | VERSION=v0.4.1 bash
```

```powershell
$env:VERSION = "v0.4.1"
irm https://raw.githubusercontent.com/gitkb/meta/main/install.ps1 | iex
```

The checksum comes from the same place as the archive, so it catches a
corrupted or truncated download, not a compromised source: use a mirror you
trust, over https.

Copies the install scripts put in `~/.local/bin` or `%USERPROFILE%\.meta\bin`
(their defaults) shadow or are shadowed by a build from main, depending on
`PATH`: remove them once you build from main, or put `~/.cargo/bin` first in
`PATH`.

## Download a release manually

Pick the archive for your operating system and architecture from
[GitHub Releases](https://github.com/gitkb/meta/releases/latest). Extract the
archive and put its executables together in a directory on your `PATH`.
Check that the CLI is available with `meta --version`.

## Build from GitHub main

Install [rustup](https://rustup.rs), Git, Python 3, Make, and a C toolchain before building.

```bash
git clone https://github.com/gitkb/meta && make -C meta install
```

This builds meta from the main branch with the committed `Cargo.lock` and
installs `meta` and every other program its crates declare (their
`[[bin]]` targets: `python3 scripts/programs.py bins` lists them) into
`~/.cargo/bin`, replacing any copies already there (and deleting the
`meta-git` and `meta-cargo` an older `make install-all` put in
`~/.meta/plugins`, which meta would otherwise run first), with your default
stable toolchain. `meta --version` names the commit it was built from
(as in `<version> (git 1c96c7e 2026-11-03)`), and `meta --version --json`
prints it as `{"version", "source", "commit", "branch", "dirty", "built"}`,
each git field `null` in a build from outside a git checkout, and `dirty`
true only for changes to files git tracks. On macOS, use Xcode Command Line
Tools for the C toolchain. On Linux, use `build-essential` or your distro's
equivalent. On Windows, run the command in Git Bash with Visual Studio Build
Tools or in WSL with your Linux distro's toolchain.

To update, run from the same folder: `git -C meta pull && make -C meta install`.

A checkout from before the crates moved into this repo, with `meta_cli/` and
the rest as separate clones, must run the snippet in
[#135](https://github.com/gitkb/meta/pull/135) first: a plain pull writes over
those clones.
`agent` and `meta-plugins` in `.meta.yaml` are not needed for the build;
`meta git` commands report them as missing until you clone them too.
