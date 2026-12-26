# The plans mod for Claude Code

This file holds detail for docs/plugins.md. It says what the Claude Code mod
in `plugins/plans/claude-code/` shows the owner and what it writes.
`plugins/plans/README.md` says how to load it.

Agent sessions file the questions they need the owner to answer as
`plans/question/v3` records. The mod puts those questions in front of the
owner in any session, so no session has to relay them.

## Where it reads

The mod runs `board --personal`, because the owner's questions live in the
personal board. Its `board` option names another board's directory instead.
That board needs the plans plugin enabled, since the mod reads questions
through `plans.open`. When the call fails, the debug log gives the code.

## Open questions

At session start the mod runs `plans.open --limit 100` and `plans.waiting`;
[claude-code/band.md](claude-code/band.md) describes their button. Then:

- Each tick runs `plans.waiting` if the band was drawn since.
- A draw runs it when that read is a minute old.
- `plans.open` runs for a pane whose list is a minute old, a changed count, an answer, or every read without `plans.waiting`.

A tick, a band draw or a prompt runs `board` only when the board's stamp changed since
the last good read. `hooks/stamp.ts` reads it from files: HEAD's commit and
the index's size and mtime, in the Git directory a worktree's `.git` names.
An unstaged edit shows with the next commit.

An undrawn session reads Board once, except a T3 thread, where a prompt may
read it too, as the next section says. [claude-code/band.md](claude-code/band.md)
says how the button shows a failed read. The band is drawn on the terminal and
the desktop app only.

The button opens the `questions` pane. It lists each question with the name of
the first record its `refs` name, or of its project folder when it has none, its
age and what it blocks, shown as the last path segment of `blocks` or as
`blocked_work`, and each option as a button; the recommended option is
drawn as the primary one. Where the surface draws a text field, which mobile
does not, the owner may answer in words instead. Pressing an option records
that option's `id` as `choice` and its text as `words`. Words typed in the
field record the words verbatim and no `choice`, unless the question has an
option whose id is `none`; then they record `choice` `none`.

The mod records the answer with `board --json call plans.answer`, passing
each input as a `--name=value` flag, so words that start with `-` stay the
value. When `plans.answer` refuses, it writes nothing and the toast gives its
code.

The call may run for 15 seconds, since `plans.answer` may take board's lock
twice, to refresh the plugin's schemas and to write the answer, and each take
waits up to 5 seconds; other `board` runs stop after 5.
When the call times out or ends without Board's failure report, the answer
may have been written. The toast says so, nothing is sent, and the question
stays listed until `plans.open` stops listing it.

The answer carries `written_by: "plans/pane-answer"`, and `given_as`
`option` for a pressed option or `words` for typed words. In the desktop app the
mod also passes `--session` with this session's id from
`CLAUDE_CODE_HOST_SESSION_ID`, so the answer's `by` is
`{"session": <local_ id>}`. Elsewhere no
`local_` id names the session, so `by` is left out.

The answer is recorded in Board whether or not the asking session hears of
it. After the write, the mod sends the asking session, and each session in
`also_asked`, the question, the choice, the words and the answer's path, with
`$.session.send({ to })`, each `local_` id as a string.
The send is best effort. `{ sessionId }` is not used, because a headless probe
on 2.1.308 showed it refuses a live session's `local_` id; the string form,
untested in the desktop app, was refused there too. When
the send to the asking session is refused, the toast says the answer is
recorded in Board and the message was not delivered. When a person asked
without a session, the toast says so and names any `also_asked` session
sent the answer.

## The waiting line

When the sentence in `plans.waiting`'s `line` has changed, the mod adds it
beside the next prompt, where the model reads it and the owner does not see
it. A session can then repeat the line and need not run `plans.waiting`:

```
The Board waiting line is now:
57 questions are waiting for you, 9 of them blocking work. Run /ask to answer them.
```

A conversation is told each line once, and at most one line a turn. When
nothing waits any more it is told that once; a conversation that was told of
no question hears nothing. After a compaction or `/clear` the line is due
again. Nothing is added while the last read of `plans.waiting` failed.

Only a session a person reads gets the line. A session that has drawn the band
is one, and its prompts run no `board`. A T3 thread, whose
`CLAUDE_CODE_ENTRYPOINT` is `t3-code`, draws no band, so there a prompt runs
`plans.waiting` first when the last read is a minute old. That run stops after
2 seconds, and the prompt then goes through with no line. These sessions get
no line:

- A T3 thread that another agent delegated, whose `T3CODE_THREAD_ID` starts
  with `thread:delegated-task:`. Its brief may fix its last line.
- A run from a session's shell, where Claude Code sets
  `CLAUDE_CODE_CHILD_SESSION`.
- Any other `claude -p` or Agent SDK run.

## The morning report

`/yesterday` runs one `board query` for the day before the current one, from
07:00 local time to 07:00 today, and opens the `yesterday` pane. SQLite works
out the window from board's clock, daylight saving included. The pane lists,
as Markdown, the decisions made, the questions asked, the questions answered
and the runs recorded in that window, and every decision stub that still has
an empty `why`, whenever it was written. Each question asked shows
`answered` when an answer names it, and its status otherwise. The command's output row gives the
totals. The query reads at most 1000 records, and when Board cuts it there,
both the pane and the output row say so. The report quotes record fields only and calls no model.
