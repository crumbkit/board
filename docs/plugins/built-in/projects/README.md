# Projects

This file holds detail for docs/plugins/built-in.md. The `projects` plugin
is the shipped Starlark folder `plugins/projects/`. It reads
`projects/project/v1` records at `/projects/<name>.md`, each the
frontmatter of a Markdown record whose body is the project's brief.
plugins/projects/README.md lists its fields, capabilities and codes.

## One record, and what belongs to it

A project is one typed record that names its parent, its repositories and
the roots of its task trees. A record belongs to it when it sits under
`/projects/<name>/`, or when any of its references names the project. Where
a record is stored and what it points to are separate choices, so a task
in a notes repository belongs to a project by naming it in `refs`.

## Every reference stays in its board

`parent`, `repositories` and `tasks` carry `x-board-local`, so a project
holds no path into another board. A repository is named by its
`board/repo/v2` record, which holds its remote and no local path.

## Reading through records

The plugin reads only through the Starlark builtins. `list` and `show`
read every project with one `board.records`, every task with one for each
of `tasks/task/v3` and `tasks/task/v2`, and every answer with one per
answer type, and build the task trees from each task's `parent`, children
by title. For each project they read its folder with
`board.records(under = ...)` and the records that name it with
`board.refs`. A records row's `board` turns the paths a
mounted board's record stores into logical paths in this board, and a
reference's `code` marks a root task whose reference is broken.

The rules for which question waits are the plans plugin's: a question
waits while its `status` is `open` and no answer in its board names it.
The plugin applies the same rule to the records it read, so it needs
neither `tasks` nor `plans` enabled.

The plans plugin files questions, answers and decisions in `/questions/`,
`/answers/` and `/decisions/`. `show` and `list` treat such a decision as
one under the folder of each project it names. An answer names its question
alone, so the plugin finds a filed answer through the question. A decision
stored anywhere else, such as under another project's folder, stays in
`records` of a project it names.

## Writing

`new` and `edit` queue their write with `board.put`, so Board's schema
check and `expect` guard it. `new` writes the record with its brief as
the body and `expect = "none"`. `edit` writes the frontmatter again with
`expect` set to the blob it read and keeps the body as it is. The plugin
checks what the schema cannot see first: a name that no project file
and no JSON record at `/projects/<name>` holds, a parent that
exists in this board and makes no cycle, repositories that are
`board/repo/v2` records in this board, and root tasks that are local v3
tasks with no parent and no other project. `check` reports what blocks a
board from using project records alone: folders with no record, v2
project tasks, root tasks with a parent, tasks two projects claim, and
parent cycles.
