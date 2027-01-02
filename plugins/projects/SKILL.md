---
name: projects
description: 'Projects at /projects/<name>.md that name their parent, repositories and root tasks, with every record that sits under their folder or names them. Use it to list, show, add, edit or check projects.'
---

# projects

A project is a Markdown record at `/projects/<name>.md` whose frontmatter
is a `projects/project/v1` record and whose body is the brief. A record
belongs to the project when it sits under `/projects/<name>/` or when any
of its references names the project. Read one project with one call
instead of searching its folder, its tasks and its questions apart.

## Read

- `board projects list` lists every project in this board and the boards
  it mounts, each realm and then its sub-projects depth first, with its
  board, depth, status and reason, parent, realm, repositories, counts
  and last activity. Pass `--local` for this board (`/`) only, or
  `--board <mount>` (such as `--board /repos/notes`) for one board.
- `board projects show --path /projects/<name>.md` gives the project with
  its ancestors and brief, its sub-projects, its repositories, the trees
  of its root tasks and of every task that belongs to it, its waiting
  questions, decisions and answers, and every other record that belongs
  to it with the pointers that name the project.
- To make a task, a decision or any other record belong to a project
  without moving it, name the project in one of its references, such as a
  task's `refs`.

## Write

- `board projects new --name <slug> --title '<one line>'` writes the
  project. Add `--parent /projects/<enclosing>.md`, `--repositories
  /repositories/<owner>/<repo>`, `--tasks /tasks/<root-task>.md` (repeat
  the flag for more) and `--brief '<the brief>'`.
- `board projects edit --path /projects/<name>.md` with any of `--title`,
  `--status`, `--reason`, `--parent`, `--repositories` and `--tasks`
  changes those fields and keeps the brief.
- `status` is `active`, `paused`, `done` or `dropped`, and `paused` and
  `dropped` need `--reason`.
- Every path names a record in the project's own board.
- `board tasks add --kind project` is refused; use `projects new`.

## Check

- `board projects check` lists folders with no project record, v2 project
  tasks, root tasks with a parent, tasks two projects list and parent
  cycles, and exits 1 when it finds any. Write a project for a folder
  with `projects new`.

## Codes

- `projects::project::not_found`: no project at that path. Run `board
  projects list`.
- `projects::project::invalid`: the project fails a check; `fields.code`
  names Board's code. Run `board check <path>` and fix it with `board
  projects edit`.
- `projects::name::taken`: pick another name.
- `projects::status::reason`: give `--reason` with `paused` or `dropped`.
- `projects::task::unfit`: `fields.why` says why the root task cannot be
  listed; list a v3 task in this board with no parent.
