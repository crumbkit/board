---
name: handoff
description: 'Hand work off so nothing lives only in a session, and keep typed handoff, research, retro and role-state records. Use it when a session finishes, stops, nears a limit or is asked to hand off.'
---

# handoff

## Steps

### A worker hands off

Hand off now, before any other work, so nothing lives only in this session. 1. Commit and push every branch in each checkout you or your agents used, unfinished work included as a draft pull request or a branch named `wip-<topic>`. Then `git status --short` and `git log @{u}..` must print nothing in each checkout; name in your record anything you could not push, and why. 2. Record state in the board that owns the work: plans, decisions, questions, reviews and runs as their own records, and the status and next step in the change record, or in the task when there is no change. Where `board plugin list` shows handoff enabled, write the handoff record with `board call handoff.write`, naming with `--supersedes` each current record you read that it replaces. 3. Send the lead one line that names a board path and the command that resumes it, and nothing else: `handoff: <board path> — resume: <command>`. State belongs in the board, never in the line. When no lead exists, such as a session that works alone, give the line to the person who started the session. 4. End your last message with the line `READY TO ARCHIVE`. A worker that waits on the owner hands off first and says in its board record what it waits on.

### The lead collects

Keep one lead handoff record that describes the state now: each worker's one-line handoff, what waits on the owner, what lands next, and the standing instructions a new lead needs. Where `board plugin list` shows handoff enabled, read every current lead handoff with `board call handoff.list --subject /projects/lead --kind handoff --role lead`, then write it with `board call handoff.write --kind handoff --subject /projects/lead --role lead`, naming each one you read with `--supersedes`. Rewrite the whole record each time a worker reports, a pull request lands or the owner decides something; never append a dated update. Keep it within 8,000 bytes: what landed stays in git history and in the change, pull request and decision records, and the record keeps only what a new lead acts on. Before you accept a worker's handoff, check that `git ls-remote origin <branch>` returns the head its record states for each branch it names, and send back a worker whose check fails. End the record with one line that a new lead can be given to take over.

## Records

A handoff, a research report, a retro or a role's state is a Markdown file
whose frontmatter is a `handoff/doc/v2` record about one record, its
subject. Several handoffs for one subject and role may be `current` at
once, as when two sessions hand off at the same time. Read every current
one before you write, then name each with `--supersedes`, so your record
replaces exactly what you read. Never put a credential in one.

The `board call handoff.*` commands work only in a board whose `board
plugin list` shows `handoff` enabled. Elsewhere they are refused with
`board::plugin::not_enabled`; record state there as the steps above
say, without a handoff record. Enabling the plugin is the owner's step, so
never run `board plugin enable handoff` yourself.

### Read every current one

- `board call handoff.list --subject /projects/lead --kind handoff --role lead`
  lists every current lead handoff about the subject, in the board and its
  mounts. `--all` adds the superseded ones. Read each with `board get
  <path>`.
- `board call handoff.show --subject /projects/lead --role lead` prints the
  newest with its body and lists the others in `also_current`; read those
  too. Leave out `--role` for the record with no role; when none is
  current, the refusal's hint names the roles that hold one. Add `--kind
  role-state`, `research` or `retro` for another kind.
- A path in `unreadable` is a handoff file Board cannot read, here or in a
  mounted board. It may be one of the current ones, so open the file, and
  run `board check <path>` to see what to fix.
- Where two handoffs disagree, read the change, task or question they name
  and believe that record over either handoff.
- A superseded record's `superseded_by` names every record that replaced
  it.

### Write one

Write with `board call handoff.write` only where `board plugin list` shows
`handoff` enabled; otherwise record state as the steps above say.

```bash
board call handoff.write --kind handoff --subject /projects/lead --role lead \
  --title 'Lead handoff: signing and the release' \
  --supersedes <path you read> --supersedes <another path you read> \
  --body="$(cat handoff.md)"
```

- The write fills `$type`, `by`, `written` and `status: current`, and prints
  the path it wrote, such as
  `/handoffs/projects/lead/20261125T004748Z-lead-handoff-signing-and-the-release.md`.
  The record goes in your board under `/handoffs`, even when its subject is
  in a mounted board.
- `--subject` is any record or folder Board can resolve: a project, a
  change, a task, `/` for the whole board, a mount point such as
  `/repos/notes`, or a record in a mounted board.
- `--supersedes` marks each record you name superseded, and only those.
  Name every current record you read, your own previous one included, and
  none you did not read: a record another session wrote meanwhile stays
  current for the next reader. A record that is already superseded may be
  named too. Leave out a record whose path is under a mount: a write that
  names one is refused and writes nothing. It is superseded by a write run
  in its own board.
- `by` is the session `BOARD_SESSION` or Claude Code names. Pass `--session
  local_<id>`, `--program`, `--person` or `--agent` to name the writer.
- A role-state record needs `--role`, one of `lead`, `orchestrator`,
  `asker`, `assistant` and `worker`.
- Start the body with its first heading or line. A body that opens with a
  `---` line is refused.

### Codes that need judgement

A refusal's message names its next step. These need more:

- `handoff::write::over_budget`, in the output's `warnings`: rewrite the
  handoff as current state within 8,000 bytes, and leave dated history to
  git.
- `board::put::stale`, in a refusal's `fields.code`: another session changed
  a record you named before your write committed, and nothing was written.
  Run the same write again; it reads the records afresh.
