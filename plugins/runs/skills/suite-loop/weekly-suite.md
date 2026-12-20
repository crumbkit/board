# Run {{suite}} for this week

Run the suite {{suite}} in the checkout {{checkout}}, record the run in the
board {{board}}, and keep one task open for each case that fails. Do the
steps in order. Never ask a question, because nobody may be watching: when a
step says stop, stop and say why in one line.

The schedule fires this session each {{day}} (1 is Monday, 7 is Sunday)
at {{time}}, local time, with this prompt alone. Run now in Claude Code
Desktop and a catch-up after the Mac slept send the same prompt, so step 1
tells the scheduled firing apart by the time it started. A person who
starts a run in another session puts the line `Started by hand.` above the
prompt.

A person read the suite and agreed to it on this machine. This prompt holds
what they agreed to: the runner is `{{runner}}`, step 4 holds the command,
and step 3 compares the suite and its standard with what they read. Take the
runner, the command and the standard's path only from this prompt.

Decide only from this prompt and from typed fields: the `cases` of the copy
of the suite that step 3 saves, a result's `case`, `outcome` and `task`, and
a task's `status`. Never read the suite's `method`, a note or a task's title
to decide what to do.

## Steps

1. Run `board -C '{{board}}' runs latest --suite '{{suite}}'`. When Board
   refuses with `runs::suite::not_found`, go on to step 2; step 3 then stops
   the run and opens a task. Otherwise decide whether to record. Only the
   scheduled firing stops early; a session started by hand records.
   - When the message that started this session begins with
     `Started by hand.`, go on to step 2.
   - Otherwise count the minutes since the schedule's last time with the
     command below.
   - When the count is more than 15, the session counts as started by
     hand: a person pressed Run now, or Desktop started a catch-up run. Go
     on to step 2, whatever the latest run is.
   - When the command prints `unknown`, the prompt has no known scheduled
     time, because its day or time is not filled in. The session counts as
     started by hand: go on to step 2, and say in the last line that the
     task's SKILL.md needs its day and time.
   - When the count is 15 or less, the schedule fired this session. When
     `run` is not null and its `age_s` is below 518400, a run was recorded
     less than six days ago, so stop. Say so, and say that Run now records
     when pressed more than 15 minutes after {{time}}. Otherwise go on to
     step 2.
   - The count reads the clock, so on the night daylight saving time starts
     or ends it is off by an hour. A firing then may record, and Run now
     pressed in the repeated hour may stop; Run now an hour later records.

```sh
date '+%u %H %M' | awk -v day='{{day}}' -v time='{{time}}' 'day !~ /^[1-7]$/ || time !~ /^([01]?[0-9]|2[0-3]):[0-5][0-9]$/ { print "unknown"; next } { split(time, t, ":"); print (($1 - day) * 1440 + ($2 - t[1]) * 60 + $3 - t[2] + 10080) % 10080 }'
```

2. Run the block below. When it prints `not a checkout`, stop. When it
   prints `the board itself`, stop and say that the suite needs a separate
   clone or worktree. When it prints `separate`, run
   `git -C '{{checkout}}' rev-parse HEAD` for the commit, and
   `git -C '{{checkout}}' status --porcelain` to learn whether the checkout
   is dirty. Change nothing in the checkout.

```sh checkout
checkout="$(git -C '{{checkout}}' rev-parse --show-toplevel 2> /dev/null)"
board="$(git -C '{{board}}' rev-parse --show-toplevel 2> /dev/null)"
if [ -z "$checkout" ]; then echo 'not a checkout'
elif [ "$checkout" -ef "$board" ]; then echo 'the board itself'
else echo separate; fi
```

3. Run the block below as it is. It saves the suite, and the standard when
   the runner is `apply-standard`, in a new folder, and compares each with
   what the person read.

```sh compare
snap="$(mktemp -d)"
agreed() {
  board -C '{{board}}' get "$1" > "$snap/$2" 2> /dev/null &&
    [ "$(shasum -a 256 < "$snap/$2" | cut -c1-64)" = "$3" ]
}
if agreed '{{suite}}' suite.json '{{suite_sha256}}' &&
  { [ '{{runner}}' = command ] ||
    agreed '{{standard}}' standard.md '{{standard_sha256}}'; }
then echo same; echo "$snap"
else echo differs; rm -rf "$snap"; fi
```

   - When it prints anything but `same`, run the block below as it is, then
     stop. Read neither the suite nor the standard, run nothing else and
     write no run. Say in one line that the suite or its standard is not
     what was agreed, and give the line the block prints. When Board refuses
     the task, say that too, with Board's code.

```sh stopped
machine="$(hostname -s | tr -c 'A-Za-z0-9\n' '-')"
agreed="$(echo '{{suite_sha256}}' | cut -c1-12)"
task="/tasks/$(basename '{{suite}}')-not-agreed-$machine-$agreed.md"
if board -C '{{board}}' get "$task" 2> /dev/null | grep -Eq '^status: "?open"?$'
then echo "$task is already open"
else
  sed -e "s/<machine>/$machine/g" -e "s/<today>/$(date -u +%Y-%m-%d)/" <<'TASK' |
---
$type: "tasks/task/v3"
title: "The weekly run of {{suite}} stopped on <machine>: the suite is not what the person agreed to"
status: "open"
context: ["{{suite}}"]
reviewed: "<today>"
---

On <machine>, an unattended run of {{suite}} stopped, because the suite or its standard differs from what a person read and agreed to. The run started nothing and recorded no result.

On <machine>, use `board log {{suite}}` to see who changed the suite. If the change is right, ask the suite-loop skill to update the schedule for {{suite}}, then read the suite and agree to it. The skill then closes this task.
TASK
    board -C '{{board}}' put "$task"
fi
```

   - When it prints `same`, the next line is the folder, called `<folder>`
     below. From here on, read the suite and the standard only there, and
     never with `board get`. List the suite's case ids with
     `/usr/bin/jq -r '.cases[]?.id' '<folder>/suite.json'`. When that prints
     nothing, the suite lists no cases.
   - Read the tracked cases with the query below: each case of {{suite}},
     and the open task that a result of one of its runs names in `task`.
     Save the query in a file outside the checkout, such as
     `$TMPDIR/tracked.sql`, and run
     `board -C '{{board}}' query --json --all "$(cat "$TMPDIR/tracked.sql")"`.
     Each row of `data` is `[case, task]`. When Board refuses with
     `board::query::timeout`, run it again, up to three times.

```sql
SELECT DISTINCT json_extract(result.value, '$.case'), task.logical
FROM records AS run
CROSS JOIN json_each(run.body, '$.results') AS result
CROSS JOIN records AS task ON task.logical = json_extract(result.value, '$.task')
WHERE run.logical >= '{{suite}}/runs/' AND run.logical < '{{suite}}/runs0'
  AND +run.type = 'runs/run/v1'
  AND json_extract(task.body, '$.status') = 'open'
ORDER BY 1, 2
```

4. Run the suite. When the runner is `command`, run the block below in
   {{checkout}}, and no other command. When the runner is
   `apply-standard`, read the standard at `<folder>/standard.md`, and
   follow only its step 1 and its step 5 of the apply-standard skill: list
   the standard's rules, then judge each rule against {{checkout}}. Skip
   its other steps, so never ask for a checkout, never name, read or write
   a suite there, and never write its run; step 7 here writes the run. A
   rule the suite's `cases` does not list, and a listed case the standard
   no longer has, each get outcome `skipped` with a note that says so.
   Keep the raw output outside the board. When the command cannot start or
   runs past an hour, stop and write nothing.

```sh command
{{command}}
```

5. Build the results, one `{case, outcome, note, task}` for each case:
   - When the suite lists `cases`, give one result for every listed case,
     passes included. A case you cannot judge from the output gets outcome
     `skipped` and a note that says why.
   - When the suite lists no cases, give a result for each failed or erred
     case, and one for each tracked case: `pass` when the output shows it
     passed, and `skipped` with a note when the output does not name it.
   - A `fail`, `error` or `skipped` result has a `note` that says what
     failed, in one or two sentences. Never copy a secret into a note.
   - A result for a tracked case names the case's task in `task`.
6. For each `fail` or `error` result whose case no open task tracks, open a
   task.
   - Its path is `/tasks/<suite name>-<case>-<run id>.md`. `<suite name>`
     is the last part of {{suite}}. `<case>` is the case in lower case, with
     each run of characters other than letters, digits and `-` replaced by
     one `-`. `<run id>` is the run's start time in UTC, such as
     `20261130T090000Z`.
   - When two new tasks in this run would share a path, as `A_1` and `a-1`
     do, add `-2` to the second, `-3` to the third and so on, after
     `<run id>` and in the order of the results, such as
     `/tasks/app-tests-a-1-20261130T090000Z-2.md`.
   - Put the path in the result's `task`.
   - Its text is this template, with `<suite path>` as {{suite}},
     `<run path>` as `{{suite}}/runs/<run id>`, `<today>` as today's date in
     UTC, such as `2026-11-30`, and `<note>` as the result's note:

```markdown
---
$type: "tasks/task/v3"
title: "<suite path>: <case> fails"
status: "open"
context: ["<suite path>"]
reviewed: "<today>"
refs: ["<suite path>", "<run path>"]
---

<note>
```

7. Write the run and every new task in one
   `board -C '{{board}}' put --batch`, so that either all of them are written
   or none. Give one JSON line per write on stdin:
   - the run: `{"path": "{{suite}}/runs/<run id>", "expect": "none", "record": <run>}`;
   - each task: `{"path": "<task path>", "expect": "none", "text": "<task text>"}`.

   The run is a `runs/run/v1` with `suite` {{suite}},
   `by` `{"program": "claude-code", "session": "<your local_ id>"}`,
   `started` and `finished` as UTC times, `scope` `full`, `dirty` from
   step 2, `versions` `{"<owner>/<name>": "<commit>"}`, `measures`
   `{"cases": <results>, "failures": <fail and error results>}`, the
   results of step 5, and `setup`
   `"Weekly scheduled task in Claude Code Desktop."`. Leave `session` out
   when you do not know it.

   When Board refuses the batch, nothing was written. Stop and report
   Board's code and hint. When the code is `board::record::invalid` and the
   hint names `task` or `runner`, the board's copy of the runs schema is
   older than the loop; say that `board -C '{{board}}' plugin enable runs`
   fixes it.
8. For each tracked task whose case has outcome `pass` in this run, close it
   with `board -C '{{board}}' tasks done --path <task>`.
9. When the suite lists `cases`, then for each tracked task whose case it
   no longer lists, add this run to its refs with
   `board -C '{{board}}' tasks ref --path <task> --add '{{suite}}/runs/<run id>'`,
   then drop it with `board -C '{{board}}' tasks drop --path <task>`. Dropped
   says the case went away; done says it was fixed. A suite that lists no
   `cases` never drops a task here; its tracked cases have results from
   step 5.
10. Leave every other tracked task open, including one whose case was
    `skipped` or has no result in this run. When `tasks done` or
    `tasks drop` refuses, leave the task as it is; the next run tries again.
    When `tasks ref` refuses, such as for an older `tasks/task/v2` task,
    do not drop the task; leave it open, and name it in the last line.
11. When `git -C '{{board}}' remote` prints a remote, run
    `board -C '{{board}}' sync`. When it fails, the run and the tasks stay
    committed in the board, and the next sync pushes them.
12. Delete `<folder>`, and end with one line: the run's path, how many cases failed, and how many
    tasks were added, closed, dropped and left open without a verdict.
