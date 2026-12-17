# Claude Code mods

This file holds detail for docs/plugins.md. It says what a plugin's Claude
Code mod is and what `board-runs` writes.

A plugin may ship a mod in `plugins/<name>/claude-code/`. A mod is a Claude
Code plugin of function hooks, and ships no skill:
`.claude-plugin/plugin.json`, `hooks/hooks.json` naming one TypeScript
module, and the module itself. It
runs inside a Claude Code session and writes records only through the `board`
command, as an agent would. Board itself never runs a mod, and a mod has no
process of its own. Mods share data only through Board records.

The artifacts mod, `board-artifacts`, records each artifact a session
publishes or reads; [claude-code/artifacts.md](claude-code/artifacts.md)
says what it writes.
A change to a mod raises the `version` in its `plugin.json`, because
`claude plugin update` installs only a new version; the `mods` workflow fails a
pull request that changes a mod without raising it.
The plans mod draws a row of badges above the prompt;
[claude-code/band.md](claude-code/band.md) says what each shows.

Claude Code loads a mod with `claude --plugin-dir plugins/<name>/claude-code`,
or from the folders `CLAUDE_CODE_PLUGIN_DIRS` names. `claude plugin validate`
checks it and `claude plugin test` runs its `tests/*.test.ts`, which stand in
for `board` and `gh`. The `mods` workflow runs each mod's tests and
validates the marketplace below.
A plugin's release archive leaves out its mod.

The repository is also a Claude Code marketplace named `board`, listed in
`.claude-plugin/marketplace.json`. To install a mod, add the marketplace once
with `claude plugin marketplace add crumbkit/board`, then run
`claude plugin install <name>@board`, where `<name>` is the mod's name in its
`plugin.json`, such as `board-runs` or `board-artifacts`. The `mods` workflow
fails when a mod has no entry in the marketplace.

## board-handoff

[claude-code/handoff.md](claude-code/handoff.md) says how `board-handoff` makes
sessions hand off near a limit.

## written_by

A record a hook writes without an agent carries `written_by`, the plugin and
hook that wrote it, such as `runs/subagent-stop`. It keeps the difference
between what an agent wrote and what was recorded for it. `runs/run/v1`,
`evals/eval/v1`, `plans/decision/v1` and `plans/answer/v1` take the field, and
a board takes it once `board plugin enable` has installed the plugin's schemas
again. A board whose schema lacks the field refuses the record with
`board::record::invalid`.

## board-runs

The runs plugin's mod, `plugins/runs/claude-code/`, records what a session
delegates and the pull requests it opens. It opens no dialog. Each run and
decision stub it writes adds a dim row to the transcript and counts on the status line, such as
`board: 2 records this session`.

Three options, set in the `/config` menu or in settings under
`pluginConfigs`, say where it writes:

- `board`: the board's directory. When empty, `board` runs in the session's
  working directory and finds the board there. A decision stub may go to
  another board, as described below.
- `suite`: the suite of the runs, `/suites/claude-code` by default. The mod
  writes a `runs/suite/v1` record there when none exists.
- `decisions_template`: the directory of the decision stubs, where `{repo}`
  stands for the name of the pull request's repository, lowercased.
  `/projects/{repo}/decisions` by default.

When a subagent stops, or a task is completed, the mod writes a
`runs/run/v1` at `<suite>/runs/<started>-<id>`, where `<id>` is the agent or
task id. Its `by` is `{"program": "claude-code"}` with the subagent type or
teammate as `agent`, and the session's `local_` id in the desktop app.
`measures.duration_s` is the seconds since it started. The run has no
`summary`, because the subagent's text or the task's subject can name a
repository that the board does not mount. A stop that another hook blocks
writes nothing, because the subagent goes on. When the mod did not see the
unit start, as when it loaded after the unit started or the session was
resumed, the run has no duration.

After a Bash call that runs `gh pr create` succeeds, the mod asks
`gh pr view` about the pull request whose URL stands alone on a line of the
output. It writes a `plans/decision/v1` stub at
`<directory>/<time>-<repo>-<number>`. The directory is `decisions_template`
with the repository's name in place of `{repo}`. The stub holds the title as
`decision`, the URL in `urls`, `review: "wanted"`, the session id, and an
empty `why`. It then appends a row the person does not see to the
conversation of the agent that ran `gh`, asking it to fill in `why` and
`alternatives`. The row gives the `board -C <board>` commands that read and
write the stub.

The stub goes only to a board that mounts the pull request's repository: one
of the board's own mounts names a clone whose `origin` is that repository, in
any spelling. The session's board, or the one the `board` option names, takes
it when it mounts the repository. Otherwise the mod reads the boards that
Board's `config.json` lists and each board that one of these mounts, and
exactly one of them must mount it. A board inside another board takes the
stubs of its own mounts. A clone of a fork does not stand for the original.
When no board or several mount the repository, or a board's mounts cannot be
read, the mod writes nothing and the transcript says so.

The agent's Bash call waits for this lookup, so each `git`, `board` and `gh`
call in it may run for 5 seconds. A call that runs out of time ends the
lookup, and the mod writes nothing, even when another board has already been
found to mount the repository. The transcript line names only the program
that did not answer.

Text in quotes, comments and heredocs is no command, so a command that only
mentions `gh pr create` writes nothing. Nor does a call whose output names
several pull requests, or one opened before the call began. The mod does not
see a pull request that a script or `bash -c` opens.

When the output holds no such URL, the debug log says so. When `gh` gives no
title, the mod writes nothing and the transcript says so. When `board`
refuses a record, the transcript row gives its code and message. Two refusals
go only to the debug log, because they mean the board does not take the
record at all: `board::config::not_found`, when the directory holds no board,
and `board::record::unknown_type`, when the board has no plans plugin. A
pull request opened where the mod finds no board also shows only there.
