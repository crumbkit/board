# projects

A Board plugin that reads and writes projects, written in Starlark. A
project is a Markdown record at `/projects/<name>.md`: its frontmatter is a
`projects/project/v1` record and its body is the project's brief. `<name>`
is a slug and is the project's identity. A record belongs to the project
when it sits under `/projects/<name>/` or when any of its references names
the project, so a record can belong to a project wherever it is stored.

## Enabling

    board plugin enable projects

This writes the schema it ships to `.board/types/projects/`.

## Records

```markdown
---
$type: projects/project/v1
title: Board, the record store
status: active
parent: /projects/crumbkit.md
repositories: [/repositories/crumbkit/board]
tasks: [/tasks/ship-projects.md]
---
What the project is for, and its steps.
```

- `title` is what the project is for, in one line. `status` is the
  owner's intent: `active`, `paused`, `done` or `dropped`. Both are
  required.
- `reason` says why the project is paused or dropped. Those two statuses
  require it, and the others refuse it.
- `parent` names the project this one is part of. A project without one
  is a realm.
- `repositories` names `board/repo/v2` records, and `tasks` the roots of
  the project's task trees, each a `tasks/task/v3` task.

`parent`, `repositories` and `tasks` carry `x-board-local`, so each names
a record in the project's own board. The schema refuses any other field.

## Capabilities

`list` and `show` read this board and every board it mounts, and write
nothing. Each path is a logical path in this board, such as
`/repos/notes/projects/home.md`.

- `list` gives `projects`, each realm and then its sub-projects depth
  first, and `unreadable`, each record of the project type that cannot be
  listed with Board's code, or `projects::project::misplaced` for one not
  at `projects/<name>.md` in its board. Optional `--local` lists only
  projects in this board (`/`), and optional `--board <mount>` lists only
  projects in the board mounted at `<mount>` (such as `/` or `/repos/notes`).
  Omitting both lists every project across this board and all mounts. A row
  holds `path`, `name`, `board` (`/` for this board), `depth`, `title`,
  `status`, `reason`, `parent`, `realm`, `repositories`, `counts` and
  `last_activity`.
- `show --path <project>` gives `project` (the stored fields with `name`,
  `board`, `realm`, `ancestors` realm first, and `body`, the brief),
  `children` (each sub-project with its open tasks and waiting
  questions), `repositories` (each with the `remote` its record holds, or
  null and the reference's `code`), `tasks`, `questions`, `decisions`,
  `answers`, `records`, `counts` and `last_activity`.
  - `tasks` gives the tree of each listed root task, then of each v3 task
    that belongs to the project and sits under no other, depth first,
    children by title. Below a root, a tree holds `tasks/task/v2` tasks
    of either `kind` as well as v3 ones. It leaves out a v2 task that
    fails its schema, that is not a Markdown file under a `tasks/` folder,
    or whose `parent` is in another board. A row has `path`, `title`,
    `status`, `depth`, `parent`, `code`, `claimed_by` (the task's `owner`)
    and `due`. A root whose reference is broken is one row with nulls and
    the reference's `code`.
  - `questions` gives each open question that belongs to the project and
    that no answer names, oldest first.
  - `decisions` and `answers` give those under the folder and those the
    plans plugin filed in `/decisions/` and `/answers/`, newest first. A
    filed decision belongs to each project it names, and a filed answer to
    each project its question belongs to. Both folders are those of this
    board or of the board that holds the project. An answer carries its
    question's text.
  - `records` gives every other record that belongs to the project, such
    as a v2 task that names it, with its `type`, the `pointers` that name
    the project, and `code`, Board's code for a record under the folder
    that it cannot read, else null. Board indexes the references of a
    record that passes its schema only, so a record outside the folder
    that it cannot read is not listed.
- `counts` holds `children`, `tasks` (the root tasks listed),
  `tasks_open` and `tasks_done` over the task section, `questions`,
  `decisions`, `answers` and `records`. `last_activity` is the latest
  `asked`, `answered` or `decided` time of a plans record under the
  folder or filed by the plans plugin, in UTC, or null.
- `new --name <slug> --title <title>` writes `/projects/<name>.md` alone,
  with `--brief` as its body, `# <title>` without it. `--parent`,
  `--repositories` and `--tasks` set those fields.
- `edit --path <project>` sets each of `--title`, `--status`, `--reason`,
  `--parent`, `--repositories` and `--tasks` it is given, writes the
  frontmatter again and keeps the body. `--status active` or `done`
  removes a stored `reason`.
- `check` gives `clean`, `folders` (each `/projects/<name>` folder that
  holds a record and has no project record), `project_tasks` (each
  `tasks/task/v2` with `kind: project`), `parented`, `shared` and
  `cycles`. With any finding it is refused with `projects::check::found`
  and exits 1.

`new` and `edit` refuse, writing nothing, a name a project or a JSON
record at `/projects/<name>` holds, a parent that is not a project in this board or that makes a cycle, a
repository that is not a `board/repo/v2` record in this board, and a root
task that is not a `tasks/task/v3` in this board, has a parent or another
project lists.

## Codes

- `projects::project::not_found`, `projects::project::invalid` (Board's
  code in `fields.code`) and `projects::project::not_local` (`edit` of a
  mounted board's project).
- `projects::name::taken`, `projects::parent::not_found`,
  `projects::parent::cycle`, `projects::repository::wrong_type`,
  `projects::task::unfit` (`fields.why` says why) and
  `projects::status::reason`.
- `projects::list::conflicting_scope`: both `--local` and `--board` were
  given.
- `projects::check::found`: `fields` lists what `check` found.

## Limits

- `list` asks Board for each project's references and folder, so its cost
  grows with the number of projects.
- `edit` writes the frontmatter as Board renders it, one `key: <JSON>`
  line per field, so a comment in it is not kept.
