# schedules

A Board plugin that stores schedules and their runs, and says which are
due or missed. It never starts work. Whatever fires a schedule reads `due`
and records each run with `ran`.

## Enabling

Board has the plugin built in:

    board plugin enable schedules

This writes the schemas it ships to `.board/types/schedules/`.

## Records

`schedules/schedule/v1` sits at `/schedules/<name>`:

```json
{
  "$type": "schedules/schedule/v1",
  "summary": "Sweep the board for stale questions.",
  "cadence": {"cron": "0 9 * * 1", "tz": "Europe/London"},
  "grace": "2h",
  "action": {"kind": "prompt", "prompt": "Run the weekly sweep."},
  "harness": "claude-code"
}
```

- `cadence` is one of `{cron, tz}` (a five-field cron expression read in
  an IANA zone), `{every, from}` (an interval counted from a first slot),
  or `{at}` (one slot).
- `grace` is how late a slot may run before it is missed, such as `30m`.
- `action` is a prompt, a task (`title` and an optional `text`), or a
  plugin call (`call`, such as `plans.stale`, and an optional `input`).
- `harness` and `machine` say where it is meant to run; left out, anywhere.

`schedules/run/v1` sits at `/schedules/<name>/runs/<yyyymmddThhmmssZ>`,
named by when it started. It holds the `schedule` it fulfils, the `due`
slot it ran for, `started` and `finished`, the `outcome` (`ok`, `failed` or
`skipped`), an optional `note`, `harness`, `machine` and `by`, never the
work's output.

## Capabilities

- `add --name <n> --summary <s> --grace <d>`, one cadence (`--cron` with
  an optional `--tz`, `--every` with an optional `--from`, or `--at`) and
  one action (`--prompt`, `--task-title` with an optional `--task-text`,
  or `--call` with its `input` on stdin). A cron with no `--tz` gets this
  machine's zone, and `--every` with no `--from` starts now. `--replace
  true` replaces a schedule of the same name.
- `ran --schedule <path> --outcome ok|failed|skipped` records one run.
  `--due` defaults to the latest slot at or before now, `--finished` to
  now, `--started` to `--finished`, and `--machine` to this machine's
  label.
- `due [--at <time>] [--harness <h>] [--machine <m>] [--all true] [--apply
  true]` gives each schedule's row: `state`, `slot` (its latest slot at or
  before `--at`), `last_run` (`{run, outcome, at}` or null), `code` and
  `warnings`. `hidden` counts the ok and done rows left out without
  `--all true`. `--harness` and `--machine` keep the schedules meant for
  that harness or machine, or for any.

## States

At `--at`, a schedule whose latest slot has a run, however it ended, is
`ok`, or `done` when it is a one-shot. A slot with no run is `due` until
its grace passes, then `missed`. A schedule before its first slot is `ok`.
Only runs at or before `--at` count. `last_run` is the run with
the newest `finished` (else `started`) at or before `--at`, from any slot,
with the file name breaking a tie, so a missed row can show an older `ok`
run.

Rows that report a problem come first: a schedule that cannot be read,
then missed ones. Rows that report a warning come next: due ones, and those
with a run that cannot be read. The rest follow. A run that cannot be read
is passed over for `last_run` and listed in `warnings` with its code.

## Missed schedules

`due --apply true` keeps one open task titled `The <name> schedule missed
a run` for each missed schedule, through `tasks.add`, and closes it with
`tasks.done` once the latest slot has a run. `applied` lists the tasks
opened and closed, and in `failures` each refused task write, which the
next apply tries again.

## Codes

- `schedules::cadence::invalid`: a cron, zone, interval or time that
  cannot be read, or not exactly one cadence. `fields.field` names it.
- `schedules::action::invalid`: not exactly one action.
- `schedules::grace::invalid`: a grace too long to count.
- `schedules::schedule::exists`: add `--replace true`, or choose another
  name.
- `schedules::schedule::not_found`: run `board schedules due --all true`.
- `schedules::schedule::unreadable`: `fields.code` says why; fix the
  schedule with `add --replace true`.
- `schedules::run::no_slot`: the schedule has no slot yet; name it with
  `--due`.
