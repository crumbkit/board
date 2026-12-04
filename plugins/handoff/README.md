# handoff

A Board plugin that keeps handoffs, research reports, retros and role state
as typed Markdown records, so a reader can tell which one is current. Its
skill, `handoff` in `skills/handoff/`, says how an agent uses them. The
steps of a handoff are the skill's workflow, `skills/handoff/workflow.json`,
which a board replaces with its own at `/flows/skills/handoff`; the
`workflow` plugin's mod adds them to a session when the skill loads, and
`board workflow for-skill --skill handoff` prints them
(plugins/workflow/README.md). Its Claude Code mod, in `claude-code/`, tells
a session to hand off when its context or the account's usage nears a
limit.

`board skills install` refuses every skill while a folder or symlink named
`handoff` that is not Board's is in the skills directory, and `board
upgrade check` names it. Remove or rename such a folder, or move it aside
with `board skills install --force`. Install removes a `handoff-records`
folder an earlier Board wrote.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable handoff

This writes the schema it ships to `.board/types/handoff/`.

Enabling the plugin is the owner's step. A session never runs it; until
the owner has enabled the plugin in a board, a session there records its
state as the handoff workflow says, without a handoff record.

## Records

A `handoff/doc/v1` record is the frontmatter of a Markdown file. Its body
is what the session wrote:

```markdown
---
$type: "handoff/doc/v1"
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
- `subject` is the project, change or task the record concerns.
- `role` is `lead`, `orchestrator`, `asker`, `assistant` or `worker`. Role
  state needs one; a handoff may have one.
- `by` is who wrote it, the actor shape every Board record uses.
- `status` is `current` or `superseded`. A superseded record names the
  record that replaced it in `superseded_by`.

The plugin writes the fields in the order above, leaving out `role` and
`superseded_by` when they are empty.

A record goes in a folder beside its subject: `handoffs/`, `research/`,
`retros/` or `roles/<role>/`. A subject that is a file, such as
`/tasks/fix.md`, gets the folder `/tasks/fix/`. The record names the
subject as given, so it references the task, and `write`, `adopt`, `show`
and `list` group `/tasks/fix.md` and `/tasks/fix` as one subject. `adopt`
names the task file when a file in `/tasks/fix/` has one beside its folder. The file is named
`<UTC time>-<slug>.md`, such as `20261125T004748Z-lead-handoff.md`.

## Capabilities

| Capability | What it does |
| --- | --- |
| `write` | Writes a record as current, filling `$type`, `by`, `written` and `status`, and prints its path. A handoff or role state marks the current record with the same kind, subject and role superseded in the same commit; `--supersedes <path>` marks another. |
| `show` | Prints the current record of a kind, `handoff` by default, for a subject and optionally a role, with its body. |
| `list` | Lists the current records by subject, kind and role, newest first; `--all` adds the superseded ones. |
| `adopt` | Gives plain Markdown files the frontmatter where they lie, one commit per file, keeping each body byte for byte below any fields it carries. `--dry-run` prints what it would write, with notes for the owner to check. |

`write` takes the body with `--body <text>` or `--body=<text>`, or as
`{"body": "..."}` on stdin with `--stdin`. A body that starts with frontmatter gives
the `title`, `kind`, `subject` and `role` no flag gives. Its other fields
move into the body, as written, in a fenced `yaml` block under the new
frontmatter, with the warning `handoff::frontmatter::carried`. The
writer is the session `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID`
names, or what `--session`, `--program`, `--person` and `--agent` name. With
none, `by` names an unknown agent and the write warns
`handoff::write::no_author`.

A handoff over 8,000 bytes is written with the warning
`handoff::write::over_budget`, which names
`/rules/handoff/lead-handoff-budget`.

## Lifecycle

`write` creates a record as current. A later write for the same kind,
subject and role, or `--supersedes`, marks it superseded. `adopt` gives an
existing file the frontmatter as current or as superseded. Nothing the
plugin does deletes a record; git keeps every version.

The new record and each superseded mark are one put, so a crash before the
commit leaves both unchanged and the write can run again. A put whose
superseded record changed before it committed, as when another session
wrote for the same subject at once, is refused as stale, and the write
reads the board again and tries again, up to 10 times. Two first writes for
one subject and role find no current record, so both commit as current;
after its put, each write reads the board again and marks every current
record of the group but the newest, by `written` and then by path,
superseded by it. The write that commits last sees every record, so the
group ends with one current record, and every version stays in history.
A write that crashes between its two puts can leave two current records
until the next write for that subject and role, which supersedes both.
An adopt over many files writes one commit per file, the current one of
each group first, and after each handoff or role state runs the same
settling a write runs, so an adopt and a write at once leave one current
record. A crash leaves some files typed; running adopt again skips files
that already have typed frontmatter.

## Refusals

| Code | Cause |
| --- | --- |
| `handoff::write::incomplete` | No kind, subject or title; the hint gives the smallest valid write. |
| `handoff::write::no_role` | Role state with no role. |
| `handoff::write::subject_relative` | A subject that is not an absolute logical path. |
| `handoff::write::raced` | Other writes changed the records this write meant to replace 10 times before it committed, and nothing was written; the hint says to run the same write again. |
| `handoff::adopt::raced` | Another write changed a file or record this adopt meant to write before its put committed, and that put wrote nothing; the hint says to run the same adopt again, which skips the files already typed. |
| `handoff::supersedes::not_a_record` | `--supersedes` names no `handoff/doc/v1` record. |
| `handoff::supersedes::not_current` | `--supersedes` names a record already superseded. |
| `handoff::show::none` | No current record matches `show`. |
| `handoff::record::not_plain` | A record to supersede has no single `status:` line. |
| `handoff::frontmatter::unreadable` | A body or file opens with frontmatter that is not YAML. |
| `handoff::path::not_found` | A path to read names nothing in the board. |
| `handoff::path::not_a_file` | A path to read is a directory or a mount. |
| `handoff::path::not_text` | A file to read is not UTF-8 text. |
| `handoff::board::refused` | Board refused a query, read or put the plugin made; its fields carry Board's refusal. |
| `handoff::call::unknown_capability` | A call names a capability the plugin does not offer. |

`adopt` reports a file it cannot read, or will not type, as skipped in its
output rather than refusing the call.

## Warnings

A warning is printed after the call, and the call still writes.

| Code | Cause |
| --- | --- |
| `handoff::write::no_author` | Nothing names the writer, so `by` records an unknown agent. |
| `handoff::write::over_budget` | A handoff holds more than the 8,000 bytes that `/rules/handoff/lead-handoff-budget` allows. |
| `handoff::write::not_current` | Another write for the same subject and role committed a newer record at the same time, which was the newest when this write settled; this record is marked superseded by it, and the hint names the `show` that reads the current one. |
| `handoff::settle::unsettled` | All 10 puts that would leave one current record were refused because other writes kept changing the group, so more than one may be current; the hint names the `list` that shows them. |
| `handoff::frontmatter::carried` | Frontmatter fields the type has no place for moved into the body. |
| `handoff::adopt::skipped` | A file is not Markdown, already typed, or its kind or subject is unknown; its `why` says which. |
| `handoff::adopt::undated` | A file names no date, so adopt dates it by the call. |
| `handoff::show::several_current` | More than one current record matches `show`; it prints the newest and lists the rest in `also_current`. |
