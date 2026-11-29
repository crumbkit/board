---
name: handoff-records
description: 'Typed handoff, research, retro and role-state records, each current or superseded. Use it only where `board plugin list` shows handoff enabled; elsewhere the home handoff skill applies.'
---

# handoff-records

A handoff, a research report, a retro or a role's state is a Markdown file
whose frontmatter is a `handoff/doc/v1` record. It lies beside its subject,
the project, change or task it concerns. Exactly one handoff per subject and
role is `current`; the ones it replaced are `superseded` and name it in
`superseded_by`. Never put a credential in one.

The `board handoff` commands work only in a board whose `board plugin list`
shows `handoff` enabled. Elsewhere they are refused with
`board::plugin::not_enabled`; follow the home's own handoff skill there.
Enabling the plugin is the owner's step, so never run `board plugin enable
handoff` yourself.

## Read the current one

- `board handoff show --subject /projects/lead --role lead` prints the
  current lead handoff with its body. Leave out `--role` to read the record
  with no role; when none is current, `show` refuses and its hint names the
  roles that hold one. Add `--kind role-state`, `research` or `retro` for another
  kind; the default is `handoff`.
- `board handoff list` lists every current record by subject, kind and role,
  in the board and its mounts; a row's path shows which board holds it.
  Narrow it with `--subject`, `--kind` and `--role`. `--all` adds the
  superseded ones.
- A file an old resume line names, such as `/projects/lead/handoff.md`, may
  be superseded. Its frontmatter's `superseded_by` names the record to read.

## Write one

Write with `board handoff write` only where `board plugin list` shows
`handoff` enabled; otherwise record state as the home's handoff skill says.

```bash
board handoff write --kind handoff --subject /projects/lead --role lead \
  --title 'Lead handoff: signing and the release' --body="$(cat handoff.md)"
```

- The write fills `$type`, `by`, `written` and `status: current`, and prints
  the path it wrote, such as
  `/projects/lead/handoffs/20261125T004748Z-lead-handoff-signing-and-the-release.md`.
- `by` is the session `BOARD_SESSION` or Claude Code names. Pass `--session
  local_<id>`, `--program`, `--person` or `--agent` to name the writer.
- A handoff or role state marks the current record with the same kind,
  subject and role superseded, in the same commit. It supersedes only
  records in the board it is written in, never one a mounted board holds. A research report or
  retro supersedes nothing unless `--supersedes <path>` names the record it
  replaces.
- A role-state record needs `--role`, one of `lead`, `orchestrator`,
  `asker`, `assistant` and `worker`. It goes in `roles/<role>/`.
- The body may start with frontmatter. Its `title`, `kind`, `subject` and
  `role` fill what no flag gives, and any other field moves into the body,
  as written, in a fenced `yaml` block under the new frontmatter.
- A subject that is a file, such as a task's `/tasks/fix.md`, keeps its
  records in `/tasks/fix/`. The record names the subject as given, and
  `/tasks/fix.md` and `/tasks/fix` find the same records.
- Give the body as `--body <text>` or `--body=<text>`. To send it as JSON
  instead, pipe `{"body": "..."}` and add `--stdin`; the flags replace the
  fields of the same name.

## Adopt plain files

`board handoff adopt --path <file> --dry-run` prints the frontmatter each
file would gain and the records each commit would mark superseded, and
writes nothing. Run it without `--dry-run` once the owner agrees. Repeat
`--path` for several files.

- Each file keeps its body byte for byte and stays where it lies. Each
  adopted file is one commit. Frontmatter fields the type has no place for
  move into the body, as written, above the old body.
- Each file in the output has `notes` for the owner to check before the
  real run: fields moved into the body, a role that only `--role` gave to
  a file whose name names a topic, and a file with no date.
- A folder named `handoffs`, `handoff-archive`, `research`, `retros` or
  `roles/<role>` above the file gives its kind and its subject. A file named
  `handoff.md` is a handoff about its folder, and one named for a role, such
  as `orchestrator.md`, is that role's state. A file named
  `handoff-<date>.md` is a handoff too, but a name such as
  `handoff-efficiency-20261124.md` says nothing. Pass `--kind`, `--subject` and
  `--role` where the path says nothing.
- The title is the file's first `# ` heading, else its name. `written` is
  `--written`, else the file's `written`, `updated` or `date` frontmatter,
  else the last date its path names, such as `20261125T0047Z` or
  `2026-11-22-0320`, else now with a warning.
- Among the files and the records already typed, the newest handoff or role
  state per subject and role becomes current and the rest are superseded by
  it.
- A file that already has typed frontmatter is skipped, so running adopt
  again is safe.

## Codes

- `handoff::write::incomplete`: give `--kind`, `--subject` and `--title`.
- `handoff::write::no_role`: role state needs `--role`.
- `handoff::write::over_budget` (a warning): a handoff over 8,000 bytes
  breaks /rules/handoff/lead-handoff-budget. Rewrite it as current state.
- `handoff::show::none`: no current record matches; run the command its
  hint names, which adds `--role` when only records with a role are current.
- `handoff::supersedes::not_a_record` and `not_current`: name a current
  `handoff/doc/v1` record, or adopt the file first.
- `handoff::write::raced`: other writes kept changing the record this write
  replaces, and nothing was written. Run the same write again.
- `handoff::adopt::raced`: another write changed a file adopt meant to
  write. Run the same adopt again; it skips the files already typed.
- `handoff::settle::unsettled` (a warning): more than one record may still
  be current; run the `list` its hint names.
- `handoff::write::not_current` (a warning): another session wrote a newer
  record for the same subject and role at the same moment. Read the one
  current now with the `show` its hint names.
- `handoff::frontmatter::carried` (a warning): fields moved into the body.
- `handoff::adopt::skipped` (a warning): the file is not Markdown, already
  typed, or its kind or subject is unknown; the `why` says which.
- `handoff::adopt::undated` (a warning): the file names no date; pass
  `--written`.
- `handoff::show::several_current` (a warning): show printed the newest of
  several current records with the same role in one board.
- `handoff::path::not_found`, `not_a_file` and `not_text`: the path names
  no Markdown file.
