# tasks

A plugin built into Board for tasks: what can be started now, the trees that
tasks make, the owner's focus and the ranked queue, and every write to a
task. Each schema's descriptions hold the meaning of every field, and
`board tasks <capability> --help` describes every flag.

## Records

| Type | Where | What it holds |
| --- | --- | --- |
| `tasks/task/v3` | a Markdown file under a `tasks/` folder, such as `/tasks/write-the-plan.md` | one task |
| `tasks/task/v2` | the same | a task not yet migrated, without `refs` and with `kind` |
| `tasks/focus/v1` | `/focus` | the owner's focus in their words, and the goals that rank tasks |
| `tasks/queue/v1` | `/queue` | the tasks in the order to do them, each with its goal and why |
| `notes/repo/v1` | `/notes-repo` in a notes repo | which GitHub repositories its tasks are about |

```markdown
---
$type: tasks/task/v3
title: Write the plan
status: open
context: [/projects/board.md]
due: 2026-10-30
defer: not-this-week
after: [/tasks/agree-scope.md]
tags: [errands]
reviewed: 2026-10-25
owner: {"program": "claude-code", "session": "local_7f3a2b1c-0d9e-4f8a-b7c6-5d4e3f2a1b0c"}
parent: /tasks/ship-the-release.md
refs: [/exchange/sent/20261122T0329Z-lead-scope.md]
---
The plan covers ...
```

- `context` names the records the task belongs to, such as its project. A
  record outside the task's repo is stored as a foreign ref, a
  `/foreign/<slug>` record in the task's repo
  (docs/architecture/records/foreign.md).
- `tags` say where the task can be done, such as `errands`.
- `after`, `parent`, `brief` and `refs` name files in the task's own repo.
- `defer` is a date, a moment with its offset, or a horizon counted from
  `reviewed`: `not-today` (1 day), `not-this-week` (6), `soon` (20) or
  `someday` (90). A horizon without `reviewed` hides nothing.
- `from_hour` is the hour of the person's day the task is open from. An hour
  before `day_start` falls on the next date.
- `repeat` is `daily`, `weekdays`, `weekly-mon`, `monthly-31` or
  `annually-02-29`; a day the month lacks is its last day.
- `id` and `pinned` are written by the app that edits notes, and ignored.

A task's file name is set from its title by `add` and never changes, so every
reference to it keeps working. Board refuses a path that is not ASCII from a
plugin, so `add` refuses a title with a letter such as `é`.

## Repos

A board's tasks are in its own tree, `/`, and in each **notes repo** it
mounts: a mount whose root holds `notes-repo.json`. `covers` in that record
lists GitHub repositories as `owner/name` or `owner/*`, and `personal: true`
marks the repo that takes what no other covers.

`--repo` names one repo. Otherwise the remote, from `--remote` or the
caller's `origin`, chooses: a read covers `/`, the personal repo and each repo
that covers the remote, and `add` writes to the one that covers it, else the
personal one, else `/`. Without a remote a read covers every repo. One clone
reached through two mounts counts once.

Every call reads a repo at the commit its mount pins, and no call but `sync`
fetches or pushes. A write commits in the repo's clone and moves the pin.

- `sync` runs `board sync` in the clone of each notes repo in scope, then
  `board mount update` here. Each may take 10 seconds. A repo that fails is
  listed with Board's code and the others go on. `--push false` fetches and
  merges alone.
- A write to a task whose file changed in the clone since the pinned commit,
  or holds an edit that is not committed, is refused with
  `board::mount::stale` and writes nothing. A task added to the clone since
  then is not found. Run `sync`, after committing the edit, and run the call
  again.
- The first write to a notes repo also brings the schemas in its
  `.board/types/` up to date, in the same commit. Until then Board judges the
  repo's tasks by the schemas it holds, and a read leaves out a task they
  refuse.

## Reading

- `available` lists open tasks in sections of at most 100, each with its
  `total`: `available`, which can be started now; `due_soon`, due within 7
  days or overdue; `stale`, neither available nor deferred and not reviewed
  for 14 days; `held`, those the owner given holds that are not available;
  and `without_context`, whose first 20 are named.
- `--context <record>` keeps a task whose `context` names the record, itself
  or through a foreign ref, or names a project whose chain of parents reaches
  it, and a task stored under the record's folder. `--tag` keeps the tasks
  with a tag. `--session`, `--program`, `--person` and `--agent` name an
  owner, and keep the tasks that owner or nobody holds.
- `tree --path <task>` lists a task with every task under it, in every
  status, and `tree --root true` every top-level tree of the repos in scope.
- `next` reads `/queue` and lists the first 5 tasks, or `--limit`, that are
  open, unblocked, undeferred and held by nobody, each with its rank, goal
  and why. `skipped` counts the others. A board without `/queue` is refused
  with `tasks::next::no_queue`.

A task waits on each task in its `after` that is not done, and on the open
tasks nearest under it, so a parent is available once everything under it is
finished; nothing closes it on its own. `blocked_by` lists what it waits on. A
link to a task in another repo is listed in `cross_repo` and not followed. A
loop of parents is cut at its first path, which `cycles` lists. A file that is
no readable task is left out; `board check` names it.

`available`, `tree`, `next`, a `move` to a parent and an `add` with one read
every task of the board and its mounts, also with `--repo`. Board hands a
plugin at most 32 MiB, which about 40,000 tasks fill when two mounts hold one
clone at different commits, and the call is then refused with
`tasks::board::refused` and `board::plugin::run_host_data` or `run_memory` in
`code`. Run it in the notes repo's clone instead, as `board -C <clone> tasks
available --repo /`. `tree` lists at most 63 levels; give the `--path` of a
task further down.

## Writing

Each write rewrites only the lines of the fields it sets and keeps every other
byte. A field whose value is not on one line is refused with
`tasks::task::not_plain`. Each but `move` sets `reviewed` to the person's
today.

- `add` needs `--title` and at least one `--context`, and refuses without one
  as `tasks::add::no_context`. `--repo /` needs `--reason`, which is printed
  in `about` and stored nowhere.
- `edit` replaces the body with `--text`, the contexts with `--context`, or
  both.
- `claim` sets `owner`, and refuses a task another owner holds. Two owners
  that each name a session are one when the sessions match.
- `done` marks a task done. A task with `repeat` stays open, deferred to its
  next occurrence after the date its `defer` ends; an `ephemeral` one never
  comes back for a day before today. `done` on a done task writes nothing and
  answers `outcome: already_done`.
- `defer --until` takes a date or a horizon, and writes the date it ends.
  `drop` marks a task dropped, and `reviewed` only sets `reviewed`.
- `move` sets `parent`, or clears it with `--parent none`, and refuses a loop.
- `ref` adds a file of the task's own repo to `refs`, or removes one.
- `migrate` lists the v2 tasks with the v3 record each becomes, and `--yes`
  rewrites them, 500 to a commit. A repo that refuses is listed with its code,
  and the others land. A v2 project task refuses the run with
  `tasks::migrate::project_task`.

`claim`, `done`, `defer` and `drop` refuse a finished task with
`tasks::task::finished`. No call clears `owner`.

## Code

`plugin.json` declares the capabilities and the `board` commands the plugin
runs, and `main.star` names each one's function. `repos.star` finds and routes
to repos, `read.star` builds the trees, `sweep.star` holds the reads,
`write.star`, `add.star`, `migrate.star` and `sync.star` the writes, and
`context.star`, `dates.star` and `lines.star` the rules they share. The tests
are in `crates/board-cli/src/tests/built_in/tasks/`.
