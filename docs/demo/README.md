# Meta workspace demos

<p align="center">
  <img src="../assets/demo-workspace.gif" width="820" alt="meta clones a 43-repo workspace with one command, lists its nested repo graph, runs git status across the repos a tag selects, clones a repo a teammate added, and starts a branch in every Rust service">
</p>

One command clones a 43-repo workspace. Meta then runs Git across it.

A coding agent renames a field used in four repos in a worktree set containing those repos. See [how the session was recorded](#the-agent-recording) and how to install the [agent skills](../agent_skills.md).

<p align="center">
  <img src="../assets/demo-agent.gif" width="820" alt="A Claude Code session in a 43-repo meta workspace: asked to rename a field used in four repos, the agent loads the meta-worktree skill, plans a worktree set of just those four repos, asks, and on Yes creates the set with meta git worktree create, makes and commits the change there, and leaves the primary checkout on main">
</p>

Both recordings run on the fictional `acme` workspace that
[`scripts/demo-fixture.sh`](../../scripts/demo-fixture.sh) builds in `/tmp/acme`:
44 local bare git repos, nothing fetched or published.

| Recording | Source | How it is made |
|-----------|--------|----------------|
| `docs/assets/demo-workspace.gif` | `workspace.tape` | `make demo` (needs [vhs](https://github.com/charmbracelet/vhs) and `meta` on PATH); the same every run |
| `docs/assets/demo-agent.gif` | `agent.tape` | a take of a real Claude Code session, then cut by hand (below) |

## Try the demo workspace

Run these commands from a checkout of this repository.

```sh
scripts/demo-fixture.sh
cd /tmp/acme
meta -r git clone remotes/acme.git
cd acme
meta -r project list
```

## The agent recording

`agent.tape` starts Claude Code in the workspace and sends it two messages:

1. `Rename the User field user_name to display_name everywhere it is used. Tell me your plan and ask before you start.`
2. `Yes`

Neither mentions meta or worktrees. The agent has `meta init skills --local`
(shown at the start of the recording) and the workspace's `AGENTS.md`, which
says to make every change in a meta worktree set. Without that `AGENTS.md` the
one take tried made the edits in the primary checkout, on `main`.

Claude Code runs with `--setting-sources project --strict-mcp-config
--permission-mode auto`, so only the workspace's own settings apply. Two things
are left out of the recording by `Hide`: the trust prompt of a first run in a
new folder, and start-up notices about the account.

To take it again:

```bash
vhs docs/demo/agent.tape        # writes /tmp/acme-agent-raw.mp4, about 2 minutes
```

Then find where the agent waits (each take differs), cut those spans, and
convert. The take in the repo (2026-12-07, Claude Code 2.1.337) was cut with:

```bash
ffmpeg -i /tmp/acme-agent-raw.mp4 -filter_complex "
[0:v]trim=0:13.5,setpts=PTS-STARTPTS[a];
[0:v]trim=13.5:27.5,setpts=(PTS-STARTPTS)/2.5[b];
[0:v]trim=42.75:52,setpts=PTS-STARTPTS[c];
[0:v]trim=52:72,setpts=(PTS-STARTPTS)/1.5[d];
[0:v]trim=72:77,setpts=PTS-STARTPTS[e];
[0:v]trim=98.5:109,setpts=PTS-STARTPTS[f];
[a][b][c][d][e][f]concat=n=6:v=1,fps=8,split[x][y];
[x]palettegen=max_colors=32[p];[y][p]paletteuse=dither=none" docs/assets/demo-agent.gif
```

That is: the start to the prompt as recorded; the agent's first searches at
2.5x; 15 seconds of thinking cut; the plan and the "Yes" as recorded; the work
at 1.5x; 21 seconds of an idle screen cut; `/exit` and `meta git worktree list`
as recorded. Nothing on screen is edited.

Before committing a take, look at every frame. The agent chooses its own
commands, and one may print something of yours (an `ls -la` prints your
username; Claude Code may show a usage notice).
