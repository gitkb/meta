# README recording 1: clone a large repo graph and work on it as one.
# Render with `make demo` (needs vhs and meta on PATH). Runs on the fictional
# workspace scripts/demo-fixture.sh builds in /tmp/acme.

Output docs/assets/demo-workspace.gif

Require meta
Require git

Set Shell bash
Set FontSize 14
Set Width 1000
Set Height 920
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 35ms
Set Framerate 24
Set WaitTimeout 90s

Hide
Type `F=$PWD/scripts/demo-fixture.sh && "$F" /tmp/acme >/dev/null && cd /tmp/acme && clear` Enter
Wait
Show

Type "# One command clones a workspace: 43 repos, nested three levels deep" Enter
Sleep 600ms
Type "meta -r git clone remotes/acme.git && cd acme" Enter
Wait
Sleep 2.5s

Hide
Type "clear" Enter
Sleep 1s
Show
Type "meta -r project list" Enter
Wait
Sleep 3s

Hide
Type `"$F" work /tmp/acme >/dev/null; clear` Enter
Sleep 6s
Show
Type "# Any git command, across the repos a tag selects" Enter
Sleep 600ms
Type "meta -r --tag rust git status -sb" Enter
Wait
Sleep 4s

Hide
Type `"$F" teammate /tmp/acme >/dev/null; clear` Enter
Sleep 6s
Show
Type "# A teammate added a service: pull, then clone what is new" Enter
Sleep 600ms
Type "meta git pull --ff-only" Enter
Wait
Sleep 2s
Type "meta -r git update" Enter
Wait
Sleep 3s

Hide
Type "clear" Enter
Sleep 1s
Show
Type "# Start a branch in every Rust service" Enter
Sleep 600ms

Type "meta -r --tag rust git checkout -b feature-x" Enter
Wait
Sleep 4s
