---
name: projects
description: 'Projects at /projects/<name>.md that name their parent, repositories and root tasks. Use it to list projects or to see one with its tasks, questions and decisions.'
---

# projects

A project is a Markdown record at `/projects/<name>.md` whose frontmatter
is a `projects/project/v1` record and whose body is the brief. Its
questions, answers, decisions and research live under
`/projects/<name>/`. Read one project with one call instead of searching
its folder, its tasks and its questions apart.

## Read

- `board projects list` lists every project in this board and the boards
  it mounts, with its board, status, parent, realm, counts and last
  activity.
- `board projects show --path /projects/<name>.md` gives the project,
  its ancestors, children, repositories, task trees, waiting questions,
  decisions and other records. A section whose plugin cannot answer is
  `{unavailable: <code>}`; enable `tasks` and `plans` to fill the task
  and question sections.

## Write

There is no write command yet. Write a project with `board put
/projects/<name>.md` and a body like this one:

```markdown
---
$type: projects/project/v1
title: <what the project is for, in one line>
status: active
parent: /projects/<enclosing>.md
repositories: [/repositories/<owner>/<repo>]
tasks: [/tasks/<root-task>.md]
---
<the brief>
```

`status` is `active`, `paused`, `done` or `dropped`, and `paused` and
`dropped` need a `reason`. Every path names a record in the project's own
board. To include a task kept in another board, write a local task with
`board tasks add --title '<your words>' --stands-for <far task>` and list
that local task; `show` reads the far task's title and status through it.

## Codes

- `projects::project::not_found`: no project at that path. Run `board
  projects list`.
- `projects::project::invalid`: the project fails a check; `fields.code`
  names Board's code. Run `board check <path>` and fix it with `board
  put`.
