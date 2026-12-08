---
name: suite-loop
description: 'Sets up a weekly Claude Code task that runs a suite, records the run and opens a task per failed case. Use it to run a suite every week or to turn suite failures into tasks.'
---

# Set up a weekly suite loop

This skill sets up a loop with the person. Each week a Claude Code Desktop
scheduled task starts a fresh session in a repository checkout. The session
runs one suite, records the run with the runs plugin, and opens a task for
each case that failed. A later run closes the task when its case passes, and
drops it when the suite no longer lists its case.

weekly-suite.md, beside this file, is the scheduled task's prompt.

## What you need

- The person names the board to record in. Pass it to every command as
  `board -C <board>`. When the person names no board, use the board you are
  in.
- The board must enable the runs and tasks plugins. When `board put` or
  `board get` refuses with `board::record::unknown_type`, run
  `board -C <board> plugin enable runs` and
  `board -C <board> plugin enable tasks`.
- The board's copy of the runs schema must know `runner`, `standard` and
  `task`. When writing the suite in step 1 refuses with
  `board::record::invalid` and the hint names `runner` or `standard`, the
  copy is older than this skill: run `board -C <board> plugin enable runs`,
  which replaces older schemas, then write the suite again.
- The person names the suite, such as `/suites/app-tests`. When the board
  holds no suite, write one with the person first.
- The person names the repository checkout the suite runs in. It must be a
  git checkout on this Mac.

## Steps

1. Read the suite with `board -C <board> get <suite>`.
   - The loop runs a suite by its `runner` field, never by its `method`.
   - When the suite has `runner`, check that it has the field the runner
     needs: `command` for `runner: command`, and `standard` for
     `runner: apply-standard`.
   - When the suite has no `runner`, propose one to the person. Propose
     `command` with the command that runs the suite in the checkout, such as
     `cargo test`. Propose `apply-standard` with `standard`, the board path of
     the standard file, when the apply-standard skill audits the suite.
   - Write the suite with the runner only when the person agrees, with
     `board -C <board> put <suite>` and the whole suite on stdin. When the
     person does not agree, stop. The weekly prompt stops on a suite with no
     runner.
2. Ask the person for the day and the time the loop runs each week. Copy
   weekly-suite.md and fill its five placeholders:
   - `{{board}}` with the board's folder, such as `~/Code/board`;
   - `{{suite}}` with the suite's path, such as `/suites/app-tests`;
   - `{{checkout}}` with the checkout's folder, such as `~/Code/app`;
   - `{{day}}` with the day as a number, 1 for Monday to 7 for Sunday;
   - `{{time}}` with the local time in 24-hour form, such as `09:00`.
   Leave every other part of the prompt as it is.
3. Tell the person to create a local scheduled task in Claude Code Desktop:
   Scheduled, then New task, then Only on this computer. The folder is the
   checkout's folder. The schedule is Weekly, with the same day and time as
   `{{day}}` and `{{time}}`. The instructions are the filled prompt.
   - When this session has a tool that creates scheduled tasks, offer to
     create it, and create it only when the person agrees.
   - The prompt tells the scheduled firing apart from Run now by the time it
     starts, so the schedule and the prompt must name the same day and time.
     When the person changes the schedule, change `{{day}}` and `{{time}}`
     in `~/.claude/scheduled-tasks/<task-name>/SKILL.md` too. Until then
     every scheduled firing records, as Run now does.
   - The task runs only while the app is open and the Mac is awake. A Mac
     that sleeps through the time gets one catch-up run when it wakes.
4. Tell the person to click Run now once and allow the `board`, `git` and
   test commands the session asks for, choosing always allow. A later run
   that waits on a permission prompt nobody answers stalls.

## Running it by hand

Run now records. Pressing Run now on the scheduled task records a run even
when the last run is less than six days old. Only the scheduled firing
stops then.

- The prompt cannot see how Desktop started it, because the scheduled
  firing, Run now and a catch-up run all send the prompt alone. It counts
  the minutes since `{{day}}` at `{{time}}`. A session that starts 15
  minutes or less after that time is the scheduled firing, and stops when a
  run was recorded less than six days ago. A session that starts more than
  15 minutes after it counts as started by hand and records, even within
  six days of the last run.
- Run now pressed 15 minutes or less after the scheduled time counts as the
  scheduled firing. The session says so; Run now pressed more than 15
  minutes after the time records.
- When `{{day}}` or `{{time}}` is not filled in, or is not a weekday from 1
  to 7 and a time such as `09:00`, the prompt has no known scheduled time.
  Every session then counts as started by hand and records, and its last
  line says to fill them in.
- The count reads the clock, so on the night daylight saving time starts
  or ends it is off by an hour. A scheduled firing that night may record,
  and Run now pressed in the repeated hour after the scheduled time may
  stop; Run now an hour later records.
- A catch-up run starts more than 15 minutes after the time, so it records
  like Run now.
  It records a second run in one week only when Run now recorded a run since
  the last scheduled time and the Mac then slept through the next one.
- When the person asks you to run the loop now, start the run in this
  session: read the filled prompt and follow it as a session whose first
  line is `Started by hand.`. That line always records, whatever the time.
- A run started by hand counts as the week's run: the scheduled firing
  within six days of it stops.

## What each run leaves

- A run of the suite at `<suite>/runs/<id>`. For a suite that lists its
  cases, the run has a result for every listed case, passes included.
- A task at `/tasks/<suite name>-<case>-<id>.md` for each failed case that
  no open task tracks. The run's result for the case names the task in
  `task`. The task names the suite in `context`, and the suite and the run
  in `refs`.
- A task whose case passed is done. A task whose case the suite no longer
  lists is dropped, and its refs name the run that left the case out. A task whose case was skipped or has no result stays
  open.

The loop finds a case's task only through a run result's `task`. Renaming a
task's title changes nothing, and the loop never touches a task that no
result names.
