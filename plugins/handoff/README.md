# handoff

A Board plugin that keeps handoffs, research reports, retros and role state
as typed Markdown records, each about one record and each current or
superseded. Its skill, `handoff` in `skills/handoff/`, says how an agent
uses them and lists the steps of a handoff. Its Claude Code mod, in
`claude-code/`, tells a session to hand off when its context or the
account's seven-day usage nears a limit. It takes the account's figure from
`claude /usage`, and when that cannot be read it says the figure is unknown
and asks for no handoff. Each figure it reports names the account's email
and plan, which `claude auth status` prints before and after `claude /usage`;
when the account changes between the two, the figure is unknown. It writes
the email and plan into its prompt, its log lines and `trigger.json`, and
never reads a credential.

The plugin is starlark code: `main.star` runs each capability, and
`plugin.json` is its manifest (docs/plugins/starlark.md). A board
customises it with `board plugin copy --name handoff`, and runs the copy
with `board plugin run --name handoff --capability <capability>`; `board
call` and the mod run the built-in code.

`board skills install` refuses every skill while a folder or symlink named
`handoff` that is not Board's is in the skills directory. Remove or rename such a folder, or move it aside
with `board skills install --force`. Install removes a `handoff-records`
folder an earlier Board wrote.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable handoff

This writes the schema it ships to `.board/types/handoff/`.

Enabling the plugin is the owner's step. A session never runs it; until
the owner has enabled the plugin in a board, a session there records its
state as the handoff skill's steps say, without a handoff record.

## Records

A `handoff/doc/v2` record is the frontmatter of a Markdown file. Its body
is what the session wrote:

```markdown
---
$type: "handoff/doc/v2"
title: "Lead handoff: signing and the release"
kind: "handoff"
subject: "/projects/lead"
role: "lead"
by: {"session":"local_ab12"}
written: "2026-11-25T00:47:48Z"
status: "current"
---
# Lead handoff
...
```

- `kind` is `handoff`, `research`, `retro` or `role-state`.
- `subject` is the record it concerns, from the root of the board that
  holds the handoff: a project, a change, a task, a folder, the board's
  root `/`, a mount point such as `/repos/notes`, or a record in a mounted
  board. `/projects/lead.md` and `/projects/lead` are one subject, whether
  or not a folder is beside the file, and `write` stores the spelling that
  has a file, or else the folder's.
- `role` is `lead`, `orchestrator`, `asker`, `assistant` or `worker`. Role
  state needs one; a handoff may have one.
- `by` is who wrote it, the actor shape every Board record uses.
- `status` is `current` or `superseded`. A superseded record lists every
  record that superseded it in `superseded_by`.

The plugin writes the fields in the order above, one per line as
`key: <JSON>`, leaving out `role` and `superseded_by` when they are empty.

A record is stored in the writer's board, whatever board holds its subject,
at `/handoffs<subject>/<UTC time>-<slug>.md`; a subject that is a file
gives its path without its extension. A handoff about `/projects/lead.md`
goes to `/handoffs/projects/lead/20261125T004748Z-lead-handoff.md`, and
one about a record in the board mounted at `/repos/notes` goes under
`/handoffs/repos/notes/`. Nothing is written inside a mount. When the path
is taken, the name gets `-2`, `-3` and so on.

## Capabilities

| Capability | What it does |
| --- | --- |
| `write` | Writes a record as current, filling `$type`, `by`, `written` and `status`, and prints its path. Each record `--supersedes` names, given once or several times, is marked superseded by it in the same commit; nothing else changes. |
| `show` | Prints the newest current record of a kind, `handoff` by default, for a subject and optionally a role, with its body, and lists every other current one in `also_current`. It names invalid records in `unreadable`, as `list` does. |
| `list` | Lists the current records by subject, kind and role, newest first, in the board and its mounts; `--subject` gives every record whose `subject` resolves to that record, wherever it is stored, and `--all` adds the superseded ones. |

`list` and `show` give every path as one that works in this board, so a
handoff that the board mounted at `/repos/notes` holds about its own `/` has
the subject `/repos/notes`. A `handoff/doc/v2` file that fails its schema,
here or in a mounted board, is left out of the records and named in
`unreadable` with Board's code, whatever subject, kind or role was asked
for; `board check <path>` says what is wrong with it. A subject that was
deleted, or that is in a mount Board cannot read on this machine, still
finds the handoffs that name it.

`write` takes the body with `--body <text>` or `--body=<text>`, or as
`{"body": "..."}` on stdin with `--stdin`. A body that opens with a `---`
line is refused, since the plugin writes the frontmatter. The writer is
what `--session`, `--program`, `--person` and `--agent` name, or the
session `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID` names, else
`local_` and Claude Code's `CLAUDE_CODE_SESSION_ID`. With none,
`by` names an unknown agent and the output's `warnings` hold
`handoff::write::no_author`.

A handoff over 8,000 bytes is written, and `warnings` hold
`handoff::write::over_budget`, which names
`/rules/handoff/lead-handoff-budget`.

## Lifecycle

`write` creates a record as current. A later write that names it with
`--supersedes` marks it superseded and adds its own path to
`superseded_by`. A superseded record may be named again: when two sessions
read the same handoff and both write, each names it, and it lists both
successors. Nothing is superseded without being named, so several current
records for one subject, kind and role are normal, and the next reader
reads each. Nothing the plugin does deletes a record; git keeps every
version.

The new record and each superseded mark are one put that expects each named
record as it was read and nothing at the new path. When another writer
changed one of them first, the put is refused as stale and nothing is
written; run the same write again, which reads the records afresh. A put
writes in one board, so a write that names a record a mounted board holds is
refused with `board::put::invalid`, whose `refusals` name
`board::put::through_mount`, and nothing is written. Supersede such a record
with a write run in its own board.

## Refusals

| Code | Cause |
| --- | --- |
| `handoff::write::incomplete` | No kind, subject or title; the hint gives the smallest valid write. |
| `handoff::write::no_role` | Role state with no role. |
| `handoff::write::body_frontmatter` | A body that opens with a `---` line. |
| `handoff::supersedes::not_a_record` | `--supersedes` names no `handoff/doc/v2` record. |
| `handoff::show::none` | No current record matches `show`; its hint names the `list` that shows every record, or the roles that hold one. Its message names each invalid file that says it is a current one about the subject, and `fields.unreadable` every invalid one. |
| `handoff::board::refused` | Board refused a read or the put; `fields.code` carries Board's code, such as `board::path::not_found` for a subject it cannot resolve, `board::plugin::protected` for one in `.board/`, `/effects/` or `/orders/`, which plugin code may not read, or `board::put::stale`, whose hint says to run the write again. |
