---
name: handoff
description: 'Hand work off so nothing lives only in a session, and keep typed handoff, research, retro and role-state records. Use it when a session finishes, stops, nears a limit or is asked to hand off.'
---

# handoff

## Steps

### A worker hands off

Hand off now, before any other work, so nothing lives only in this session. 1. Commit and push every branch in each checkout you or your agents used, unfinished work included as a draft pull request or a branch named `wip-<topic>`. Then `git status --short` and `git log @{u}..` must print nothing in each checkout; name in your record anything you could not push, and why. 2. Record state in the board that owns the work: plans, decisions, questions, reviews and runs as their own records, and the status and next step in the change record, or in the task when there is no change. Where `board plugin list` shows handoff enabled, write the handoff record with `board handoff write`. 3. Send the lead one line that names a board path and the command that resumes it, and nothing else: `handoff: <board path> — resume: <command>`. State belongs in the board, never in the line. When no lead exists, such as a session that works alone, give the line to the person who started the session. 4. End your last message with the line `READY TO ARCHIVE`. A worker that waits on the owner hands off first and says in its board record what it waits on.

### The lead collects

Keep one lead handoff record that describes the state now: each worker's one-line handoff, what waits on the owner, what lands next, and the standing instructions a new lead needs. Where `board plugin list` shows handoff enabled, write it with `board handoff write --kind handoff --subject /projects/lead --role lead`. Rewrite the whole record each time a worker reports, a pull request lands or the owner decides something; never append a dated update. Keep it within 8,000 bytes: what landed stays in git history and in the change, pull request and decision records, and the record keeps only what a new lead acts on. Before you accept a worker's handoff, check that `git ls-remote origin <branch>` returns the head its record states for each branch it names, and send back a worker whose check fails. End the record with one line that a new lead can be given to take over.

## Records

A handoff, a research report, a retro or a role's state is a Markdown file
whose frontmatter is a `handoff/doc/v1` record. It lies beside its subject,
the project, change or task it concerns. Exactly one handoff per subject and
role is `current`; the ones it replaced are `superseded` and name it in
`superseded_by`. Never put a credential in one.

The `board handoff` commands work only in a board whose `board plugin list`
shows `handoff` enabled. Elsewhere they are refused with
`board::plugin::not_enabled`; record state there as the steps above
say, without a handoff record. Enabling the plugin is the owner's step, so
never run `board plugin enable handoff` yourself.

### Read the current one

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

### Write one

Write with `board handoff write` only where `board plugin list` shows
`handoff` enabled; otherwise record state as the steps above say.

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

### Adopt plain files

`board handoff adopt --path <file> --dry_run` prints the frontmatter each
file would gain and the records each commit would mark superseded, and
writes nothing. Run it without `--dry_run` once the owner agrees. Repeat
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

### Codes that need judgement

A refusal's or warning's message names its next step. These need more:

- `handoff::write::over_budget` (a warning): rewrite the handoff as current
  state within 8,000 bytes, and leave dated history to git.
- `handoff::write::not_current` (a warning): another session wrote a newer
  record for the same subject and role. Read it before you act on yours.
- `handoff::show::several_current` (a warning): show printed the newest of
  several current records; read the others with `list` before you rely on
  it.
