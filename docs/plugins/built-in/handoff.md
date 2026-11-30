# The handoff plugin

This file holds detail for docs/plugins/built-in.md. It says why handoffs, research
reports, retros and role state are one typed record, and how the built-in
`handoff` plugin keeps exactly one of them current.
plugins/handoff/README.md lists the record's fields, the capabilities and
the refusals. The `handoff-records` skill,
plugins/handoff/skills/handoff-records/SKILL.md, says how an agent uses
them. It is not named `handoff`, because a home may keep its own `handoff`
skill, and `board skills install` refuses to install any skill while a
folder that is not Board's holds one of their names.

## Why one type

Before this plugin, agents wrote these files as plain Markdown, in at least
seven layouts: a dated folder of handoffs, one file per project rewritten in
place, a folder per project, an archive folder, and files named for a role.
Nothing said which file was the one to read, so a reader took the newest by
name or by modification time, and an old resume line pointed at a file that
had since been replaced.

`handoff/doc/v1` is the frontmatter of such a file, as `prompts/prompt/v1`
is the frontmatter of a prompt. The body stays the Markdown a session
writes. The frontmatter says what the file is (`kind`), what it concerns
(`subject`), whose it is (`role`), who wrote it and when (`by`, `written`),
and whether it is still the one to read (`status`, `superseded_by`). One
type covers the four kinds because they share every field and every reader:
`board about`, the lead, and a session resuming work all ask "what is the
current record for this subject?".

The type adds no shared shape. `by` is the `Actor` every record that names
who acted uses, `subject` and `superseded_by` are typed references, and the
three enums are inline.

## Where records go

A record lies beside its subject, in a folder named for its kind:
`handoffs/`, `research/`, `retros/` or `roles/<role>/`. A subject that is a
file gives its name without the extension as the folder above, so a task at
`/tasks/fix.md` keeps its handoffs in `/tasks/fix/handoffs/`. The record
names the subject as it was given, so `board refs /tasks/fix.md` finds it.
The plugin groups records by the subject without a trailing `/` or a
`.md` or `.json` extension, so `/tasks/fix.md` and `/tasks/fix` are one
subject to `write`, `show` and `list`. `adopt` names `/tasks/fix.md` as
the subject of a file it finds in `/tasks/fix/handoffs/` when the board
holds that file, and `/tasks/fix` when it does not. The file name
is the UTC time the write started and a slug of the title, so names sort by
time and two writes of the same title a second apart do not collide.

A put through a repository mount is refused with
`board::put::through_mount`, as any put through a mount is, so `write` and
`adopt` cannot place a record in a mounted board. To write a handoff about
a change in another board, run the write in that board's own checkout. A
mounted board names its subjects from its own root, so `write`, its
settling and `adopt` group records by the board that holds them as well as
by kind, subject and role. A record lies in the board of the deepest mount
above its path, or in the board itself. A write in the personal board for
`/projects/lead` therefore supersedes only the personal board's own lead
handoff, and its put writes nothing through a mount, even when a mounted
notes repository holds a current `/projects/lead` handoff of its own.

## Which record is current

`status` is `current` or `superseded`. The plugin owns this field; a
session that writes a record owns its body.

- A handoff or role state replaces the record before it. `write` finds the
  current record with the same kind, subject and role in the board's index
  and marks it superseded by the new record, in the same put. When that
  record changes before the put commits, as when another session writes
  for the same subject at once, the put is refused as stale, and the write
  reads the index again and tries again, up to 10 times, before it refuses
  as `handoff::write::raced`, whose hint says to run it again. Two first
  writes for a subject and role find no current record and both commit as
  current, so after its put each write reads the index again and marks
  every current record of the group but the newest, by `written` and then
  by path, superseded by it. That put expects the newest and each record it
  marks unchanged, so it is refused and read again when another writer
  changed one, and the write that commits last sees every record. The
  group ends with one current record, unless a write crashed between its
  two puts, which leaves two until the next write. A write whose own record
  was not the newest when it settled warns `handoff::write::not_current`,
  whose hint names the `show` that reads the current one. When all 10 of
  the settling puts are refused, the write warns
  `handoff::settle::unsettled`, whose hint names the `list` that shows the
  group. `adopt` runs the same settling after each handoff or role state it
  types, so an adopt and a write for one subject and role at once also
  leave one current record. A record with no role is its own group.
- A research report or retro stands beside the others. A new report about
  the same subject is often about a different question, so `write`
  supersedes one only when `--supersedes` names it.
- A superseded record names its replacement in `superseded_by`. A reader of
  an old path, such as `/projects/lead/handoff.md`, sees where to go.

`show` prints the newest current record for a subject, kind and role; with
no `--role`, the newest current record that has no role, in the board or
its mounts. It lists the other current records with that subject, kind and
role in `also_current`. When the board that holds the newest holds another
of them, as after a write crashed between its two puts, it also warns
`handoff::show::several_current`; one current record in each board is the
normal state and gives no warning. With no `--role` and no current record
without a role, `show` refuses as `handoff::show::none`, and its hint names
the `--role` of each role that holds a current record. `list` reads the
same index and prints the current records of the board and every mount, or
every record with `--all`; each row's path shows which board holds it.

Marking a record superseded edits two lines of its frontmatter: the
`status` line and the `superseded_by` line, which it adds when missing.
Every other byte, its `$id` among them, stays as it was, so the record
keeps its id and its body. A record whose frontmatter has no single
`status:` line is refused as `handoff::record::not_plain`, since the plugin
will not guess how to rewrite it.

## Writing

`write` takes the kind, subject, role and title as flags and the body with
`--body`, and fills `$type`, `by`, `written` and `status`. It warns where it
can instead of refusing:

- A body that opens with frontmatter gives the title, kind, subject and
  role no flag gives. The type has no field for its other fields, so they
  move into the body, with their lines as written, in a fenced `yaml`
  block under the new frontmatter, and the write warns
  `handoff::frontmatter::carried`. A reader keeps a status or a next step
  that was written there.
- With no session, program, person or agent named, and neither
  `BOARD_SESSION` nor Claude Code's session id set, `by` records an unknown
  agent and the write warns `handoff::write::no_author`.
- A handoff over 8,000 bytes is written, with the warning
  `handoff::write::over_budget` naming the lead handoff budget rule.

It refuses only what would make a record nobody can find: no kind, subject
or title (`handoff::write::incomplete`, whose hint is the smallest valid
write), role state with no role, a relative subject, and a `--supersedes`
that names something other than a current record.

A plugin capability reads its input as flags or as one JSON object on
stdin, so the body cannot come on stdin as raw Markdown. `--body <text>`
and `--body=<text>` both take it whole, even when it starts with `---`.

## Adopting files

`adopt` gives existing files the frontmatter where they lie, so no path an
old resume line names moves. It fills each field from the first of these
that gives it: a flag; frontmatter the file already has without a `$type`;
where the file lies; and, for the title, the file's first `# ` heading or
its name. Where the file lies says:

| Path | Kind | Subject | Role |
| --- | --- | --- | --- |
| `<subject>/handoffs/…` or `<subject>/handoff-archive/…` | handoff | `<subject>` | flag |
| `<subject>/research/…` | research | `<subject>` | flag |
| `<subject>/retros/…` | retro | `<subject>` | flag |
| `<subject>/roles/<role>/…` | role-state | `<subject>` | `<role>` |
| `<subject>/handoff.md`, `<subject>/handoff-<date>.md` | handoff | `<subject>` | flag |
| `<subject>/<role>.md`, such as `orchestrator.md` | role-state | `<subject>` | `<role>` |

A file named `handoff-` and a name that is not a date, such as
`handoff-efficiency-20261124.md` or `handoff-cleanup.md`, may be a study or
a topic's handoff, so its path says nothing and it needs `--kind`. A
folder at the root, such as `/handoffs/2026-11-20/`, gives the kind but
no subject, so such a file needs `--subject`. `written` is `--written`, else
the file's own `written`, `updated` or `date` field, else the last date the
path names, such as `20261125T0047Z`, `2026-11-22-0320` (a day and a UTC
time) or `2026-11-20`, else the time of the call with the warning
`handoff::adopt::undated`. The plugin reads no git
history, so an undated file rewritten in place, such as a project's
`handoff.md`, is dated by the call and becomes its group's current record.

Among the files one call adopts and the records the board already holds,
the newest handoff or role state per subject and role becomes current and
the rest are superseded by it. A research report or retro is adopted as
current. Each file is one commit, followed by the settling a write runs,
and the current file of each group is
written first, so a superseded file never names a record that does not
exist yet. A file that already has typed frontmatter is skipped, so a run
that stopped part way can run again. Fields of the file's frontmatter that
the type has no place for move into the body, as `write` moves them, so the
old body follows them byte for byte.

`--dry-run` reads the same files and prints the same plan, the frontmatter
each file would gain and the records each commit would mark superseded,
and writes nothing. Each file's `notes` name what the owner should check
first: the fields that move into the body, a role that only `--role` gave
to a file whose name names a topic, such as `crumbkit-testkit.md` in a lead's
`handoffs/` folder, which would become the lead's handoff, and a file with
no date, which the call dates. Migrating a board is a dry run shown to the owner, then
the same call without `--dry-run`.

## What stays out

- The plugin deletes nothing. Git history keeps every version of every
  record.
- A queue of work waiting for a role stays a plain file; it changes too
  often to be a record with a current one.
- `board about` still finds handoff and research files by path. Reading
  this type instead is a later change.
