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
2. Copy weekly-suite.md and fill its three placeholders:
   - `{{board}}` with the board's folder, such as `~/Code/board`;
   - `{{suite}}` with the suite's path, such as `/suites/app-tests`;
   - `{{checkout}}` with the checkout's folder, such as `~/Code/app`.
   Leave every other part of the prompt as it is.
3. Tell the person to create a local scheduled task in Claude Code Desktop:
   Scheduled, then New task, then Only on this computer. The folder is the
   checkout's folder. The schedule is Weekly, with a day and a time. The
   instructions are the filled prompt.
   - When this session has a tool that creates scheduled tasks, offer to
     create it, and create it only when the person agrees.
   - The task runs only while the app is open and the Mac is awake. A Mac
     that sleeps through the time gets one catch-up run when it wakes. The
     prompt stops when the last run finished less than six days ago, so a
     catch-up run never records a second run in one week.
4. Tell the person to click Run now once and allow the `board`, `git` and
   test commands the session asks for, choosing always allow. A later run
   that waits on a permission prompt nobody answers stalls.

## Running it by hand

A run started by hand always records, even when the last run is less than
six days old. Only a scheduled start stops then. The prompt tells the two
apart by its first line: a hand start begins with the line
`Started by hand.`, followed by the filled prompt.

- When the person asks you to run the loop now, start the run in this
  session: read the filled prompt and follow it as a session that begins
  with `Started by hand.`.
- Run now in Claude Code Desktop sends the prompt alone, so it counts as a
  scheduled start and stops within six days of the last run. To record a
  run then, the person starts a session in the checkout whose first
  message is `Started by hand.` and the filled prompt.
- A hand run counts as the week's run: the next scheduled start within six
  days of it stops.

## What each run leaves

- A run of the suite at `<suite>/runs/<id>`. For a suite that lists its
  cases, the run has a result for every listed case, passes included.
- A task at `/tasks/<suite name>-<case>-<id>.md` for each failed case that
  no open task tracks. The run's result for the case names the task in
  `task`, and the task names the suite and the run in `refs`.
- A task whose case passed is done. A task whose case the suite no longer
  lists is dropped, and its refs name the run that left the case out. A task whose case was skipped or has no result stays
  open.

The loop finds a case's task only through a run result's `task`. Renaming a
task's title changes nothing, and the loop never touches a task that no
result names.
