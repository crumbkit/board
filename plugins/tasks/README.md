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
  (docs/architecture/records/foreign.md). The folder beside a record, such as
  `/projects/garden`, names the record. A project's folder without one is
  refused with `tasks::context::no_record`, whose hint writes the record.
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
personal one, else `/`. Without a remote a read covers every repo. `add` in a
git repository that has no `origin`, other than the board's own, is refused
with `tasks::repo::origin_unread`, and `--repo` or `--remote` names the repo.
So is `add` in a bare repository, and wherever git cannot say which
repository the caller is in; only a directory in no repository goes on
without a remote. `add` without `--repo` is refused with
`tasks::repo::invalid_record` while the `notes-repo.json` of this board or of
a mount it can read does not parse or is a link or symbolic link to nothing,
since that repo may cover the remote. One clone reached through two mounts counts once.

Every call reads a repo at the commit its mount pins, and no call but `sync`
fetches or pushes. A write commits in the repo's clone and moves the pin.

- `sync` runs `board sync` in the clone of every notes repo this board
  mounts, wherever the caller is, then `board mount update` here. `--repo` or
  `--remote` chooses fewer, and is refused with `tasks::sync::no_repo` when it
  chooses none. Each command may take 10 seconds. When a repo fails the others
  go on, and `sync` is then refused with `tasks::sync::failed`, whose fields
  list the repos in `failed`, with Board's code, and in `synced`. `--push
  false` fetches and merges alone.
- The clones sync at the same time, up to 8 at once, and the mounts then
  move one by one. A clone whose last fetch was under 30 seconds ago, named
  the remote-tracking commit and left nothing to push is not fetched again,
  and `fresh` lists it. A task pushed from elsewhere in those 30 seconds is
  read by the next `sync` after them; `board sync` in the clone fetches at
  once.
- A clone that lacks the commit its mount names is synced too. That is the
  state when another computer wrote a task and this board arrived here before
  the notes did. The mount moves once the clone holds the commit. While the
  remote lacks it too, the repo fails with `board::mount::commit_missing` and
  the mount stays.
- `sync` lists in `unreadable_repos` each mount that it cannot repair, with
  the command that does, and does not fail for it: a mount without a clone on
  this computer, which may or may not be a notes repo, and a repo that only a
  mounted board mounts. `--repo` with one is refused with
  `tasks::repo::unreadable`.
- A notes repo that only a mounted board mounts is synced from that board,
  since no call here can move its mount. `board sync` pushes this board's own
  tree.
- A write to a task whose file changed in the clone since the pinned commit,
  or holds an edit that is not committed, is refused with
  `board::mount::stale` and writes nothing. A task added to the clone since
  then is not found. Run `sync`, after committing the edit, and run the call
  again.
- The first write to a notes repo also brings the schemas in its
  `.board/types/` up to date, in the same commit. Until then Board judges the
  repo's tasks by the schemas it holds, and a read lists a task they refuse in
  `unreadable`.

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
  and why. `skipped` counts the others, and `unreadable` names those that
  cannot be read. A board without `/queue` is refused
  with `tasks::next::no_queue`.
- `dated` lists the open tasks that today, the person's local date, brings:
  `came_back`, whose defer ended after `--since` and on or before today;
  `due_today`; and `overdue`, due before today. `--since` is yesterday when
  left out. A date after today is refused with
  `tasks::dated::since_after_today`, and one that is not a real date, such
  as 2026-02-30, with `tasks::dated::since_not_a_date`. A horizon ends its
  days after `reviewed`, and never without it; a moment ends on the
  person's local date of it, by their UTC offset and `day_start`. A task is
  listed once, in the first of `overdue`, `due_today` and `came_back` that
  holds it, and a due task is listed while its defer hides it.
  `unreadable` names the tasks that cannot be read, such as one whose due
  is not a date, as `available` does.

A task waits on each task in its `after` that is not done, and on the open
tasks nearest under it, so a parent is available once everything under it is
finished; nothing closes it on its own. `blocked_by` lists what it waits on. A
link to a task in another repo is listed in `cross_repo` and not followed. A
loop of parents is cut at its first path, which `cycles` lists.

`unreadable` in `available` and `tree` counts the tasks of the repos read that
are left out because their schema refuses them or a field holds what the
plugin cannot read, and names the first 20 with the code. A file whose
frontmatter does not parse has no type, so it is no task to these two; `board
check` names it.

A reference that Board cannot follow, such as a link whose target was deleted,
a path through a mount Board cannot read, or a path with `..`, names a task
that is not there: a `parent` is left out, and an `after` still blocks. This
holds also in a notes repo whose own task schema does not check references. A repo whose `notes-repo.json` cannot be read is listed for every
remote, since it may cover it.

`unreadable_repos` in `available`, `tree --root true` and `next` names each
notes repo that Board cannot read, whose tasks are missing from the answer,
with Board's code and the command that repairs it. It asks the clone on this
computer whether a mount is a notes repo, or a board that mounts one. A mount
without a clone, and one whose pointer is malformed, may be either, so it is
named. `add` is refused with
`tasks::repo::unreadable` when such a repo would take the task.

`available`, `tree`, `next`, a `move` to a parent and an `add` with one read
every task of the board and its mounts, also with `--repo`. Board hands a
plugin at most 32 MiB, which about 40,000 tasks fill when two mounts hold one
clone at different commits, and the call is then refused with
`tasks::board::refused` and `board::plugin::run_host_data` in `code`. A call's
memory has no cap, so a very large board can instead exhaust memory and end
the command. Run it in the notes repo's clone instead, as `board -C <clone> tasks
available --repo /`. `tree` lists at most 63 levels; give the `--path` of a
task further down.

## Writing

Each write rewrites only the lines of the fields it sets and keeps every other
byte. A field whose value is not on one line is refused with
`tasks::task::not_plain`. Each but `move` sets `reviewed` to the person's
today.

- `add` needs `--title` and at least one `--context`, and refuses without one
  as `tasks::add::no_context`. Its hint names `plugin enable projects` when
  the board does not run projects, `projects new` when it holds no project,
  and `projects list` otherwise. `--repo /` needs `--reason`, which is
  printed in `about` and stored nowhere.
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
are in `crates/board-cli/tests/built_in_tasks/tasks/`.
