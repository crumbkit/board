# Projects

This file holds detail for docs/plugins/built-in.md. The `projects` plugin
reads `projects/project/v1` records at `/projects/<name>.md`, each the
frontmatter of a Markdown record whose body is the project's brief.
plugins/projects/README.md lists its fields, capabilities, codes and
limits.

## One record, a folder of members

A project is one typed record that names its parent, its repositories and
the roots of its task trees. Its members are the records under
`/projects/<name>/`, the folder that `plans/question/v1`,
`plans/answer/v1` and `plans/decision/v1` already name in
`x-board-folder`, so a project needs no list of its decisions or
questions. A reader finds them by the folder.

## Every reference stays in its board

`parent`, `repositories` and `tasks` carry `x-board-local`, so a project
holds no path into another board. A repository is named by its `board/repo/v2` record, which
holds its remote and no local path.

## Reading through other plugins

`show` fills its task section from `tasks.tree`, its question section
from `plans.open`, through `Host::call`, so the rules for what a task
tree holds and which questions wait stay in those plugins. When a
call is refused, its section is `{unavailable: <code>}` and the other
sections still return. `list` makes one `plans.open` call for the whole
board and one `tasks.tree` call per root task, so its task counts match
`show`'s, and its cost grows with the number of root tasks.

A repository row lists the mounts of this board whose clone follows it.
The plugin reads each mount's clone through `refs` and its origin through
`Host::clone_origin`, which reads git's config without starting a
process, and compares the origin's stored form with the remote the
repository record holds. board-repos keeps that reading
(`board_repos::followed`), which the changes plugin's WIP limit also uses. When `plans.open` stops at its limit and says it left questions
out, `list` gives each project a null question count and `show` gives
`{unavailable: "projects::questions::truncated"}`, so no count reads part
of the questions as all of them.

## Writing and migrating

`new` and `edit` write a project through `Host::put`, so Board's schema
check and `expect` guard each write; the plugin checks what the schema
cannot see first: a free name, a parent that exists in this board and
makes no cycle, repositories that are `board/repo/v2` records, and root
tasks that are local v3 tasks with no parent and no other project.
`check` reports what blocks a board from using project records alone:
folders with no record, v2 project tasks, root tasks with a parent, tasks
two projects claim, and parent cycles.

`migrate` makes a `projects/proposal/v1` record the owner edits, then
applies it entry by entry. A folder pairs with a task only through a
typed reference, such as a decision's `refs`, a question's `blocks` or the
keeper map, and never by title; when two tasks claim one folder, neither
pairs and both list it as a candidate. A task kept in a notes repository
gets a project that lists no root task, written in the root commit, and
the far task is rewritten in that repository's own commit afterwards, so
a run that stops between the two marks the entry `recorded`, and the next
run rewrites only the far task. A project counts as recorded only when its
name is the task's file-name slug, alone or with `-<n>`, its title is the
task's, it lists no root task and its brief is the task's body; each such
project counts for one task. A far task whose file name or title a project
migrate did not write already has is refused with
`projects::project::collides`. A pointer at `/projects/<name>` has the
references through it rewritten to its target; Board refuses a plugin
that removes a pointer, so the row names the `board rm` the owner runs.

## Unfrozen until a reader uses it

`projects/project/v1` and `projects/proposal/v1` change in place until
Flightdeck's project view reads a real build. crates/board-cli/src/tests/released.rs names its
types folder in `UNFROZEN`, and the change that freezes it removes that
entry and lists the schema in released.json.
