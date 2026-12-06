# The handoff plugin

This file holds detail for docs/plugins/built-in.md. It says why handoffs,
research reports, retros and role state are one typed record, where the
built-in `handoff` plugin stores them, and why several of them may be
current at once. plugins/handoff/README.md lists the record's fields, the
capabilities and the refusals. The `handoff` skill,
plugins/handoff/skills/handoff/SKILL.md, says how an agent uses them, and
its workflow ([workflow/README.md](workflow/README.md)) holds the steps of
a handoff. The plugin is starlark code in `plugins/handoff/main.star`
([../starlark.md](../starlark.md)).

## Why one type

Before this plugin, agents wrote these files as plain Markdown, in at least
seven layouts: a dated folder of handoffs, one file per project rewritten in
place, a folder per project, an archive folder, and files named for a role.
Nothing said which file was the one to read, so a reader took the newest by
name or by modification time, and an old resume line pointed at a file that
had since been replaced.

`handoff/doc/v2` is the frontmatter of such a file, as `prompts/prompt/v1`
is the frontmatter of a prompt. The body stays the Markdown a session
writes. The frontmatter says what the file is (`kind`), what it concerns
(`subject`), whose it is (`role`), who wrote it and when (`by`, `written`),
and whether it is still one to read (`status`, `superseded_by`). One type
covers the four kinds because they share every field and every reader: the
lead and a session resuming work both ask which records about this subject
are current.

The type adds no shared shape. `by` is the `Actor` every record that names
who acted uses, `subject` is a typed reference, `superseded_by` is a list
of typed references to `handoff/doc/v2`, and the three enums are inline.

## Where records go

A record points at its subject and is stored in the writer's board, at
`/handoffs<subject>/<UTC time>-<slug>.md`, where a subject that is a file
gives its path without its extension. The two are separate choices: a
handoff about a record in a mounted board, or about the mount itself, is
stored in the writer's board by design. One put can then write it and
supersede the writer's earlier handoffs whatever board holds its subject,
because one put writes in one board, and the mounted board need not accept
puts. A session that works in the mounted board does not see it there. The
subject is any record or folder Board can resolve, including `/` for the
whole board. The file name is the UTC time
the write started and a slug of the title, so names sort by time.

`list --subject` and `show` find records by what they point at: every
`handoff/doc/v2`, in this board or a mounted one, whose `subject` names the
record in either spelling, or resolves to it another way, such as through a
second mount of its board, as `board.refs` reports. A file and the folder
beside it, such as `/projects/lead.md` and `/projects/lead`, are one
subject, because a project's folder appears only once something is filed in
it and a handoff must be found before and after. `write` stores the spelling
that has a file, so the reference resolves. A subject that was deleted, or
that is in a mount Board cannot read because the clone is absent or lacks the
pinned commit, still finds the handoffs that name it. One that Board cannot
resolve and that no handoff names is Board's refusal. A mounted board
names its subjects from its own root, so its handoff about its
`/projects/lead.md` is found by `list --subject
/repos/notes/projects/lead.md` here, beside this board's own handoffs about
that record, and is no handoff about this board's `/projects/lead.md`.
`list` without a subject gives every record of the type in the board and
its mounts. A row's `subject` and `superseded_by` are paths in the calling
board, so a subject from one `list` can be given to the next.

A file that claims the type and fails its schema, as after a hand edit or a
merge, has no fields to rely on. `list` and `show` leave it out of the
records and name it in `unreadable` with Board's code, so one bad file, in a
mounted board the reader may not be able to change, hides no good handoff.
When no good current record matches, `show`'s refusal names each such file
that says it is about the subject.

## Which records are current

`status` is `current` or `superseded`. The plugin owns this field; a
session that writes a record owns its body.

A record is superseded only by a write that names it with `--supersedes`.
The write marks each named record superseded and adds its own path to the
record's `superseded_by`, in the same put as the new record. Nothing is
superseded on the plugin's own judgement, because the writer knows what it
read and the plugin does not. Two sessions that hand off at once each leave
a current record, and the next session reads both and names both. Two
sessions that read the same record H and then both write each name H; the
second write appends its path, so H lists both successors, and both new
records stay current for the next reader. `show` prints the newest current
record for the subject, kind and role, and lists the others in
`also_current` without a warning, because several current records are a
normal state.

The put expects each named record at the blob the write read and nothing at
the new path. When another writer changed a named record first, the put is
refused with `board::put::stale`, nothing is written, and the refusal's hint
says to run the same command again, which reads the records afresh. There is
no second step after the put, so a crash leaves either the whole write or
none of it.

Marking a record superseded writes its frontmatter again, one `key: <JSON>`
line per field in the type's order, and keeps its body byte for byte.

## Writing

`write` takes the kind, subject, role and title as flags and the body with
`--body`, and fills `$type`, `by`, `written` and `status`. It refuses only
what would make a record nobody can find or read: no kind, subject or title
(`handoff::write::incomplete`, whose hint is the smallest valid write),
role state with no role, a subject Board cannot resolve, a `--supersedes`
that names no `handoff/doc/v2`, and a body that opens with a `---` line,
which a reader would take for frontmatter. Two things it only warns about,
in the output's `warnings`: a write that nothing names the writer of, whose
`by` records an unknown agent, and a handoff over the 8,000 bytes that the
lead handoff budget rule allows.

A plugin capability reads its input as flags or as one JSON object on
stdin, so the body cannot come on stdin as raw Markdown. `--body <text>`
and `--body=<text>` both take it whole.

## What stays out

- The plugin deletes nothing. Git history keeps every version of every
  record.
- A queue of work waiting for a role stays a plain file; it changes too
  often to be a record with a current one.
- Plain files from before the plugin are not adopted into records; a new
  handoff names what it needs from them.
