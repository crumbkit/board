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
   its cadence and action.
3. The Desktop app's `list_scheduled_tasks`, through the `scheduled-tasks`
   MCP server.

When any of the three fails, the reconcile writes nothing and the status
line names the failure. A session without the `scheduled-tasks` server,
such as one in a terminal, reconciles nothing and says so.

Each schedule has one task, with the id `board-<schedule name>`. The mod
owns only the tasks it created, whose ids its store holds:

- A schedule with no task gets one through `create_scheduled_task`, with
  `notifyOnCompletion: false`.
- When a schedule's prompt or cadence changes, the mod rewrites its task
  through `update_scheduled_task`. The mod compares the schedule with what
  it last wrote, not with the listed task, so a hand edit to a mirrored
  task stays until the schedule changes.
- When a task the store does not hold already has the wanted id, such as
  one a person named `board-<something>`, the mod leaves it and the status
  line lists it as taken.
- A task the mod created whose schedule is gone, `done` (a one-shot that
  ran) or meant for another harness or machine is deleted through
  `delete_scheduled_task`. When the list shows the prompt, the mod deletes
  the task only if the prompt still carries the mod's run line; otherwise
  it leaves the task, drops its store entry and logs it. The app leaves a
  deleted task's `SKILL.md` on disk.
- A task whose schedule `due` or `board get` could not read is left alone.

The mod never rewrites or deletes a task its store does not hold.

## Cadence

Desktop reads a cron in the machine's zone, takes a one-time `fireAt`, and
has no interval. The machine's zone is `TZ` when it names a zone, else the
zone the runtime reports.

- A cron passes through when its `tz` is the machine's zone, spelled the
  same way. The runtime gives no canonical zone name, so an alias such as
  `Etc/UTC` for `UTC` is not mirrored.
- An `at` still to come becomes `fireAt`.
- An `every` becomes a cron counted from its `from` when a cron repeats
  exactly as often. An interval that divides an hour, such as `15m` or
  `1h`, is mirrored in any zone whose clock changes by whole hours. An
  interval of hours that divides a day, such as `6h`, and the intervals
  `1d` and `7d`, are mirrored only in a zone with one offset all year,
  because after a clock change a local cron falls an hour away from slots
  counted in real time. On a Mac in a zone with daylight saving time, a
  `1d` or `7d` interval is therefore not mirrored. To run daily work
  there, use a daily cron with its `tz`, such as `0 9 * * *` in
  `Europe/London`.

Any other cadence is not mirrored: the status line names the schedule, the
debug log gives the reason, and any task it had is left as it was. Board
still reports its misses.

## Prompts

Each task's prompt starts with the run line
`Board schedule: /schedules/<name> run <token>` and a blank line. The token
is sixteen random hex digits that the mod draws when it creates the task
and keeps in its store. A prompt action follows verbatim. A task action
tells the session to run `board tasks add` with the title and text, and a
call action tells it to run `board call <call>` with the input on stdin.

## Recording a run

A prompt that Claude Code marks as a scheduled trigger, that the SDK sent,
or whose origin it cannot name, starts a run only when one of its lines is
a run line whose token matches the token the store holds for that task.
Desktop sends what a person types or pastes through the SDK too, so a
typed or pasted schedule line with no token or a wrong token, or a
`<scheduled-task>` tag alone, starts nothing. A prompt typed in Claude
Code's own composer never starts a run.

When the main loop's turn ends, the mod reads `schedules.due` at the
turn's start time and calls `schedules.ran` with the slot that was latest
then as `due`, so a turn that ends after the next slot is credited to the
slot it started for. When that read fails, `schedules.ran` picks the slot.
The call also passes `harness: claude-code`, the start and end times and
the session's `local_` id. A turn that answered records `ok`; one that
ended on an API error, a refusal or an interruption records `failed` with
a note that says which. The transcript gets one row naming the run, or the
refusal. A session that closes first records nothing, and Board reports
the slot as missed after its grace.

## Status line and store

The status line reads `board schedules: 3 mirrored, 1 due, 0 missed`, then
lists the schedules not mirrored, those it could not read, the ids taken,
and each task whose create, update or delete the app refused. A refused
delete keeps the task and its store entry, and the next reconcile retries.

The store key `mirrored` holds, for each task the mod created, its run
token and a digest of the prompt and trigger last written. A new task's
token is written before the create and each digest after its tool call, so
the next reconcile repairs a crash between the two. A refused create drops
the token. An entry whose task and schedule are both gone is dropped.

## Accounts

Each Claude Desktop account keeps its own task list. Each account whose
sessions run the mod gets its own copy of each task, so a schedule fires
once per such account.

## What the tests do not show

`claude plugin test` stands in for `board` and the app. The tool names,
arguments and answers were read from the app's bundle and have not yet
been seen working in a live session, and neither has the way the app
frames a task's prompt when it starts the task's session. If the app sends
only its `<scheduled-task>` tag without the stored prompt, no run is
recorded, and Board reports each slot as missed after its grace.
