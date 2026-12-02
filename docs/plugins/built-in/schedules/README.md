# Schedules

This file holds detail for docs/plugins/built-in.md. The `schedules`
plugin stores schedules and their runs as records, `schedules/schedule/v1`
at `/schedules/<name>` and `schedules/run/v1` at
`/schedules/<name>/runs/<yyyymmddThhmmssZ>`, and computes which schedules
are due when asked. plugins/schedules/README.md lists their fields,
capabilities and codes. Its capabilities run from shipped starlark code,
`crates/board-plugin-schedules/main.star`, while its manifest, schemas and
types stay in Rust; a board can copy and customise the code
(docs/plugins/starlark.md).

## Board expresses, a harness fires

The plugin never starts work and keeps no daemon. A harness, such as a
Claude Code scheduled task, reads `schedules.due` and records each run with
`schedules.ran`. An agent that must wait for a time writes a one-shot
schedule and ends its turn. Nothing stores a schedule's state: `due`
computes it from the schedule, its runs and the clock each time, and runs
are only added.

## Slots

`slots_of` in `main.star` reads a cadence. A cron's slots come from
`time.cron` and `time.latest`, which find its matches with croner, built
without a date library, over wall times from `board_model::Zone`, which reads
jiff's copy of the IANA zone database. A daily `0 9 * * *` in `Europe/London`
falls at 09:00 local time on both sides of a change of daylight saving. A
wall time the clock skips falls at the jump, and one it repeats falls at its
first instant. An interval's slots are whole intervals from `from`, and a
one-shot has one slot. A cron needs its `tz`, so every machine that reads the
board finds the same slots, and the plugin reads no zone from the machine. A
cron that matches no date, searched from 2000, is refused.

## States and the latest run

`judge` in `main.star` judges a schedule at a moment.
A run counts only when it ran at or before the moment, and the latest slot
counts as run when a counted run's `due` is that slot or later, whatever its
outcome. A schedule before its first slot is ok. The latest run is the
counted run with the newest `finished`, else `started`, with the file name
breaking a tie. Only the latest slot decides the state, so after a long
sleep a schedule is `due` for its grace after each new slot, then `missed`
again. Rows that report a problem come first, then rows that report a
warning, then the rest.

## The miss task

`due --apply true` finds a missed schedule's open task by its exact title
in the board's own `/tasks/` or a mounted repository's, files one with
`tasks.add` when none is open, and closes it with `tasks.done --push false`
once the latest slot has a run, as autosync keeps a failing board's task.
A refused write leaves runs untouched and is listed in `failures`, so a
later apply files the rest. A board's copy in the lower tier cannot call
`tasks.add`, so its apply is refused with `board::plugin::write_call` in
`fields.code`.
