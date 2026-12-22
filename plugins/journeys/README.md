# journeys

A Board plugin, shipped as the Starlark folder `plugins/journeys/`, that
keeps user journeys as records and runs them. A journey is one flow a
person or an agent goes through in an app, with the steps they take and what
they should see at each. A program decides each exit status, output pattern,
JSON value and accessibility-snapshot line; the agent judges the rest.
`SKILL.md` says how to write, run and record journeys.

Run `board plugin enable journeys` in a board, beside `runs`, whose run records it reads and gives. It writes two schemas:

- `journeys/journey/v1`: a journey's frontmatter, at `/journeys/<app>/<name>.md`.
- `journeys/steps/v1`: a sequence of steps several journeys share, at
  `/journeys/<app>/steps/<name>.md`, with `params`. A journey includes one
  with a line `use: <path> key=value` in its Steps; the steps take that
  line's place with each `{key}` filled from the line or the parameter's
  `default`. A steps record uses no other.

A run of an app's journeys is a `runs/run/v1` in the suite
`/suites/journeys-<app>`, one result per journey, whose `case` is the
journey's file name without `.md`. Its evidence is each journey's
`steps.json` under `/suites/journeys-<app>/evidence/<run>/<case>/`. The
journey never holds its own result.

## Capabilities

| Capability | Writes | Does |
| --- | --- | --- |
| `check --path <journey>` | nothing | The journey's steps after `use:` lines expand, and each problem: a malformed `json:`, `keep:` or `see:` line, a `use:` line that names no steps record, misses a parameter or names an unknown one, a steps record that uses another, and a frontmatter reference that does not resolve. |
| `run --path <journey> --out <dir>` | `<dir>/steps.json` | Runs Before, Steps and After. Each step's console commands run in one `bash --noprofile --norc`, with `set -o pipefail`, each with stdin from `/dev/null`, its stdout and stderr kept to 64 KiB each. A step fails on any failed line, is blocked on an unbound `{name}` or a missing snapshot or screenshot, and waits as `unjudged` on an `expect:` line. After a failed step a `reads` journey goes on; a `writes` or `destroys` one skips the rest and runs After. Running into the same `<dir>` merges, so `--parts` splits a web journey around the agent's browser work. |
| `judge --out <dir> --step <id>` | `<dir>/steps.json` | Records `--verdict` on the step's `expect:` lines with `--why`, and `--cause` (product, journey or environment) for a failure. |
| `record --outs <dir>... --suite <suite>` | nothing | The lines of one `board put --batch`: each journey's steps.json, then the run record. Each screenshot of a failed step is in `shots`. Refused while an `expect:` line is unjudged. |
| `tree --app <app>` | nothing | The app's journeys by `entry`, then by each steps record they use (always a branch), then by step headings two or more share at the same place; a run of headings only one journey has is left out. Each journey carries its newest result. With `--entries`, `gaps` lists the entry points no journey has as `entry` or names in `covers.commands`, leaving out the root command and each command with subcommands. |
| `affected --paths <path>...` | nothing | The journeys whose `covers.files` name a changed path, whose `covers.paths` hold one, that use a changed steps record or that changed themselves, and the changed paths none covers. |

## What run reaches

`run` executes the shell commands a journey holds, as the person who calls
it, with only the variables Board passes a program. It refuses a journey
reached through a mount, and one that uses a steps record reached through
a mount (`journeys::run::mounted`), since a mount brings data, never
commands to run. A step whose bash cannot start is blocked; one that passes
its time limit fails. It reads and writes files only in the folder
`--out` names, through `/bin/sh`. A step's commands stop at 600 seconds,
and the whole call at an hour.

## Codes

`journeys::journey::not_found`, `wrong_type` and `invalid`;
`journeys::run::mounted`, `both` and `bad_var`; `journeys::judge::no_step` and `no_expect`;
`journeys::record::unjudged` and `bad_version`; `journeys::out::not_run`,
`other_journey`, `unreadable` and `unwritable`.
