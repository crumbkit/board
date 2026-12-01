# The schedules mod

This file holds detail for docs/plugins/claude-code.md. It says how
`board-schedules` fires Board schedules through Claude Desktop scheduled
tasks and what it records.

The schedules plugin stores schedules and says which are due, and never
starts work (docs/plugins/built-in/schedules/README.md). `board-schedules`,
in `plugins/schedules/claude-code/`, is the harness that fires them in
Claude Code. It mirrors each schedule into one Desktop scheduled task, and
records each run that task starts as a `schedules/run/v1`, with nothing
asked of the agent. The mod adds no capability, record type or context
block.

## Options

- `board`: the directory of the board that holds the schedules. When empty,
  the mod runs `board --personal`.
- `interval_minutes`: how often the mod reconciles after the session starts,
  60 by default.

## Reconcile

At session start, and every `interval_minutes` after, the mod reconciles.
One session on the Mac reconciles at a time, holding the folder
`board-schedules-reconcile.lock` in the temporary directory. A session that
finds it skips this reconcile; a lock older than 15 minutes is taken over.
The reconcile reads, in order:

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

Each schedule has one task. Its id is `board-<schedule name>`, or
`board-<schedule name>-2` and on when that id is in use (see Where the app
keeps a task). The mod owns only the tasks it created: those its store
holds, and those whose prompt carries its run line (see Prompts).

- A schedule with no task gets one through `create_scheduled_task`, with
  `notifyOnCompletion: false`.
- When a schedule's prompt or cadence changes, the mod rewrites its task
  through `update_scheduled_task`. The mod compares the schedule with what
  it last wrote, not with the listed task, so a hand edit to a mirrored
  task stays until the schedule changes.
- When a task with no run line of the mod's already has the id
  `board-<schedule name>` in any account, such as a person's, the
  mod leaves it and the status line lists it as taken.
- A task the mod created whose schedule is gone, `done` (a one-shot that
  ran) or meant for another harness or machine is deleted through
  `delete_scheduled_task`. When the list shows the prompt, the mod deletes
  the task only if the prompt still carries the mod's run line; otherwise
  it leaves the task, drops its store entry and logs it.
- A task whose schedule `due` or `board get` could not read is left alone.

## Where the app keeps a task

A live check of the app on 1 Dec 2026 found this:

- Every Desktop account on the Mac keeps its task prompts in one shared
  folder, `~/.claude/scheduled-tasks/<task id>/SKILL.md`.
- Each account lists its own tasks in its own `scheduled-tasks.json`,
  under `~/Library/Application Support/Claude/claude-code-sessions/` or
  `local-agent-mode-sessions/`, then `<account>/<org>/`.
- The app's delete removes the task from the account's list and leaves its
  folder. The app's create refuses an id whose folder exists, in any
  account.

The mod reads these files and never writes them:

- A schedule fires in one account only: the account whose session created
  its task first. A session of another account finds the task in that
  account's list, leaves it, keeps its store entry and lists it in the
  status line as in another account. Only sessions of the owning account
  update or delete it. To move a schedule, delete its task in the owning
  account; the next reconcile of any account creates a new one.
- When a schedule's task is gone from every account but its folder stays,
  the mod creates the task under the next free id, `board-<name>-2` and
  on: one with no folder, in no account's list and in no store entry. It
  never touches an old folder; a person may remove one.
- When the app's support folder cannot be listed, the mod cannot tell a
  task in another account from a leftover folder, so it neither creates
  the task again nor drops its entry.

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
and keeps in its store. When a store entry is lost, the owning account's
next reconcile takes the token back from the task's prompt. The token
tells the task's own prompt from typed text; it is not a secret, because
any session can read the prompt. A prompt action follows verbatim. A task
action tells the session to run `board tasks add` with the title and text,
and a call action tells it to run `board call <call>` with the input on
stdin.

## Recording a run

In the live check, a fired task's first prompt had the transcript origin
`{kind: task-notification, subkind: scheduled-trigger}`, which Claude Code
passes to a hook as the kind `scheduled-trigger`. Its text was the app's
tag `<scheduled-task name="<task id>" file="<SKILL.md path>">`, a preamble,
the task's prompt, then `</scheduled-task>`.

A prompt starts a run only when its origin is `scheduled-trigger`, it
opens with the app's tag, and it carries a run line whose schedule and
token the store holds for the task the tag names. A prompt of any other
origin, such as typed or pasted text, never starts a run.

"Run now" in the app sends the same origin, with `fireReason: scheduled`,
so the mod cannot tell it from a timed run. A run started by hand counts
as the schedule's run, for the slot that was latest when it started.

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
the tasks in another account or left while other accounts are unread, and
each task whose create, update or delete the app refused. A refused
delete keeps the task and its store entry, and the next reconcile retries.

The store key `mirrored` holds, for each task the mod created, the
schedule it mirrors, its run token and a digest of the prompt and trigger
last written. Every account's sessions share this one store, and each
write reads it again and changes only its own entry. A new task's token is
written before the create and each digest after its tool call, so the next
reconcile repairs a crash between the two. A refused create drops only a
token the same reconcile drew. An entry is dropped when its task is
deleted, or when no account lists its task and no live schedule owns it.

## What the tests do not show

`claude plugin test` stands in for `board` and the app's tools and files,
as the live check saw them. The tests do not show the app firing on time or
while the Mac sleeps. The live check used one account, so a second
account's refused create is taken from the create tool's own answer.
