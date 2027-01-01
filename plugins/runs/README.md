# runs

A plugin built into Board for recording what test suites, benchmarks and evals gave each
time they ran. A suite says what gets run. Each run of it is a separate
record holding curated results. Raw output, such as `junit.xml`, stays outside
the board.

## The suite record

A suite is a file `/suites/<name>.json`, and its name is `<name>`. Its runs
sit in `/suites/<name>/runs/`.

```json
{
  "$type": "runs/suite/v1",
  "kind": "benchmark",
  "subjects": ["crumbkit/board"],
  "method": "Time each operation over a 10,000-file board; take the median of 20 runs.",
  "command": "cargo xtask bench",
  "cases": [{"id": "get"}, {"id": "put"}],
  "measures": [{"name": "median_ms", "unit": "ms"}]
}
```

- `method` is required.
- `subjects`, when present, name what is tested, without versions, each as
  an `owner/name` repository or a board path, the `Subject` shape. A suite
  that tests no named subject leaves it out.
- `cases` lists the cases inline: each has an `id`, which a run's results name,
  and optional `input` and `expected`. `cases_file` references a file that
  lists them instead. A suite whose cases are found when it runs, such as a
  test suite, has neither. The schema refuses both.
- `measures` declares what a run records: a `name`, a `unit` and optionally a
  `description`.
- `kind` says what the suite is: `compliance`, `benchmark`, `eval` or
  `test`. A suite that tests nothing, such as one that only collects runs,
  leaves it out.
- `runner` says how a program runs the suite: `command` runs `command` in
  the checkout, and `apply-standard` audits the checkout with the
  apply-standard skill against `standard`, a board path to the standard
  file, such as `/repos/board/STANDARDS.md`. The schema requires `command`
  with `runner` `command` and `standard` with `runner` `apply-standard`.
  `check` reports a `standard` that reaches nothing as
  `board::ref::dangling`. A suite without `runner` is run by hand, and a
  program never reads `method` to decide how to run it.

## The run record

A run is a file `/suites/<name>/runs/<id>.json`. The id is a sortable UTC
timestamp and a short random suffix, such as `20261018T101500Z-a3f9`. The
schema declares that folder, so `board put --new --var suite=<name> < run.json`
names a new run there.

```json
{
  "$type": "runs/run/v1",
  "suite": "/suites/board-tests",
  "by": {"program": "claude-code", "session": "local_0b5c1e2a-3f4d-4e6a-9b7c-1d2e3f4a5b6c"},
  "started": "2026-10-18T10:15:00Z",
  "finished": "2026-10-18T10:16:12Z",
  "scope": "full",
  "dirty": false,
  "versions": {"board": "38a3b7e"},
  "host": {"os": "macos", "arch": "aarch64", "logical_cpus": 12},
  "measures": {"tests": 412, "failures": 1, "errors": 0, "skipped": 2},
  "results": [
    {"case": "sync::pushes_after_replay", "outcome": "fail", "note": "push refused: the remote moved during the test"}
  ]
}
```

- `suite`, `started`, `scope` and `results` are required.
- `by` is the `Actor` who ran it: `{session, program, person, agent}`, each part
  optional and at least one present.
  `suite` must reach a `runs/suite/v1` record, or `check` reports
  `board::ref::dangling` or `board::ref::wrong_type`.
- `started` and `finished` carry a time zone.
- `scope` is `full` when every case ran and `targeted` when some did. A
  scope this Board does not know is counted in `not_counted`.
  `dirty` says whether the tree under test had uncommitted changes. A run
  that leaves it out is never counted as clean.
- `versions` maps what was used, such as a commit, a model or a library, to
  its version. `host` names the machine, with all three fields.
- `measures` holds the run's own measures, such as the counts above.
- `results` lists only the cases worth keeping: each case that did not pass
  (`fail`, `error` or `skipped`), with a `note` saying why, and each case that
  measured something, such as a benchmark's operation. The schema refuses a
  case that did not pass without a note, and a result with neither an
  `outcome` nor `measures`. A passing case without measures is left out,
  except that an eval's run may list every case.
- A result's `trial` numbers repeated trials of one case, from 1, and its
  `evidence` references raw files kept in the board, such as an eval's logs.
- A result's `task` references the `tasks/task/v2` or `tasks/task/v3` task
  that tracks the case, such as the one the weekly loop opened when the case
  failed.
- `setup` says how the run was prepared and `summary` what it showed, both
  as prose.
- `written_by` names the plugin and hook that wrote the run, such as
  `runs/subagent-stop`, when a hook wrote it without an agent. A run an agent
  or a person wrote leaves it out.

## Capabilities

`board runs record --suite /suites/board-tests` writes a new `runs/run/v1`
under `<suite>/runs/<YYYYMMDDTHHMMZ>-<4-hex>` in one command (or from another
Starlark plugin with `board.call("runs.record", {...})`). When no suite exists
at `suite` and `create_suite` is `true` (the default), it creates a
`runs/suite/v1` there in the same commit using `method`, `kind` and `subjects`;
with `--create_suite false` it refuses with `runs::suite::not_found`, and if a
non-suite record already lives at `suite` it refuses with
`runs::record::not_a_suite`. It returns `path`, `suite`, `created_suite`,
`outcome` (`pass` or `fail`), `passed`, `failed` and `skipped`.

`runs.latest` and `runs.trend` count only the full runs of a clean revision: `scope` is
`full` and `dirty` is false. Each reports how many runs of the suite it left
out for being targeted, dirty or silent about `dirty` in `not_counted`, and in `unreadable` how many
it left out because Board marks them degraded for anything but a broken
reference or the plugin cannot read them. Each takes the suite by its
logical path, which may be in a mounted board, and refuses a path that holds
no suite with `runs::suite::not_found`.

`board runs latest --suite /suites/board-tests` returns the newest such
run by `started`, a tie going to the run whose path sorts last. It gives the run's `path`, `started`,
`finished`, `measures`, the cases that failed or erred in `failed`, each once, and
`outcome`: `fail` when any result failed or erred, else `pass`. A result
whose outcome this Board does not know counts as failed and needs no note.
`age_s` is the whole seconds since the run finished, or since it started
when it records no finish. With no run that counts, `run` is `null`.

`board runs trend --suite /suites/board-bench --measure median_ms --case get`
returns one point per run that counts, newest first: its `path`, `started` and
the measure's `value`. With `--case`, the value is that case's measure,
taken from its lowest `trial` when the case ran several; without, it is the
run's own. `limit` is 1 to 1,000 (default 1,000). `total`
counts every point, `truncated` says whether the limit left some out, and
`without_measure` counts the runs that give no number for the measure.

Each capability reads the records under the suite's `runs/` directory with
`board.records`, so a run stored elsewhere is not counted. It reads every
run of the suite, the ones that do not count included, within the limits of
one call (docs/plugins/starlark/builtins.md). Board hands a plugin at most
32 MiB in one call, and a suite past that is refused with
`runs::board::refused` and `board::plugin::run_host_data` in `fields.code`.
A call's memory has no cap, so a very large suite can instead exhaust memory
and end the command; archive its old runs. Flaky cases have no capability: query
the `records` view with `json_each` over `$.results`.

`runs.latest` and `runs.trend` print `started` and `finished` with `T`, a fraction of a second only
when it is not zero and then to six digits, and `Z` for a zero offset. A
mounted board's own schema may admit a run that the plugin cannot read: one
whose `started` or `finished` is no RFC 3339 time, whose `results` are not a
list of objects that each name a `case`, or whose measures are not numbers,
labels or flags. Such a run counts in `unreadable`.

## Skills

- Each folder under `skills/` is a skill that ships with the plugin.
- `board skills install` writes them into a skills directory.
- `skills/apply-standard` audits a repository checkout against a standard
  file and records the result as a run of a suite.
- `skills/apply-standard/sample-standard.md` is a sample standard to copy and
  edit.
- A run that apply-standard writes keeps each rule that passes by absence,
  meaning no file matches its patterns, as a `pass` result with a note.
- `skills/suite-loop` sets up a weekly loop with the person: a Claude Code
  Desktop scheduled task whose prompt, `skills/suite-loop/weekly-suite.md`,
  holds the command and a SHA-256 of the suite that the person read and
  agreed to. `skills/suite-loop/agree.md` says what the person reads first. Each run compares the suite, and its standard when it has the
  runner `apply-standard`, with those hashes. When they differ it runs
  nothing and opens one task. Otherwise it runs the prompt's command or
  audits against the standard, records the run, and opens a task for each
  failed case. A result's `task` keys the case to its task, so a later run
  closes the task when the case passes and drops it when the suite no longer
  lists the case.

## The Claude Code mod

`claude-code/` holds a Claude Code mod that counts the subagents and tasks
sessions delegate, in one run per board, machine and day, and records each
pull request a session opens as a decision on
the board that mounts the pull request's repository. In a board with the
plans plugin it refuses `gh pr create` until the command
gives the reason as `BOARD_WHY`, or marks a pull request that will close
unmerged with `BOARD_THROWAWAY=1`, which writes no decision for it.
docs/plugins/claude-code.md says what it
writes and how to load it. Outside the
desktop app the session's own id names no `local_` session, so a decision
stub's `by` keeps that id as its `agent`.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable runs

`board plugin enable runs` writes the two schemas to `.board/types/runs/` and
names the plugin in `.board/board.json`. The types stay at v1 and change in
place while the plugin has one user; after such a change, run
`board plugin enable runs` again.

## Developing

The plugin is the folder `plugins/runs/`, which Board builds in.
`plugin.json` is its manifest, with each capability's input and output
schemas written as JSON. `main.star` holds `latest`, `trend` and `record` in Starlark,
and `types/` the two record schemas. The schemas keep the bytes the plugin
has always shipped, so their properties carry titles; a test pins their git
blobs, and a change to a schema on purpose changes its blob there.

The tests of the plugin through the binary are in
`crates/board-cli/tests/built_in_review/runs.rs` and the folder `runs/` beside
it, which run the same commands in process.
