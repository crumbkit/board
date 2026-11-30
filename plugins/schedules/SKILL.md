---
name: schedules
description: 'Schedules stored in the board, with their runs, and which are due or missed now. Use it to make work happen at a time or on a cadence, to wait for a time, or to record that a scheduled run happened.'
---

# schedules

A schedule is a record at `/schedules/<name>`. Board stores it and says
when it is due; it never starts work. Whatever fires a schedule, such as a
harness's scheduled task, reads `board schedules due` and records each run
with `board schedules ran`.

## Write a schedule

Give one cadence, a grace and one action:

```bash
board schedules add --name weekly-sweep --summary 'Sweep the board for stale questions.' \
  --cron '0 9 * * 1' --tz Europe/London --grace 2h --prompt 'Run the weekly sweep.'
board schedules add --name backups --summary 'Check the backups.' \
  --every 1d --from 2026-12-01T08:00:00Z --grace 4h --task-title 'Check the backups'
```

- The cadence is `--cron` with `--tz`, the IANA zone it is read in, such
  as `Europe/London`; `--every` (counted from `--from`, now when left out);
  or `--at` for one slot.
- `--grace` is how late a slot may run before it counts as missed.
- The action is `--prompt`, `--task-title` with an optional `--task-text`,
  or `--call <plugin>.<capability>` with its `input` on stdin and
  `--stdin`.
- `--harness` and `--machine` say where it is meant to run. Leave them out
  when anywhere will do.

## Wait for a time

When you must wait for a time, write a one-shot and end your turn:
`board schedules add --name check-deploy --summary 'Check the deploy.'
--at 2026-12-01T15:00:00Z --grace 1h --prompt '<what to do then>'`.
Never hold a session open with sleep.

## Fire and record

Run `board schedules due`, optionally with `--harness` or `--machine`. Each
row has `state` (`missed`, `due`, `ok` or `done`), `slot`, and `last_run`
(`{run, outcome, at}`, or null when it never ran). Missed rows come first.
After running a schedule's action, record it:

```bash
board schedules ran --schedule /schedules/weekly-sweep --outcome ok
```

`--due` defaults to the slot the run is for. Use `--outcome failed` or
`skipped` with `--note '<why>'` when the work did not happen. Never put the
work's output in a run.

## Missed schedules

`board schedules due --apply true` opens one task for each missed schedule
and closes it once a run is recorded. Rows with `code` are schedules that
cannot be read; rows with `warnings` have a run that cannot be read. Run
`board check <path>` on the path they name.

## Codes

- `schedules::cadence::invalid`: `fields.field` names the cadence field;
  the hint gives an example.
- `schedules::action::invalid`: give exactly one of `--prompt`,
  `--task-title` or `--call`.
- `schedules::schedule::exists`: add `--replace true`, or choose another
  name.
- `schedules::schedule::not_found`: run `board schedules due --all true`
  for the paths.
- `schedules::run::no_slot`: name the slot with `--due`.
