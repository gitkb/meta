# README recording 2: a coding agent makes a cross-repo change in a worktree set.
#
# This drives a real Claude Code session, so no two takes are the same and
# `make demo` does not render it. To take it again (needs vhs, meta and a
# signed-in claude on PATH):
#
#   vhs docs/demo/agent.tape     # writes /tmp/acme-agent-raw.mp4
#
# then cut the waiting out of the raw take and convert it to
# docs/assets/demo-agent.gif (docs/demo/README.md has the commands and the
# cuts of the take in the repo). Look at every frame before committing a take:
# the agent chooses its own commands, and one of them may print your username.
#
# The session runs on the fictional workspace scripts/demo-fixture.sh builds in
# /tmp/acme. Its AGENTS.md asks for changes to be made in a meta worktree set;
# the prompt below never mentions meta or worktrees.

Output "/tmp/acme-agent-raw.mp4"

Require meta
Require git

Set Shell bash
Set FontSize 14
Set Width 1000
Set Height 920
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 35ms
Set Framerate 12
Set WaitTimeout 90s

# Build and clone the workspace. `claude` below is Claude Code with only this
# workspace's settings: none of the recording user's hooks, plugins or MCP
# servers, and permission prompts answered by auto mode. CLAUDE_BIN names
# another claude binary to run.
Hide
Type `F=$PWD/scripts/demo-fixture.sh && "$F" /tmp/acme >/dev/null && cd /tmp/acme && meta -r git clone remotes/acme.git >/dev/null 2>&1 && cd acme && clear` Enter
Wait
Type `claude() { command "${CLAUDE_BIN:-claude}" --setting-sources project --strict-mcp-config --permission-mode auto "$@"; }; clear` Enter
Sleep 1s
Show

Type "meta init skills --local" Enter
Wait
Sleep 3s
Type "claude" Enter
Sleep 3s
# Not recorded: the first run in a new folder asks whether to trust it (the
# default is "No"), and a start-up notice may show the account's usage
Hide
Sleep 4s
Down
Sleep 500ms
Enter
Sleep 25s
Show
Sleep 1s
Type "Rename the User field user_name to display_name everywhere it is used. Tell me your plan and ask before you start."
Sleep 1s
Enter
Sleep 5s
Wait+Screen@240s /done \d+:\d+/
Sleep 6s
Type "Yes"
Sleep 1s
Enter
Sleep 50s
Type "/exit"
Sleep 1s
Enter
Sleep 3s
Type "meta git worktree list" Enter
Sleep 5s
