# handoff

A Board plugin that keeps handoffs, research reports, retros and role state
as typed Markdown records, so a reader can tell which one is current. Its
Claude Code mod, in `claude-code/`, tells a session to hand off when its
context or the account's usage nears a limit.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable handoff

This writes the schema it ships to `.board/types/handoff/`.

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

A record goes in a folder beside its subject: `handoffs/`, `research/`,
`retros/` or `roles/<role>/`. A subject that is a file, such as
`/tasks/fix.md`, gets the folder `/tasks/fix/`. The file is named
`<UTC time>-<slug>.md`, such as `20261125T004748Z-lead-handoff.md`.

## Capabilities

| Capability | What it does |
| --- | --- |
| `write` | Writes a record as current, filling `$type`, `by`, `written` and `status`, and prints its path. A handoff or role state marks the current record with the same kind, subject and role superseded in the same commit; `--supersedes <path>` marks another. |
| `show` | Prints the current record of a kind, `handoff` by default, for a subject and optionally a role, with its body. |
| `list` | Lists the current records by subject, kind and role, newest first; `--all` adds the superseded ones. |
| `adopt` | Gives plain Markdown files the frontmatter where they lie, one commit per file, keeping each body byte for byte. `--dry-run` prints what it would write. |

`write` takes the body with `--body=<text>`, or as `{"body": "..."}` on
stdin with `--stdin`. Use the `=` form, because a body that starts with
`---` is otherwise read as a flag. A body that starts with frontmatter gives
the `title`, `kind`, `subject` and `role` no flag gives, and its other
fields are dropped with the warning `handoff::frontmatter::dropped`. The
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
commit leaves both unchanged and the write can run again. When two sessions
write for one subject at once, the second commit supersedes the first, and
both stay in history. An adopt over many files writes one commit per file,
the current one of each group first, so a crash leaves some files typed;
running adopt again skips files that already have typed frontmatter.

## Refusals

| Code | Cause |
| --- | --- |
| `handoff::write::incomplete` | No kind, subject or title; the hint gives the smallest valid write. |
| `handoff::write::no_role` | Role state with no role. |
| `handoff::write::subject_relative` | A subject that is not an absolute logical path. |
| `handoff::supersedes::not_a_record` | `--supersedes` names no `handoff/doc/v1` record. |
| `handoff::supersedes::not_current` | `--supersedes` names a record already superseded. |
| `handoff::show::none` | No current record matches `show`. |
| `handoff::record::not_plain` | A record to supersede has no single `status:` line. |
| `handoff::frontmatter::unreadable` | A body or file opens with frontmatter that is not YAML. |
