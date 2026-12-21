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
decision it writes adds a dim row to the transcript and counts on the status line, such as
`board: 2 records this session`.

Three options, set in the `/config` menu or in settings under
`pluginConfigs`, say where it writes:

- `board`: the board's directory. When empty, `board` runs in the session's
  working directory and finds the board there.
- `suite`: the suite of the runs, `/suites/claude-code` by default. The mod
  writes a `runs/suite/v1` record there when none exists.
- `decisions_template`: the directory of the decision stubs, where `{repo}`
  stands for the name of the pull request's repository, lowercased.
  `/projects/{repo}/decisions` by default.

When a subagent stops, or a task is completed, the mod writes a
`runs/run/v1` at `<suite>/runs/<started>-<id>`, where `<id>` is the agent or
task id. Its `by` is `{"program": "claude-code"}` with the subagent type or
teammate as `agent`, and the session's `local_` id in the desktop app.
`measures.duration_s` is the seconds since it started, and `summary` the subagent's last line of text or
the task's subject. A stop that another hook blocks writes nothing, because
the subagent goes on. When the mod did not see the unit start, as when it
loaded after the unit started or the session was resumed, the run has no
duration.

An agent gives a pull request's reason, and each alternative it weighed,
as assignments before `gh`, which ignores them:

    BOARD_WHY='<why this change>' BOARD_ALTERNATIVE='<an alternative>' BOARD_ALTERNATIVE='<another>' gh pr create …

Before a Bash call runs, the mod reads the command as the shell would, as far
as it needs to, and finds each simple command that runs `gh pr create`. Text
in quotes, in a here-document or in a comment runs nothing, so `gh pr create`
there counts for nothing. A command the mod cannot read, such as one with an
unterminated quote, counts as opening no pull request, and the debug log says
so. When `BOARD_WHY` is missing, empty or only spaces, the mod denies the
call, `gh` does not run, and the agent reads the form above. It also denies a
`BOARD_WHY` or `BOARD_ALTERNATIVE` that holds `$` or a backtick outside
single quotes, because it does not expand them. It denies only in a board
that enables the plans plugin, or that mounts at `/repos/<name>` a board that
does. With no board, when that query fails, and for `--help`, `-h` and
`--dry-run`, the call runs as before.

After the call succeeds, the mod reads the last pull request URL in its
output and asks `gh pr view` for the title. It writes a `plans/decision/v1`
at `<directory>/<time>-<repo>-<number>` with one `board put --expect none`.
The directory is `decisions_template` with the repository's name in place of
`{repo}`. The decision holds the title as `decision`, the reason as `why`,
the alternatives in `alternatives`, the URL in `urls`, `review: "wanted"`
and the session id. When no reason was given, which happens only where the
mod did not deny the call, it writes a stub with an empty `why` and appends a
row the person does not see to the conversation of the agent that ran `gh`,
asking it to fill in `why` and `alternatives`. The plans plugin's lint
`plans.decisions-without-why` lists such stubs.

The stub goes to the board that mounts the repository, and its `refs` names
that mount. The mod lists the repository mounts under `/repos` of its board,
and under `/repos` of each board mounted there, and compares the owner and
name in each clone's `origin` with the pull request's. Its own board comes
first, then the first other board by path that enables the plans plugin; the
debug log names the others.
A row to the agent then gives the commands with `-C` and that board's root.
When no mount matches, the decision goes to the mod's own board with no
`refs`. When a board refuses the decision, it is written nowhere else, and a
row tells the agent the refusal, the record and the `board put --expect none`
command that writes it.

When the output holds no URL, as for `gh pr create --help`, the mod writes
nothing and says so in the debug log. When `gh` gives no title, it writes
nothing and logs why. When `board` refuses a record, the transcript row gives its code
and message. Two refusals go only to the debug log, because they mean the
board does not take the record at all: `board::config::not_found`, when the
directory holds no board, and `board::record::unknown_type`, when the board
has no plans plugin.
