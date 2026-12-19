---
name: tasks
description: 'Checks for an open task that covers a bug or feature, then claims and closes it. Use it before that work, to add a task, or when the person asks to sweep or go through their tasks or to-do list.'
---

# tasks

Keep the person's tasks. Before you start work on a bug or a feature, check
whether an open task already covers it. When the person asks, walk them
through their tasks, one task per message, and act on each answer. The person
may be on a phone, so keep each message short.

## Before you start work

1. Run `board -C <board> tasks sync`. It fetches and pushes every notes repo
   the board mounts, and no other call does. On `tasks::sync::failed`, the
   tasks of each repo it names may be old, and their changes stay here.
   Then run, from the repository you work in,
   `board -C <board> tasks available`, which shows only the tasks that are
   ready, and `board -C <board> tasks tree --root true`, which lists every
   task in every status. Look for an open task that covers the work.
   To find tasks by their words, run
   `board -C <board> search 'type:task <words>'`, which lists the matching
   tasks of every status with their paths and titles. Search finds a
   Markdown task only by its title and other frontmatter fields, never by
   the prose under them, so use words from a title, and read the tree
   before you add a task that search did not find.
2. When one does, claim it with
   `tasks.claim --path <path> --session <your session's local_ id>` and
   finish it with `tasks.done --path <path>`. When another session holds
   the task, stop and tell the person.
3. When none covers the work, add one with
   `tasks.add --title '<title>' --context <record>`.
4. When the work goes through a workflow, start its change with
   `workflow.start --task <path> --workflow <workflow>`.
5. Close the task with `tasks.done --path <path>` when the work it names is
   committed, then run `board -C <board> tasks sync`, which pushes it. When
   you are told not to push, leave that out: the commit stays in the notes
   clone until the next sync.

## Sweep

1. Run `board -C <board> tasks sync`, then `board -C <board> tasks available`,
   from the repository you work in. Add `--tag <tag>` when the person names a
   place, such as `errands`, and `--context <record>` when they name a
   project. Tell the person once, in a line each, when a repo did not sync,
   `cross_repo` is not empty, `unreadable` names a task or
   `unreadable_repos` names a repo, whose `help` says what repairs it.
2. Sweep `due_soon`, then `available`, then `stale`. Show a task once, even
   when two sections hold it. When a section's `total` is more than its
   tasks, say how many were left out.
3. For each task, send one message: its title, its repo, and only those of
   `due`, `defer`, `blocked_by` and `waiting` that are non-empty, non-zero or
   non-null. Then offer numbered choices, so one digit answers:
   1. Done: `tasks.done --path <path>`.
   2. Tomorrow: `tasks.defer --path <path> --until not-today`.
   3. Later: offer 1. not-this-week, 2. soon, 3. someday, or 4. a date
      `YYYY-MM-DD`, then `tasks.defer --path <path> --until <answer>`.
   4. Drop: `tasks.drop --path <path>`.
   5. Edit: see below.
   6. Keep: `tasks.reviewed --path <path>`, which a stale task needs to leave
      the stale section.
4. The sweep is complete when every task listed has an answer, or the person
   stops. Run `board -C <board> tasks sync`, then say how many were done,
   deferred and dropped.

To add a task, run
`board -C <board> tasks add --title '<title>' --context <record>` with the
fields the person gives; `tasks add --help` describes each flag. `--context`
names each record the task belongs to, such as `/projects/garden.md`, and the
call is refused without one; `board projects list` lists the projects. A task
the person should see on another device goes to the personal notes repo, such
as `--repo /repos/personal`, and reaches it with `tasks sync`. Use the board's
own tree, `--repo /`, only for tasks that belong with the board, such as queue
items. Read `about` in the output, which says where the task went. To point
someone else at a task in a shared board, give the task's path and name the
board that holds it.

To give tasks in `without_context` a context, run
`tasks.edit --path <path> --context <record>` for each.

## What to do next

When the board ranks its work, `board -C <board> tasks next` lists the first
tasks of `/queue` that can be started now, each with the goal it advances and
why it ranks there. `--context <record>` keeps one project's. On
`tasks::next::no_queue` the board ranks nothing; use `tasks available`.

## What today brings

`board -C <board> tasks dated --since <date>` lists the open tasks that came
back after `<date>` because their defer ended, those due today and those
overdue. Give the date you last asked as `<date>`, so nothing that came back
in between is missed; without `--since` it lists only today's.

## Sweep as a lead

An agent that coordinates other agents keeps the work it owes in tasks, not in
its conversation, which forgets in a busy period. Use one id for yourself,
such as your session's `local_` id as `--session`, in every call.

1. At the start of each turn, run `board -C <board> tasks sync`, then
   `board -C <board> tasks available --session <your id>`. `held` lists
   your tasks that wait, and `available` the ones you hold or may take.
2. Before you start a task, run
   `board -C <board> tasks claim --path <path> --session <your id>`.
   On `tasks::task::held`, another owner has it; take another task.
3. When a turn leaves work owed, add a task for it with `tasks.add` and claim
   it. Never hold owed work only in the conversation.
4. Finish a task with `tasks.done`, or `tasks.drop` when it is no longer owed,
   and end the turn with `tasks.sync`.
5. Now and then, run `board -C <board> tasks available` without
   `--session`. A task held by a session that has ended is hidden from every
   other owner's sweep. Hand each one on by changing its `owner` line, as
   Edit below says.

## Keep a project tree

Each task has at most one `parent`, so the work forms a tree, and a parent
waits on the open tasks under it. A project is a record at
`/projects/<name>.md` that lists its root tasks; start one with `board
projects new` (the projects skill), never with `tasks add`, which refuses
`--kind project` with `tasks::add::project_kind`.

1. When agreed work belongs to a larger goal, add it under that goal:
   `tasks.add --title '<title>' --context <project> --parent <path>`, with the path as
   `tasks.tree` lists it, and `--brief <path>` when it has a brief.
2. A task that needs a project another task holds lists the project in
   `after`. Never give a task a second parent.
3. Reshape the tree with `tasks.move --path <task> --parent <task>`, or
   `--parent none` to make it top-level. The task's path never changes, so
   no reference breaks. On `tasks::move::cycle`, choose a parent outside the
   task's tree.
4. See a project whole with `tasks.tree --path <path>`, or every tree with
   `tasks.tree --root true`. When `blocked_by` of a parent is empty, every
   task under it is finished: mark it done.
5. A task names the records and files it depends on in `refs`, never as
   paths in its body: `tasks.ref --path <task> --add <path>`, and
   `--remove <path>` to drop one. A ref names a file in the task's own
   repository only. A record in another board goes in the task's context
   instead.

## Edit

`tasks.edit --path <path> --text '<new body>'` replaces the body, and
`--context <record>`, given once for each, every context. For any other field:

1. Run `board -C <board> --json get <path>`, which gives the task's `text`
   and `blob`.
2. Change the text as the person says, keeping the frontmatter valid.
   Change `refs` with `tasks.ref` instead.
3. Write it with `board -C <board> put --batch`, one JSON line on stdin:
   `{"path": "<path>", "expect": "<blob>", "text": "<new text>"}`. When
   the write is refused as stale, do what the message says, then go back to
   step 1 once.
4. Run `tasks.reviewed --path <path>`, which sets `reviewed`.

## Refusals and results

A refusal's or warning's message names its next step. In a sweep, tell the
person a code once and go on to the next task. These need judgement:

- `board::mount::stale` or `board::put::stale`: the task changed since the
  board read it. Run `tasks.sync` and call again once, then tell the person.
- `tasks::task::not_plain` or `tasks::task::not_task`: offer Edit.
- `tasks::repo::origin_unread`: give `--repo` for the repo the task is about;
  ask the person when you cannot tell.
- `tasks::repo::unreadable`: the tasks of that repo are missing here. Run the
  command that the hint gives, then call again.
- `tasks::add::no_context`: choose the project the work belongs to; ask the
  person when none fits.
