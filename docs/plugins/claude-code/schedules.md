# The schedules mod

This file holds detail for docs/plugins/claude-code.md. It says how
`board-schedules` fires Board schedules through Claude Desktop scheduled
tasks and what it records.

The schedules plugin stores schedules and says which are due, and never
starts work (docs/plugins/built-in/schedules/README.md). `board-schedules`,
in `plugins/schedules/claude-code/`, is the harness that fires them in
Claude Code. It mirrors each schedule into one Desktop scheduled task, and
records each run that task starts as a `schedules/run/v1`. The agent does
nothing extra. The mod adds no capability, no record type and no context
block.

## Options

- `board`: the directory of the board that holds the schedules. When empty,
  the mod runs `board --personal`.
- `interval_minutes`: how often the mod reconciles after the session starts,
  60 by default.

## Reconcile

At session start, and every `interval_minutes` after, the mod reconciles.
It reads, in order:

1. `board call schedules.due` with `all`, `harness: claude-code` and this
   machine's label as `machine`. The label is read as Board reads it:
   `BOARD_MACHINE`, then the first line of `~/.config/board/machine`, then
   `scutil --get LocalHostName`, then `hostname -s`. The rows include
   schedules that name no harness or machine.
2. `board get` on each schedule whose row is `ok`, `due` or `missed`, for
   its cadence and action, which a `due` row does not carry.
3. The Desktop app's `list_scheduled_tasks`, through the `scheduled-tasks`
   MCP server.

When any of the three fails, the reconcile stops before it writes anything,
and the status line names the failure. A session without the
`scheduled-tasks` server, such as one in a terminal, reconciles nothing and
says so in the status line.

Each schedule has one task, with the id `board-<schedule name>`:

- A schedule with no task gets one through `create_scheduled_task`, with
  `notifyOnCompletion: false`, so the reconciling session is not told of
  each run.
- A task whose prompt or trigger differs from what the mod last wrote is
  rewritten through `update_scheduled_task`.
- A task that exists but that the store does not know, as after a crash
  between a create and the store write, is adopted with no call when the
  list shows its prompt and trigger unchanged, and rewritten otherwise.
- A `board-` task whose schedule is gone, `done` (a one-shot that ran) or
  meant for another harness or machine is deleted through
  `delete_scheduled_task`. The app leaves the task's `SKILL.md` on disk.
- A task whose schedule `due` or `board get` could not read is left alone.

The mod never touches a task whose id does not start with `board-`.

## Cadence

Desktop reads a cron in the machine's zone, takes a one-time `fireAt`, and
has no interval. The machine's zone is `TZ` when it names a zone, else the
zone the runtime reports.

- A cron passes through when its `tz` is the machine's zone.
- An `at` still to come becomes `fireAt`.
- An `every` becomes a cron counted from its `from` when a cron repeats
  exactly as often. Steps that divide an hour, such as `15m`, and `1h` work
  in any zone whose clock changes by whole hours. Steps of hours that
  divide a day, `1d` and `7d` work only in a zone with one offset all year,
  because a local cron drifts an hour from slots counted in real time after
  a clock change.

Any other cadence is not mirrored: the status line names the schedule, the
debug log gives the reason, and any task it had is left as it was. Board
still reports its misses.

## Prompts

Each task's prompt starts with the line `Board schedule: /schedules/<name>`
and a blank line. A prompt action follows verbatim. A task action tells
the session to run `board tasks add` with the title and text, and a call
action tells it to run `board call <call>` with the input as JSON on stdin.

## Recording a run

A prompt that Claude Code marks as a scheduled trigger, that the SDK sent,
or whose origin it cannot name, starts a run when it holds the schedule
line on a line of its own, or a `<scheduled-task name="board-<name>">` tag.
A prompt the person typed never starts one. The mod notes the schedule and
the time in session state. When the main loop's turn ends it calls
`schedules.ran` with `harness: claude-code`, the start and end times, and
the session's `local_` id. A turn that answered records `ok`; one that ended
on an API error, a refusal or an interruption records `failed` with a note
that says which. The transcript gets one row naming the run, or the
refusal. A session that closes first records nothing, and Board reports
the slot as missed after its grace.

## Status line and store

The status line reads `board schedules: 3 mirrored, 1 due, 0 missed`, then
lists the schedules not mirrored, those it could not read, and each task
whose create, update or delete the app refused. A refused delete leaves the
task and its store entry, and the next reconcile tries again.

The store key `mirrored` holds, for each task id, a digest of the prompt
and trigger the mod last wrote. It is written after each tool call
succeeds, so a crash between the two is repaired by the next reconcile.
An entry whose task is gone and whose schedule is gone is dropped with no
call.

## What the tests do not show

`claude plugin test` stands in for `board` and the app. The tool names,
arguments and answers copy the app's own, read from its bundle; they were
not checked against a running app, and neither was how the app frames a
task's prompt when it starts the task's session.
