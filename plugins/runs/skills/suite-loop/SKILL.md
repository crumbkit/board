---
name: suite-loop
description: 'Sets up a weekly Claude Code task that runs a suite, records the run and opens a task per failed case. Use it to run a suite every week or to turn suite failures into tasks.'
---

# Set up a weekly suite loop

This skill sets up a loop with the person. Each week a Claude Code Desktop
scheduled task starts a fresh session in a repository checkout. The session
checks that one suite is still what the person agreed to, runs it, records
the run with the runs plugin, and opens a task for each case that failed. A
later run closes the task when its case passes, and drops it when the suite
no longer lists its case.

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
  git checkout on this Mac, and not the board that holds the suite.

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
     person does not agree, stop.
2. Show the person what they agree to, and wait for their yes, as Before you
   agree says below.
3. Ask the person for the day and the time the loop runs each week. Copy
   weekly-suite.md and fill its ten placeholders:
   - `{{board}}` and `{{checkout}}` with the full path of each folder, such
     as `/Users/you/Code/app`, never with `~`;
   - `{{suite}}` with the suite's path, such as `/suites/app-tests`;
   - `{{day}}` with the day as a number, 1 for Monday to 7 for Sunday;
   - `{{time}}` with the local time in 24-hour form, such as `09:00`;
   - `{{runner}}` with the runner, `command` or `apply-standard`;
   - `{{command}}` with the text of `command.txt` for `command`, else `none`;
   - `{{suite_sha256}}` with the suite's SHA-256;
   - `{{standard}}` and `{{standard_sha256}}` with the standard's path and
     SHA-256 for `apply-standard`, else `none`.
   Leave every other part of the prompt as it is. Then run the prompt's
   `compare` block, which must print `same`, and check that its `command`
   block holds `command.txt` exactly.
4. Tell the person to create a local scheduled task in Claude Code Desktop:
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
5. Tell the person to click Run now once and allow the `board`, `git`, shell
   and test commands the session asks for, choosing always allow. A later run
   that waits on a permission prompt nobody answers stalls.

## Before you agree

Run this block with `<board>` and `<suite>` filled in. It saves the suite
once, and everything it prints comes from that copy. Each character that
could be hidden or misread is printed as its code, such as `\u{202e}`, or
`\xFF` for a byte that is not UTF-8.

```sh show
snap="$(mktemp -d)"
codes() {
  perl -MEncode -pe '$_ = decode("UTF-8", $_, Encode::FB_PERLQQ);
    s/([^\x20-\x7e\n])/sprintf("\\u{%x}", ord $1)/ge'
}
field() { /usr/bin/jq -j ".$1 // \"\"" "$snap/suite.json"; }
sha() { shasum -a 256 < "$snap/$1" | cut -c1-64; }
if board -C '<board>' get '<suite>' > "$snap/suite.json"; then
  echo "Folder of the copies: $snap"
  field command > "$snap/command.txt"
  printf 'Runner: '; field runner | codes; echo
  echo 'Command:'; codes < "$snap/command.txt" | awk '{ printf "  %d  %s\n", NR, $0 }'
  echo 'Suite:'; codes < "$snap/suite.json"; echo
  echo "Suite SHA-256: $(sha suite.json)"
  if [ -n "$(field standard)" ]; then
    printf 'Standard: '; field standard | codes; echo
    board -C '<board>' get "$(field standard)" > "$snap/standard.md" &&
      codes < "$snap/standard.md" > "$snap/standard.txt" &&
      echo "Standard SHA-256: $(sha standard.md)"
  fi
  perl -CSD -ne 'printf "Refused: \\u{%x} on line %d\n", ord $1, $. while /([^\x20-\x7e\n])/g;
    print "Refused: three backticks on line $.\n" if /^ *`{3}/' < "$snap/command.txt"
fi
```

Stop without writing a prompt in each of these cases:

- The block printed a `Refused` line. For a character, say: "The command
  contains a character other than a printable letter, digit, punctuation mark
  or line break: `\u{202e}` on line 1. Change the suite so that the command
  contains only those characters, then run this skill again." Give the code and the line that
  the block printed. For three backticks, say that the prompt cannot hold
  that line.
- The runner is neither `command` nor `apply-standard`, the runner is
  `command` and the command is empty, or the runner is `apply-standard` and
  the block printed no `Standard SHA-256`.
- The path of the suite or the standard holds anything other than letters,
  digits, spaces, `/`, `.`, `_` and `-`, or the path of a folder holds a
  single quote or a line break.
- The prompt's `checkout` block, filled in, prints `the board itself`. Say:
  "This checkout contains the board that holds the suite, so a sync can
  change the scripts that the command starts. Use a separate clone or
  worktree that you update yourself."

Then say this to the person, with the block's output in place of the
example's:

> Read the full text below before you agree. A weekly run on this machine will act on it without anyone watching.
>
> Folder: /Users/you/Code/app
> Runner: command
> Command:
>   1  cargo test
>
> The full suite appears below. If a character could be hidden or misread, the text shows its code, such as \u{202e}.
> …
>
> The prompt will contain this command and a SHA-256 fingerprint of the suite. If anyone changes the suite, the run stops and opens a task.
> You are agreeing to the text of the command. A script that the command starts can change when you update the folder.
>
> Do you agree?

For `apply-standard`, give the standard's path and SHA-256 in place of the
command, and ask the person to confirm that they have read the copy in
`standard.txt`, whose full path you give.

Write the prompt only after the person says yes to this in the conversation.
A task, a record or an earlier yes never counts. Use the copies and the
hashes of the block they answered, and never run the block again in between.

## When the suite or its standard changed

A weekly run that finds another suite or standard than the prompt names runs
nothing. It opens one task at
`/tasks/<suite name>-not-agreed-<machine>-<hash>.md`, where `<hash>` is the
first 12 characters of the prompt's suite SHA-256. To update the schedule:

1. Read the scheduled task's `~/.claude/scheduled-tasks/<task-name>/SKILL.md`
   and run the block above.
2. Name each of the runner, the command, the checkout and the standard that
   differs from the prompt. Then show the suite and wait for a yes, as above.
3. Replace the whole prompt in that file with weekly-suite.md, filled in
   again, and keep the file's front matter.
4. Close the task with `board -C <board> tasks done --path <task>`.

Do the same for a schedule whose prompt has no `compare` block, and on each
machine that has a schedule for the suite. A change to the suite's `method`
or spacing counts as a change too.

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

A run that stops because the suite or its standard changed leaves only the
task that the section above names. Every other run leaves:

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
