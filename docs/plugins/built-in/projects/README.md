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
holds no path into another board. A task kept in another board belongs to
a project through a local `tasks/task/v3` that stands for it through a
`foreign/ref/v1` (docs/plugins/built-in/foreign.md), and `show` reads the
far task's title and status through `tasks.tree`, which resolves the
stand-in. A repository is named by its `board/repo/v2` record, which
holds its remote and no local path.

## Reading through other plugins

`show` fills its task section from `tasks.tree` and its question section
from `plans.open`, through `Host::call`, so the rules for what a task tree
holds and which questions wait stay in those plugins. When a call is
refused, its section is `{unavailable: <code>}` and the other sections
still return. `list` makes one `plans.open` call for every project and
reads no task tree, so its cost does not grow with the number of tasks.

## Unfrozen until a reader uses it

`projects/project/v1` changes in place until Flightdeck's project view
reads a real build. crates/board-cli/src/tests/released.rs names its
types folder in `UNFROZEN`, and the change that freezes it removes that
entry and lists the schema in released.json.
