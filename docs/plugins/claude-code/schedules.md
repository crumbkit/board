# The schedules mod

This file holds detail for docs/plugins/claude-code.md. `board-schedules`,
in `plugins/schedules/claude-code/`, fires the schedules that the schedules
plugin stores (docs/plugins/built-in/schedules/README.md). It mirrors each
schedule into one Claude Desktop scheduled task and records each run as a
`schedules/run/v1`, with nothing asked of the agent. It adds no capability,
record type or context block.

## Options

- `board`: the directory of the board that holds the schedules; when empty,
  the mod runs `board --personal`.
- `interval_minutes`: how often the mod reconciles after the session
  starts, 60 by default.

## Reconcile

At session start and every `interval_minutes` after, the mod reconciles.
One session on the Mac reconciles at a time, holding the folder
`board-schedules-reconcile.lock` in the temporary directory; a session that
finds it skips, and a lock older than 15 minutes is taken over. The
reconcile reads `board call schedules.due` with `all`, `harness:
claude-code` and this machine's Board label, then `board get` on each live
schedule, then the app's `list_scheduled_tasks`. When any read fails, it
writes nothing and the status line names the failure. A session without
the `scheduled-tasks` server, such as one in a terminal, mirrors nothing.

Each schedule has one task, `board-<name>`, or `board-<name>-2` and on
when that id is in use. The mod owns only the tasks it created: those its
store holds, and those whose prompt carries its run line.

- A schedule with no task gets one through `create_scheduled_task`.
- When a schedule's prompt or cadence changes, the mod rewrites its task
  through `update_scheduled_task`. It compares the schedule with what it
  last wrote, so a hand edit stays until the schedule changes.
- When a task with no run line of the mod's already has the id
  `board-<name>` in any account, the mod leaves it and lists it as taken.
- A task the mod created whose schedule is gone, `done` or meant for
  another harness or machine is deleted. When the list shows its prompt
  and the prompt lost the mod's run line, the mod leaves the task and
  drops its store entry instead.
- A task whose schedule could not be read is left alone.

## Where the app keeps a task

A live check of the app on 1 Dec 2026 found that every Desktop account on
the Mac keeps its task prompts in one shared folder,
`~/.claude/scheduled-tasks/<task id>/SKILL.md`, while each account lists
its own tasks in its own `scheduled-tasks.json` under
`~/Library/Application Support/Claude/`. The app's delete leaves the
task's folder, and its create refuses an id whose folder exists. The mod
reads these files and never writes them:

- A schedule fires in one account only, the one whose session created its
  task. A session of another account finds the task in that account's
  list, leaves it, keeps its store entry and lists it as in another
  account. To move a schedule, delete its task in the owning account.
- When a schedule's task is gone from every account but its folder stays,
  the mod creates the task under the next id with no folder, in no list
  and in no store entry. It never touches an old folder.
- When the account lists cannot be read, or one account's list exists but
  cannot be read or parsed, the mod creates no task, for a new schedule or
  a held one, and drops no entry. It tries again at the next reconcile.

## Cadence

Desktop reads a cron in the machine's zone (`TZ`, else the runtime's), or
a one-time `fireAt`, and has no interval.

- A cron passes through when its `tz` is the machine's zone, spelled the
  same way; an alias such as `Etc/UTC` for `UTC` is not mirrored.
- An `at` still to come becomes `fireAt`.
- An `every` becomes a cron when one repeats exactly as often. An
  interval that divides an hour, such as `15m`, is mirrored in any zone
  whose clock changes by whole hours. An interval of hours that divides a
  day, and `1d` and `7d`, are mirrored only in a zone with one offset all
  year, because after a clock change a local cron falls an hour away from
  slots counted in real time. Use a daily cron with its `tz` instead.

Any other cadence is named in the status line and left unmirrored, and
Board still reports its misses.

## Prompts

Each prompt starts with the run line
`Board schedule: /schedules/<name> run <token>`. The token is sixteen
random hex digits the mod draws at create time and keeps in its store;
when an entry is lost, the owning account's next reconcile takes it back
from the prompt. It tells the task's own prompt from typed text and is not
a secret. A prompt action follows verbatim; a task action says to run
`board tasks add`, and a call action `board call <call>` with its input.

## Recording a run

In the live check, a fired task's first prompt had the transcript origin
`{kind: task-notification, subkind: scheduled-trigger}`, which a hook sees
as the kind `scheduled-trigger`, and opened with the app's tag
`<scheduled-task name="<task id>" file="<SKILL.md path>">`. A prompt starts
a run only with that origin and tag and a run line whose schedule and
token the store holds for the tagged task. Typed or pasted text never
does. "Run now" sends the same origin as a timed run, so a run started by
hand counts as the schedule's run.

When the turn ends, the mod calls `schedules.ran` for the slot that was
latest when the turn started, read from `schedules.due`, or lets `ran`
pick it when that read fails. It records `ok` for an answer, or `failed`
with a note for an API error, a refusal or an interruption. A session that
closes first records nothing, and Board reports the slot missed after its
grace.

## Status line and store

The status line reads `board schedules: 3 mirrored, 1 due, 0 missed`, then
names the schedules not mirrored or unread, the ids taken or in another
account, and each refused create, update or delete. A refused delete is
retried at the next reconcile.

The store key `mirrored` holds, for each task the mod created, its
schedule, its run token and a digest of what it last wrote. All accounts'
sessions share it, and each write reads it again and changes one entry. A
token is written before the create and the digest after, so the next
reconcile repairs a crash between them. A refused create drops only a
token the same reconcile drew.

## What the tests do not show

The tests stand in for `board` and the app as the live check saw it. They
do not show the app firing on time or while the Mac sleeps. The live check
used one account, so a second account's refused create is taken from the
create tool's own answer.
