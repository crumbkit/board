---
name: ask
description: Give the owner a short status update, then ask the questions that unblock the most work and record the answers. Use it for /ask, /ask yours, "ask qs", or when work waits on the owner.
---

# Ask

The owner runs `/ask` when they have a few minutes to unblock work. Give
them a status update they can read in under a minute, then ask the
questions that unblock the most work first. Every question and answer is a
record in a board, so a question another session raised is never lost and
never asked twice.

When the board of the current folder holds a record at
`/skills/ask/local.md`, read it with `board get /skills/ask/local.md`
before step 1. Follow it as additions to these steps.

Your session's `local_` id is the value of this shell expression:
`${BOARD_SESSION:-${CLAUDE_CODE_HOST_SESSION_ID:-local_$CLAUDE_CODE_SESSION_ID}}`.
Board records a question's asker by the same id.

## Your own questions: `/ask yours`

`/ask yours` asks the owner only the questions this session filed or
joined. A lead reads "ask qs" as plain `/ask`. Any other session reads
"ask", "ask qs" and "ask your qs" as `/ask yours`, and runs it without first
asking whether it may.

It runs the steps below with these changes:

- In Gather it skips steps 2, 4 and 6. It does step 5 first: it files each
  question this session holds that no board records yet, including any it
  remembers filing with `--agent` alone, which recorded no session.
- For step 3 it lists, on each board it filed on,
  `board -C <board> --json call plans.open --by <your local_ id>` from the
  local copy and reads what it needs, then it runs the Sync step on each of
  those boards. It adds the same `--by` to the `plans.open` in the sync
  command.
- It asks its timed questions first, as the Timed questions step says.
  It runs the Batch step on the questions that step lists, before it asks
  any other block.
- It owns every answer, so it sends no relays in step 5 of Record and act.
- After each block it runs the Sync step, so a question that another
  session or another machine already got answered drops out. When
  `plans.answer` reports the question already answered, it tells the owner
  which answer stands.
- When it finds none of its questions, it says so and stops.

## Sync

The owner may answer questions on more than one machine, and each machine
keeps its own clone of each board. A clone that has not synced lacks the
answers given elsewhere, and the answers given here stay here until
something sends them. So /ask syncs each board it reads at three points:
after step 3 of Gather lists and reads the open questions from the local
copy, after each block it asks (the batch counts as a block), and once more
before the waiting line.

Sync every board in one shell command, so the boards sync at the same
time. Right after a board's sync ends or fails, the command lists that
board's open questions again, so asking is the next step. Each board writes
its result to its own file, and the files are printed after the last sync
ends, so each board's result stays in one piece:

```bash
d=$(mktemp -d); i=0
for b in <board> <board>; do
  i=$((i+1))
  ( out=$(board -C "$b" sync 2>&1); s=$?
    open=$(board -C "$b" --json call plans.open 2>&1)
    printf '== %s (exit %s)\n%s\n-- open questions\n%s\n' "$b" "$s" "$out" "$open" > "$d/$i" ) &
done; wait; cat "$d"/*; rm -r "$d"
```

Board stops a sync that has run for 60 seconds, counting any wait for
another sync of the same board and every fetch and push, and the sync then
fails with the code `board::sync::timeout`. Pass no other time limit.

After a block, the sync sends the block's answers and fetches the answers
given elsewhere in one step, and the command lists the open questions
again. Drop each question that is now answered.

When a board's sync fails, still ask. Tell the owner in one line which
board did not sync, the reason Board printed, and that a question may
already be answered on another machine, for example "The notes board did
not sync (timed out); a question below may already be answered on another
machine." Name the board by its folder's name, even when you read only one
board, because "the board" does not tell the owner which one. When the
failed sync came after a block, add that their answers are recorded on this
machine and that the next sync sends them.

After a board's first timeout in a run, sync that board no more until the
sync before the waiting line, which tries it once more. A board whose
remote hangs then costs at most 60 seconds before the questions and 60
seconds at the end. A board whose sync fails with `board::sync::no_remote`
has nowhere to sync, so skip it for the rest of the run and say nothing
about it. A board that failed for another reason is synced again after
the next block.

When a sync's output names a record under `/conflicts/` for an answer, two
machines answered the same question. The merge kept the remote's answer, so
tell the owner which answer stands.

## 1. Gather

Do this before you write anything to the owner.

1. Read the known boards from the `boards` list of Board's config file,
   `~/.config/board/config.json`, or `board/config.json` under
   `$XDG_CONFIG_HOME` when that is set. When the list is missing or empty,
   use the board of the current folder; with no board there either, ask
   the owner which board to read.
2. Clear the dead questions first. List the archived sessions with
   whatever your harness offers for listing sessions, and for each board
   run
   `echo '{"archived": [<their local_ ids>], "apply": true}' | board -C <board> call plans.sweep`.
   It withdraws, with a reason, each question whose change or task is done
   or dropped while no other session asked it, whose asking sessions are
   all archived, or whose words the owner already answered about everything
   it concerns. For each question it withdrew as `answered`, send the
   answer it names to the question's asker and to each `also_asked` session
   that is still live. Say in the status update how many it withdrew of
   each kind.
3. For each board, list its open questions from the local copy:
   `board -C <board> --json call plans.open`. They come in digest order:
   grouped by project, a project with a question that is needed by a time
   or blocks active work (`critical`) first, and within a project the
   critical ones first, those with `needed_by` nearest time first, then
   each oldest first. Also list the changes still in flight (step 4), and read
   what you need to explain them, such as a question's refs or a change's
   brief. None of this needs a fetch. Then run the Sync step on every
   board. Its command prints each board's open questions again; drop each
   question that is now answered, and read more only for a question that
   was not in the first list.
4. For each board, list the changes still in flight:
   `board -C <board> --json call workflow.list`. A change whose `actor` is
   `owner` counts as a question;
   `board -C <board> call workflow.brief --change <change>`
   says what the owner decides.
5. Add the questions this session holds that no board records yet. File
   each with `board -C <board> call plans.ask`, as the plans skill
   describes; `board call plans.ask --help` lists its inputs. When it
   returns `answered`, use that answer instead of asking. When that outcome has no `answer`, its
   `line` gives several answers; use each only for what it is about. When
   it returns `merged`, ask the question it names. That question may leave
   out some of the `--refs` you gave, so run the same `plans.ask` again once
   it is answered. Every agent whose question was merged does the same.
6. Leave out any question that another live session is already asking the
   owner. The question's `by` field and your harness's list of live
   sessions tell you. Name that session in the status update instead, so
   the owner's answers to the two sessions do not conflict.

## 2. Rank

Keep the order `plans.open` gives. The timed questions stay first, as the
Timed questions step says, and this step orders the rest. Put a change that
waits at an owner step before the questions of its project, as a critical
question. When this
session keeps a queue, such as a plan file, a question on its critical path
may move ahead of its project's other critical questions. Break ties among
these changes in this order:

1. A change already built or reviewed.
2. A plan sign-off.
3. A design choice.
4. Everything else.

Drop questions you can answer yourself from the code, the board or a
sensible default.

## 3. Status update

Write at most eight lines, in plain declarative sentences:

- what landed since the owner last asked, with links to the pull requests;
- what is running now;
- what is blocked, and on whom;
- the one item, if any, that waits on another session's question to the
  owner.

Leave out history, review rounds and bookkeeping.

## Timed questions

A timed question is one that `plans.open` lists with `needed_by`: the UTC
time of a real event after which the answer no longer helps, such as a
sign-in that expires and stops a backup. `plans.open` marks it `critical`
and gives `passed`, which is true once that time has gone by.

Ask every timed question first, before the batch and before every other
question, whatever its project. Ask them nearest time first, in blocks of
up to four as step 4 says, and record each block's answers as step 5 says
before the next block.

In each timed question, give its `needed_by` time in UTC and what happens
then. When its `passed` is true, say that its time has passed, for example
"This was needed by 2027-03-31T23:00:00Z, which has passed." Ask it anyway:
only an answer or a withdrawal takes it off the list.

## Batch

Owners take the recommended option in most answers, so after the timed
questions and before the blocks of step 4, put every question that blocks
nothing to the owner as one batch question. The owner accepts the
recommendation on all of them at once, or pulls some out to answer
separately.

A question goes in the batch only when all of these hold:

1. Its `critical` is false and its `blocked_work` is empty, so no change or
   open task waits on it. A change that waits at an owner step counts as
   critical and never enters. A timed question is critical too, so it
   never enters the batch.
2. Its `recommendation` names one of its options. An understanding check
   carries none, so it never enters.
3. Its question, options and refs concern none of these topics:
   - security: sign-in, permissions, signing or secrets;
   - stored data: a data sign-off, or a plan that stores data;
   - spending money;
   - publishing: a release, a public page, text sent outside the board, or
     sharing with other people;
   - UI sign-off: a mockup.

   When you are unsure whether a question concerns one of these topics,
   leave it out.
4. It is in the ranked list, so Gather and Rank kept it.

This command lists the questions that meet conditions 1 and 2, so every run
reads "blocks nothing" the same way. It needs `jq`. Run it on each board;
with `/ask yours` add the same `--by` as step 3 of Gather. Then judge
condition 3 for each question it prints.

```bash
board -C <board> --json call plans.open | jq -c '.data.output.questions[] | select((.critical | not) and ((.blocked_work // "") | length == 0) and (.recommendation as $r | $r != null and ([.options[].id] | index($r)) != null)) | {path, question, recommendation, options}'
```

Put the batch in one call of your harness's question tool, after the timed
questions and before any other block of step 4:

- The question reads "Accept the recommendation on these N questions that
  block nothing?", with N the number of questions in it. Below the title,
  give one numbered line per question, in the ranked order: the question's
  record path, a few words naming what it asks, and the words of its
  recommended option.
- The options are "Accept all (Recommended)", "Accept all but some: type
  their numbers" and "Ask each one by one".
- The batch holds at most 10 lines. When more questions qualify, record the
  first batch, then put the rest in a second batch.
- When no question qualifies, skip the batch. When one question qualifies,
  ask it in step 4 as usual.

Act on the owner's reply:

- "Accept all": record each question in the batch with its recommendation,
  as step 5 says.
- "Accept all but" some numbers: record every other question in the batch
  with its recommendation, and ask the numbered ones in step 4 after the
  batch, in their ranked order among the remaining questions. Ask each of
  them even when it blocks nothing.
- "Ask each one by one": every question in the batch goes back to step 4 in
  its ranked order.
- A reply whose numbers are unclear: ask again, and do not guess which
  questions the owner meant.

Every question left out of the batch is asked in step 4.

## 4. Ask

After the Batch step, ask the remaining questions in blocks. Each call of your harness's question
tool carries up to four questions, in the ranked order, each with a
recommended answer. Record every answer in the block, then ask the next
block. Never list the questions in prose first. Keep each question short:
two or three sentences of context at most, then the options. Each question
stands on its own. Name the change or record it is about, and say what its
answer unblocks. Put your recommended option first and mark it
"(Recommended)". A question that tests the owner's understanding of a plan
carries no recommendation.

When the owner answers "Explain" or anything unclear, explain in plain
words and ask that question again. Do not guess what they meant.

## 5. Record and act

1. Record each answer with
   `board -C <board> call plans.answer --path <question> --option <id> --words "<the owner's words>" --person '<the owner>'`,
   run on the board that holds the question. Record each question the owner
   accepted in the batch on its own, with `--option <its recommendation>`
   and `--words "Accepted the recommendation in the /ask batch: <the owner's words>"`,
   and relay it in item 3 like any other answer. When a `plans.answer` call
   fails partway through the batch, tell the owner which answers were
   recorded, run `plans.open` again and record the rest. When it reports
   the question already answered, tell the owner which answer stands. After
   the block's answers are recorded, run the Sync step, which sends them,
   fetches the answers given elsewhere and lists the open questions again,
   and drop each question that is now answered.
2. When the answer settles a change's owner step, move the change on with
   the `workflow next` command that its brief ends with, and add
   `--link answer=<answer path>`. When it settles anything else about a
   change, add `--stay` as well.
3. Send each answer that another session owns to that session, and to each
   session in the question's `also_asked`, quoting the owner's words, with
   whatever your harness offers for messaging sessions.
4. Act on each answer that this session owns.
5. Keep asking, block by block, with the questions that block work first,
   until you have asked every question you gathered or the owner stops
   answering. Run the Sync step once more, then end with the waiting line.
   For a board whose plans plugin's Claude Code mod puts a "Board waiting
   line" in your context, use the newest one. When there is none, or you
   filed or closed a question or recorded an answer after it arrived, run
   `board -C <board> call plans.waiting` once, after the last answer, and
   use its `line`. Do this for each board you recorded an answer on.
