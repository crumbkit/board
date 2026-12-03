---
name: projects
description: 'Projects at /projects/<name>.md that name their parent, repositories and root tasks. Use it to list, show, add, edit or check projects, or to migrate project tasks and folders into project records.'
---

# projects

A project is a Markdown record at `/projects/<name>.md` whose frontmatter
is a `projects/project/v1` record and whose body is the brief. Its
questions, answers, decisions and research live under
`/projects/<name>/`. Read one project with one call instead of searching
its folder, its tasks and its questions apart.

## Read

- `board projects list` lists every project in this board and the boards
  it mounts, with its board, status and reason, parent, realm,
  repositories, task and answer counts and last activity.
- `board projects show --path /projects/<name>.md` gives the project,
  its ancestors, children, repositories and the mounts that read them,
  task trees with each task's holder, due day and summary, waiting
  questions, answers, decisions, workspaces and other records. A section
  whose plugin cannot answer is `{unavailable: <code>}`; enable `tasks`,
  `plans` and `places` to fill the task, question and workspace sections.

## Write

- `board projects new --name <slug> --title '<one line>'` writes the
  project and a placeholder README in each of its folders, in one commit.
  Add `--parent /projects/<enclosing>.md`, `--repositories
  /repositories/<owner>/<repo>`, `--tasks /tasks/<root-task>.md` (repeat
  the flag for more) and `--brief '<the brief>'`.
- `board projects edit --path /projects/<name>.md` with any of `--title`,
  `--status`, `--reason`, `--parent`, `--repositories` and `--tasks`
  changes those fields and keeps the brief.
- `status` is `active`, `paused`, `done` or `dropped`, and `paused` and
  `dropped` need `--reason`.
- Every path names a record in the project's own board. To include a task
  kept in another board, write a local task with `board tasks add --title
  '<your words>' --stands-for <far task>` and list that local task.
- `board tasks add --kind project` is refused; use `projects new`.

## Check and migrate

- `board projects check` lists folders with no project record, v2 project
  tasks, root tasks with a parent, tasks two projects list and parent
  cycles, and exits 1 when it finds any.
- `board projects migrate --out /proposals/projects.md` writes a proposal.
  Read each entry's `folder`, `candidates` and `evidence`, edit names,
  titles and statuses, set `skip: true` to leave one out, then run
  `board projects migrate --plan /proposals/projects.md --yes`.
- A pointer row in state `rewritten` names a `board rm` in `remove`; only
  the owner runs it, so tell the owner.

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
- `projects::task::changed`: the task changed since the proposal; run
  `migrate --out` again.
