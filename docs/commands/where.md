# board where

`board where <kind>` prints the folder a kind of record goes in, and the one
command that writes it in this board.

```text
$ board where question --project board
question: plans/question/v1
folder: /projects/board/questions/
write: board plans ask
```

## The kind

The kind is a short type name that `board search` takes (`task`, `question`,
`answer`, `decision`, `change`, `plan`, `eval`, `run`, `artifact` or
`rule`), a type such as `plans/decision/v1`, or a type without its version,
such as `plans/decision`. `where` places the newest version whose schema the
board holds.

Any other word names no type. `where` then says that Board has no type for
it and prints a command that finds its files. `handoff` and `research` sit in
known folders, `/projects/{project}/` and `/projects/{project}/research/`, so
with the project filled `where` prints `board ls <folder>`. Otherwise it
prints `board about <word>`, which lists the Markdown files whose path holds
the word.

## The folder

The folder is the schema's `x-board-folder`. `--project <name>` fills its
`{project}`. Without the flag, the checkout the run started in fills it when
the board holds `/projects/<the mount's name>`. Otherwise the folder keeps
`{project}` and `where` says to pass `--project`. When the run started in a
checkout whose mount has no project folder, the three project folders whose
names are fewest edits from the mount's name print beside it. Other placeholders, such as
`{change}`, stay as they are. A type whose schema declares no folder says so.

## The command

A plugin capability declares the types it writes in a `writes` list in its
`_meta`, such as `["plans/question/v1"]` for `plans.ask`. Each entry must be
a type the plugin ships in `types`; a list of another shape, an entry that is
not a type, or a type the plugin does not ship refuses the manifest with
`board::plugin::bad_manifest`. `where` prints `board <plugin> <capability>`
for the enabled plugin that declares the type, preferring the plugin named
for the type's namespace, then the first by name. Otherwise it prints `board put --new <folder>`, with a
`--var` for each placeholder left unfilled, or `board put <path>` when the
type declares no folder.

The built-in plugins declare:

| Capability | Writes |
| --- | --- |
| `changes.start` | `changes/change/v2` |
| `changes.plan` | `changes/plan/v1` |
| `plans.answer` | `plans/answer/v1` |
| `plans.ask` | `plans/question/v1` |
| `plans.decide` | `plans/decision/v1` |
| `review.run` | `review/report/v1` |
| `tasks.add` | `tasks/task/v3` |

## JSON

`board where --json <kind>` prints `board/where-report/v1`, which is not
frozen yet. Its `data` holds `kind`, `type`, `folder`, `unfilled`,
`projects`, `writer` (the `plugin` and `capability`, or null) and `command`.
For a kind with no type, `type` is null, `prefix` names the type prefix this
board holds no schema for, if any, and `folder`, `unfilled`, `projects` and
`find` say where its files sit and what to run.

## Examples

```sh
board where decision
board where question --project board
board where handoff
```
