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

When a subagent stops, or a task is completed, the mod writes no board
record. It writes one small file for the stop under
`<config>/board-runs/stops/<board>/<YYYY-MM-DD>/`, where `<config>` is
`CLAUDE_CONFIG_DIR` or `~/.claude`, `<board>` is made from the board's root
folder and the suite, and the day is the stop's UTC day. The file holds
whether a subagent stopped or a task was completed, the subagent type or
teammate, when it started and finished, and its duration in seconds. Each
stop has a file of its own, named by the session and the agent or task id,
so two sessions never rewrite the same file. A stop that another hook blocks
writes nothing, because the subagent goes on. When the mod did not see the
unit start, as when it loaded after the unit started or the session was
resumed, the file has no start and no duration. A stop outside a board is
noted only in the debug log.

The first stop of a later day writes, for each earlier day of the same board
that has stops and no count yet, one `runs/run/v1` at
`<suite>/runs/<YYYYMMDD>T000000Z-daily-<mac>` with `board put --expect none`.
`<mac>` is the first 8 hex digits of the SHA-256 of the host name, so two
machines that share a board write separate runs and the host name is not
published. The run spans the day, has `scope: "full"`, `results: []`,
`by: {"program": "claude-code"}` and `written_by: "runs/daily-count"`, and
its `measures` are `subagent_stops`, `task_completions` and `duration_s`,
the sum of the known durations. A day's count therefore reaches the board
on the first stop of a later day, however much later. The run has no
`summary`, because the subagent's text or the task's subject can name a
repository that the board does not mount, and the stop files hold none of
that text either. When the put succeeds, or Board answers that the run
exists because another session wrote it first, the day folder gains a
`recorded` file. Any other refusal is logged and the day is tried again at
the next stop.

A recorded day's folder is deleted once the day is more than 14 days old,
so the stop files, about 200 bytes each, keep per-stop durations for two
weeks. A day that has not been recorded on the board is never deleted,
whatever its age. Before version 0.1.6 the mod wrote one run for each stop,
under `<suite>/runs/<started>-<id>`; those runs stay on the board.

An agent gives a pull request's reason, and each alternative it weighed,
as assignments before `gh`, which ignores them:

    BOARD_WHY='<why this change>' BOARD_ALTERNATIVE='<an alternative>' BOARD_ALTERNATIVE='<another>' gh pr create …

Before a Bash call runs, the mod reads the command as the shell would, as far
as it needs to, and finds each simple command that runs `gh pr create`,
also inside a command substitution and after words such as `if` or `env`.
Text in quotes, in a here-document or in a comment runs nothing, so
`gh pr create` there counts for nothing. The mod does not see a pull request
that a script or `bash -c` opens. A command the mod cannot read, such as one with an
unterminated quote, counts as opening no pull request, and the debug log says
so. When `BOARD_WHY` is missing, empty or only spaces, the mod denies the
call, `gh` does not run, and the agent reads the form above. It also denies a
`BOARD_WHY` or `BOARD_ALTERNATIVE` that holds `$` or a backtick outside
single quotes, because it does not expand them. It denies only in a board
that enables the plans plugin, or that mounts at `/repos/<name>` a board that
does. With no board, when that query fails or does not answer within 5
seconds, and for `--help`, `-h`, `--dry-run` and `--web`, the call runs as
before. A pull request that will close unmerged takes `BOARD_THROWAWAY=1`
before `gh` in place of a reason: the call runs, no decision is written, and
the transcript says so. Any other value counts as no marker, and a `BOARD_WHY`
whose first word is "throwaway" without the marker is denied with that advice
wherever a missing reason is denied.

After the call succeeds, the mod takes the pull request whose URL stands
alone on a line of the output, and asks `gh pr view` for its title and when
it was created. Output that names several pull requests, and a pull request
created before the call began, write nothing. It writes a `plans/decision/v1`
at `<directory>/<time>-<repo>-<number>` with one `board put --expect none`.
The directory is `decisions_template` with the repository's name in place of
`{repo}`. The decision holds the title as `decision`, the reason as `why`,
the alternatives in `alternatives`, the URL in `urls`, `review: "wanted"`
and the session id. When no reason was given, which happens only where the
mod did not deny the call, it writes a stub with an empty `why` and appends a
row the person does not see to the conversation of the agent that ran `gh`,
asking it to fill in `why` and `alternatives`. The plans plugin's lint
`plans.decisions-without-why` lists such stubs.

The decision goes only to a board that mounts the pull request's repository,
and its `refs` names that mount. A board mounts it when one of the board's
own mounts names a clone whose `origin` is that repository, in any spelling.
A pointer to a path in another board is no mount of its own, and a clone of
a fork does not stand for the original. The session's board, or the one the
`board` option names, takes the decision when it mounts the repository.
Otherwise the mod reads the boards that Board's `config.json` lists and each
board that one of these mounts, to any depth, and exactly one of them that
enables the plans plugin must mount it; a board without the plans plugin has
no type for the decision. A row to the agent then gives the commands with
`-C` and that board's root. When no such board or several mount the
repository, or a board's mounts cannot be read, the mod writes nothing and
the transcript says so without naming the repository; with no board at all
only the debug log does. When several boards mount it, or the lookup fails, a
row also tells the agent that the decision was not recorded, and gives the
`board -C <board> plans decide` command that records it, with the
repository's mount, the title and the URL left for the agent to fill in. When a board refuses the decision, it is written
nowhere else, and a row tells the agent the refusal, the record and the
`board put --expect none` command that writes it.

The agent's Bash call waits for this lookup, so each `git`, `board` and `gh`
call in it may run for 5 seconds. A call that runs out of time ends the
lookup, and the mod writes nothing, even when another board has already been
found to mount the repository. The transcript line names only the program
that did not answer.

When the output holds no such URL, the mod writes nothing and says so in the
debug log. When `gh` gives no title, it writes nothing and the transcript
says so. When `board` refuses a record, the transcript row gives its code
and message. Two refusals go only to the debug log, because they mean the
board does not take the record at all: `board::config::not_found`, when the
directory holds no board, and `board::record::unknown_type`, when the board
has no plans plugin.
