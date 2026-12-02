# projects

A Board plugin that reads projects. A project is a Markdown record at
`/projects/<name>.md`: its frontmatter is a `projects/project/v1` record
and its body is the project's brief. `<name>` is a slug and is the
project's identity. The project's members are the records and Markdown
files under `/projects/<name>/`, the folder the plans records already
use for a project's questions, answers and decisions.

`list` lists the projects of this board and of the boards it mounts.
`show` gives one project with everything that belongs to it. The plugin
writes nothing; until a later release adds `projects new`, write a project
with `board put`.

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
  `tasks/task/v3` task in the project's own board. To track a task in
  another board, write a local task that stands for it with `board tasks
  add --stands-for <far task>`, and list the local task.

`parent`, `repositories` and `tasks` carry `x-board-local`, so a path
reached through a mount makes `board check` mark the project
`board::ref::through_mount`. A project never holds a path into another
board. The schema refuses any other field.

## Capabilities

Both capabilities read the board and every board it mounts, and write
nothing. A path in a mounted board's project,
such as its `parent`, is given as a logical path in this board, such as
`/repos/notes/projects/home.md`.

- `list` gives `projects`, one row per project by path, and
  `unreadable`, each record of the project type that cannot be listed
  with Board's code for it, or `projects::project::misplaced` for one that
  is not at `projects/<name>.md` in its board. A row holds `path`, `name`,
  `board` (the mount of the board that holds the project, `/` for this
  board), `title`, `status`, `parent`, `realm`, `counts` and
  `last_activity`.
- `show --path <project>` gives one document with these sections, each
  always present:
  - `project`: the stored fields, with each path as a logical path in
    this board, plus `name`, `board`, `realm`, `ancestors` (each
    enclosing project's `path`, `name` and `title`, the realm first) and
    `body`, the brief.
  - `children`: each project whose parent is this one, with its `path`,
    `name`, `title` and `status`.
  - `repositories`: each repository's `path` and the `remote` its record
    holds, or a null `remote` and the reference's `code` when the record
    cannot be read.
  - `tasks`: each root task's tree from `tasks.tree`, as rows in tree
    order with `path`, `title`, `status`, `depth` (0 for a root),
    `parent`, `through` and `code`. `through` is what `tasks.tree` reads
    of the far task a stand-in names, such as its title and status, and
    null for any other task. A root whose reference is broken, or which
    `tasks.tree` refuses for its path, is one row with nulls and the
    `code`.
  - `questions`: each question waiting in the folder, as `plans.open`
    gives it. An answered question is left out.
  - `decisions`: each `plans/decision/v1` in the folder, newest first,
    with `path`, `decision` and `decided`.
  - `records`: every other record or Markdown file in the folder, with
    its `path` and `type`, null for Markdown that is no record.
  - `changes` and `evals`: `{unavailable: "projects::changes::unlinked"}`
    and `{unavailable: "projects::evals::unlinked"}` until changes and
    evals name their project.
  - `counts` and `last_activity`, as `list` gives them, with
    `tasks_open` and `tasks_done` over the rows of `tasks`.

  When `tasks.tree` or `plans.open` is refused, for instance because its
  plugin is not enabled, its section is `{unavailable: <code>}` with the
  code of the refusal, and the other sections still return.

`counts` holds `children`, `tasks` (the root tasks the project lists),
`questions` (those waiting in its folder, null when `plans.open` cannot
answer), `decisions`, and `records` (every other record or Markdown file
in its folder). `last_activity` is the latest `asked`, `answered` or
`decided` time of a plans record in the folder, in UTC, or null. It reads
the records, not git history.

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
- `projects::board::refused`: Board refused a read; the message names
  Board's code.

## Limits

- `projects/project/v1` changes in place until Flightdeck's project view
  reads a real build, so released.json does not freeze it yet.
- A repository row does not say which mount reads the repository.
- `list` reads no task tree, so its `tasks` count holds the root tasks a
  project lists and not the tasks under them.
- A waiting question that `plans.open` cannot read, such as one with an
  old option shape, counts under `records` and not `questions`, in both
  `list` and `show`.
- `show` reads the task tree once per root task, and each read lists
  every task in this board and the boards it mounts.
