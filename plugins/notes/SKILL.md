---
name: notes
description: 'Appends to today''s daily note or a topic''s note in a notes repo, and reads a day''s daily note. Use it when the person asks you to note something down or asks what their daily note says.'
---

# notes

Write down what the person asks you to note, in their own notes, and read
their daily note back.

## Steps

1. Run the calls from the repository you are working in. Board passes the
   plugin that directory, and the plugin reads its git remote to pick the
   notes repo that covers that work.
2. Run `board -C <board> notes daily`. It syncs the notes repo with its
   remote and prints today's daily note. Add `--repo <path>` to name a notes
   repo, such as `/repos/notes-personal`, or `/` for the board's own. Add
   `--date YYYY-MM-DD` for another day. `text` is null when the note does not
   exist yet or is private. Never try to read a private note another way.
3. To note something, run `board -C <board> notes add --text '<text>'`.
   It appends the text under a `## HH:MM` heading to today's daily note. Add
   `--topic '<title>'` to append to that topic's note instead, which it starts
   with the title as its heading when there is none. Write the text as the
   person would: plain Markdown, no heading of your own.
4. Read the output:
   - `candidates` is null when one notes repo took the note. Otherwise no
     single repo covers your remote, and the note went to a new file in the
     personal repo's `inbox/`; `candidates` lists the repos that cover it.
     Tell the person.
   - `parked` is null when the text went into the note. Otherwise the note
     could not be written safely, for the reason the Board code names, and
     the text went to the `.agent.md` file beside it, at `path`. Tell the
     person, so they can move it into the note.
   - `commit` is null when the note was written but not committed. Tell the
     person.
   - `conflicts` lists the `board/conflict/v1` records that name the note
     written, from the sync that pushed it after the write. When it is not
     empty, a sync kept one side's text of the note
     where both changed the same lines, so your text may be missing from the
     note: read the record, and tell the person.
   - `unpushed` is null when the commit reached the repo's remote.
     `notes::repo::not_synced` means the note is in the board's own tree,
     which `board sync` pushes with the rest of the board. Any other code
     means the text is committed in this machine's clone only and the push
     failed; Reflect's desktop app or the next call pushes it. Do not call
     again to retry, because the text is already written. Tell the person
     the code.
5. Fix what it refuses; each refusal's message says what happened and what
   to do. Tell the person about any refusal you cannot fix. When no single
   notes repo covers your remote (`notes::repo::no_personal` or
   `notes::repo::ambiguous`), ask the person which repo to use and pass
   `--repo`; never guess one.
