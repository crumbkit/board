# projects

A Board plugin that reads and writes projects. A project is a Markdown record at
`/projects/<name>.md`: its frontmatter is a `projects/project/v1` record
and its body is the project's brief. `<name>` is a slug and is the
project's identity. The project's members are the records and Markdown
files under `/projects/<name>/`, the folder the plans records already
use for a project's questions, answers and decisions.

`list` lists the projects of this board and of the boards it mounts.
`show` gives one project with everything that belongs to it. `new` and
`edit` write a project, `check` reports what keeps a board from using
project records alone, and `migrate` turns project folders, v2 project
tasks and project pointers into project records.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable projects

This writes the schema it ships to `.board/types/projects/`. `show` reads
task trees through `tasks.tree` and waiting questions through
`plans.open`, so a board that wants those sections enables `tasks` and
`plans` too.

## Records

```markdown
---
$type: projects/project/v1
title: Board, the record store
status: active
parent: /projects/crumbkit.md
repositories: [/repositories/crumbkit/board]
tasks: [/tasks/ship-projects.md, /tasks/track-the-release.md]
---
# Board

What the project is for, and its steps.
```

- `title` is what the project is for, in one line. It is required.
- `status` is the owner's intent: `active`, `paused`, `done` or
  `dropped`. Board never computes it. It is required.
- `reason` says why the project is paused or dropped. Those two statuses
  require it, and the others refuse it.
- `parent` names the project this one is part of. A project without a
  parent is a realm, and every project under it shares that realm.
- `repositories` names the `board/repo/v2` records of the repositories
  the project changes, such as `/repositories/crumbkit/board`.
- `tasks` names the roots of the project's task trees. Each is a
  `tasks/task/v3` task in the project's own board.

`parent`, `repositories` and `tasks` carry `x-board-local`, so a path
reached through a mount makes `board check` mark the project
`board::ref::through_mount`. A project never holds a path into another
board. The schema refuses any other field.

## Capabilities

`list` and `show` read the board and every board it mounts, and write
nothing. A path in a mounted board's project,
such as its `parent`, is given as a logical path in this board, such as
`/repos/notes/projects/home.md`.

- `list` gives `projects`, one row per project by path, and
  `unreadable`, each record of the project type that cannot be listed
  with Board's code for it, or `projects::project::misplaced` for one that
  is not at `projects/<name>.md` in its board. A row holds `path`, `name`,
  `board` (the mount of the board that holds the project, `/` for this
  board), `title`, `status`, `reason` (why it is paused or dropped, else
  null), `parent`, `realm`, `repositories` (logical paths), `counts` and
  `last_activity`.
- `show --path <project>` gives one document with these sections, each
  always present:
  - `project`: the stored fields, with each path as a logical path in
    this board, plus `name`, `board`, `realm`, `ancestors` (each
    enclosing project's `path`, `name` and `title`, the realm first) and
    `body`, the brief.
  - `children`: each project whose parent is this one, with its `path`,
    `name`, `title`, `status`, `tasks_open` and `questions`, each count
    null when the call that makes it is refused.
  - `repositories`: each repository's `path` and the `remote` its record
    holds, or a null `remote` and the reference's `code` when the record
    cannot be read, and `mounts`: each mount of this board whose clone's
    origin, read from git's config, is that remote, with its `path`, its
    `checkout` (the clone's directory on this machine) and the ref it
    `follow`s.
  - `tasks`: each root task's tree from `tasks.tree`, as rows in tree
    order with `path`, `title`, `status`, `depth` (0 for a root),
    `parent`, `code`, `claimed_by` (the task's `owner`), `due` and
    `summary` (the first line of its body that is not blank, cut to 25
    words). A root whose reference is broken, or which
    `tasks.tree` refuses for its path, is one row with nulls and the
    `code`.
  - `questions`: each question waiting in the folder, as `plans.open`
    gives it. An answered question is left out.
  - `decisions`: each `plans/decision/v1` in the folder, newest first,
    with `path`, `decision`, `decided` and `by`, null when its `by` names
    no one.
  - `answers`: each answer in the folder, newest first, with `path`,
    `question` (the text of the question it answers, null when that
    cannot be read), `option` (its `choice`), `text` (the owner's words)
    and `answered`, in UTC.
  - `records`: every other record or Markdown file in the folder, with
    its `path` and `type`, null for Markdown that is no record.
  - `changes` and `evals`: `{unavailable: "projects::changes::unlinked"}`
    and `{unavailable: "projects::evals::unlinked"}` until changes and
    evals name their project.
  - `counts` and `last_activity`, as `list` gives them, with
    `tasks_open` and `tasks_done` over the rows of `tasks`.

  When `tasks.tree` or `plans.open` is refused, for
  instance because its plugin is not enabled, its section is `{unavailable: <code>}` with the
  code of the refusal, and the other sections still return.

`counts` holds `children`, `tasks` (the root tasks the project lists),
`tasks_open` and `tasks_done` (the tasks in their trees, read through
`tasks.tree` by `list` as by `show`, null when it is refused), `questions`
(those waiting in its folder, null when `plans.open` cannot answer or
stops at its limit and leaves questions out), `decisions`, `answers`, and
`records` (every other record or Markdown file in its folder). `last_activity` is the latest `asked`, `answered` or
`decided` time of a plans record in the folder, in UTC, or null. It reads
the records, not git history.

- `new --name <slug> --title <title>` writes `/projects/<name>.md` and a
  one-line `README.md` in each of its folder's `tasks`, `decisions`,
  `questions`, `evals` and `skills` folders that does not exist yet, in
  one commit. `--parent`, each `--repositories` and each `--tasks` set
  those fields, and `--brief` the body, which is `# <title>` without it.
  It gives `path` and `written`, every file it wrote.
- `edit --path <project>` sets each of `--title`, `--status`, `--reason`,
  `--parent`, `--repositories` and `--tasks` it is given and keeps every
  other line and the body as they are. `--status active` or `done`
  removes a stored `reason`. It gives `path` and `changed`.
- `check` gives `clean`, `folders` (each `/projects/<name>` folder that
  holds a record and has no project record or pointer), `project_tasks`
  (each `tasks/task/v2` with `kind: project`), `parented` (each root task
  of a project that has a parent), `shared` (each task two projects list)
  and `cycles` (each project whose parents lead back to it). With any
  finding it is refused with `projects::check::found`, the lists in
  `fields`, and exits 1.
- `migrate` reads this board's own tree and each notes repository it
  mounts directly, and gives a `projects/proposal/v1` with one entry for
  each v2 project task and one for each pointer at `/projects/<name>`;
  `--out <path>` stores it as a Markdown record to edit. `--plan <path>`
  checks a stored proposal against the board, and with `--yes` applies
  it. Migrating below says how.

`new` and `edit` refuse, writing nothing, a name that is not a slug or
that a project or pointer holds, a parent that is not a project in this
board or that makes a cycle, a repository that is not a `board/repo/v2`
record, and a root task that is not a `tasks/task/v3` in this board, has a
parent or belongs to another project.

## Migrating

1. Run `board projects check` to see what the board holds.
2. Run `board projects migrate --out /proposals/projects.md` and read the
   proposal. Each entry names its task, the `blob` read, the `folder` it
   pairs with and the `evidence` for the pairing: a decision whose `refs`
   names the task, a question whose `blocks` names it, or the keeper map
   at `/projects/keeper/map/latest`, whose project `id` names the folder.
   A title never pairs a task with a folder. When two tasks claim one
   folder, neither pairs and both list it under `candidates`. A task that
   pairs with no folder never takes a folder's or a project's name; it
   gets `<name>-2` and on instead.
3. Edit an entry's `name`, `title`, `status`, `reason`, `parent` or
   `keep_task`, or set `skip: true`. `blocking` lists the records whose
   references cannot move to the project, such as a question's `blocks`,
   and they set `keep_task`.
4. Run `board projects migrate --plan /proposals/projects.md` to check it,
   then add `--yes` to apply it. An entry whose task changed since the
   proposal is refused alone with `projects::task::changed`; the others
   apply.

Applying an entry writes the project with the task's body as its brief.
A task in this board's own tree becomes the project's root task when
`keep_task` is set, or when a child that is itself a project task is
skipped or refused, with its `kind` removed; otherwise it is deleted, the
decisions that name it in `refs` name the project, and its children lose
their parent. A task in a notes repository gets a project that lists no
root task, because a project lists only tasks in its own board, and the
far task loses its `kind` in
that repository's own commit, which is pushed. A run that stops between
the two leaves the project written; the next proposal marks
the entry `recorded`, and applying it rewrites only the far task. Apply
reads `recorded` from the board, and a project holds no far id, so a
project counts only when all of these hold: its name is the task's file
name as a slug, alone or with `-<n>`; its title is the task's; it lists no
root task; and its brief is the task's body. Each project counts for one
task only: far tasks take matching projects in the order the proposal
names them, the file name's slug first and then `-2`, `-3` and on. Its
name must be the entry's. An entry whose flag or name disagrees is refused with
`projects::task::changed`. A far task's entry whose task shares its file
name or its title with a project that migrate did not write for it, nor
for another far task, is refused with `projects::project::collides`,
and the project is left as it is. When an earlier run wrote that project
from an entry whose name or title the owner edited and then stopped, the
project counts as recorded only when its name is the task's file-name
slug, alone or with a `-<n>` suffix: rename the project to such a name if
it has another, give the project the task's title or the task the
project's title, and run migrate again.
Renaming them apart would leave the project as a duplicate. Two entries with one name refuse the second
with `projects::name::taken` before anything is written. An entry whose parent is refused, by a
check, is refused with `projects::parent::not_found`. For each pointer whose `delete` is true, the references through it
are rewritten to its target, the row is `rewritten`, and `remove` names
the `board rm` the owner runs, because Board refuses a plugin that removes
a pointer. Each row's `state` is `proposed`, `recorded`, `done`,
`refused`, `skipped` or `rewritten`, with the refusal's `code`,
`message` and `hint`. Once the proposal is applied, `board tasks migrate` finds no
project task.

## Codes

- `projects::project::not_found`: no project is at the path `show` was
  given, with or without `.md`. Run `board projects list`.
- `projects::project::invalid`: the record at that path is a project that
  Board cannot read; `fields.code` holds Board's code, such as a schema
  failure. Fix the record with `board put`.
- `projects::project::misplaced` and `projects::project::unreadable`:
  the code of an `unreadable` row for a record of the project type that
  is not at `projects/<name>.md`, or that Board reads as whole but this
  plugin cannot.
- `projects::changes::unlinked` and `projects::evals::unlinked`: the code
  of the `changes` and `evals` sections until changes and evals name
  their project. Both are temporary, so released.json does not freeze
  them; do not rely on them.
- `projects::name::taken`: a project or pointer already holds the name.
- `projects::project::collides`: a notes repository's project task shares
  its file name or title with a project of this board that migrate did not
  write for it; `fields.project` names it. If an earlier run wrote that
  project from an edited entry and stopped, the project counts as recorded
  only when its name is the task's file-name slug, alone or with a `-<n>`
  suffix: rename the project to such a name if it has another, give the
  project the task's title or the task the project's title, and run
  migrate again. Otherwise set
  `skip: true`, or rename or retitle one of them, and run migrate again.
- `projects::parent::not_found` and `projects::parent::cycle`: the parent
  is not a project in this board, or its parents lead back to this one.
- `projects::repository::wrong_type`: a repository is not a
  `board/repo/v2` record.
- `projects::task::unfit`: a root task is not a v3 task in this board, has
  a parent or belongs to another project; `fields.why` says which.
- `projects::status::reason`: `paused` or `dropped` without a `reason`, or
  a `reason` with another status.
- `projects::project::not_local`: `edit` was given a project in a mounted
  board; edit it in that board.
- `projects::check::found`: `check` found something; `fields` lists it.
- `projects::questions::truncated`: `plans.open` left questions out, so
  `show`'s `questions` section is unavailable.
- `projects::migrate::input`: `--out` with `--plan`, or `--yes` without
  `--plan`.
- `projects::proposal::invalid`: `--plan` names no `projects/proposal/v1`
  that Board reads; run `board check <path>`.
- `projects::proposal::path`: a path the proposal would hold has
  whitespace or a brace, which its path fields cannot hold; rename the
  file and run `migrate --out` again. `fields.paths` lists them.
- `projects::migrate::path`: a path `migrate` would rewrite is not a board
  path; the message names it.
- `projects::task::changed`: an entry's task no longer holds the proposal's
  `blob`; run `migrate --out` again.
- `projects::board::refused`: Board refused a read or a write; the message
  names Board's code.

## Limits

- `projects/project/v1` and `projects/proposal/v1` change in place until
  Flightdeck's project view reads a real build, so released.json does not
  freeze them yet.
- `migrate` does not delete a pointer; it names the `board rm` that does.
- `migrate` pairs only folders whose names are slugs.
- A mount matches a repository only through its clone's origin, so a
  mount whose clone has no origin matches none.
- `list` reads the task tree once per root task of every project, so its
  cost grows with the number of root tasks.
- A waiting question that `plans.open` cannot read, such as one with an
  old option shape, counts under `records` and not `questions`, in both
  `list` and `show`.
- `show` reads the task tree once per root task, and each read lists
  every task in this board and the boards it mounts.
