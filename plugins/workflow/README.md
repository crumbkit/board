# workflow

A Board plugin, shipped as the Starlark folder `plugins/workflow/`, that
keeps workflows as records and hands an agent the brief for one step of one.
It has no gates, hooks, runner or mods: it writes down where a change is and
what the next actor should do, and nothing else.

Run `board plugin enable workflow` in a board. This writes the schemas the
plugin ships to `.board/types/`. The plugin was once two plugins, `changes`
and `github`, and declares both as former names, so a board whose `plugins`
list names either reaches it, and `board call changes.list` runs
`workflow.list`. It ships every `changes/*` and `github/*` schema those
plugins shipped, unchanged, so their records still validate. A call of a
capability those plugins offered that no longer exists, such as
`board call github.push`, is refused saying it was removed in release 0.2.0
and what replaces it.

## Records

A workflow is a `workflow/workflow/v1`, usually at `/workflows/<name>`:

```json
{
  "$type": "workflow/workflow/v1",
  "title": "Development",
  "applies_to": ["/projects/board"],
  "execute": true,
  "steps": [
    {"name": "plan", "actor": "owner", "brief": "Plan {task} as {change}."},
    {"name": "build", "actor": "agent", "brief": "Build {change} on {branch}."}
  ]
}
```

- `steps` lists at least one step. Each `name` is a slug, unique in the
  workflow, and never `done` or `dropped`. `actor` is `agent`, `owner` or a
  person's record path. `brief` is the text the actor gets.
- `applies_to` names the records the workflow applies to. `execute: true`
  marks it as their execute workflow.

A change is a `changes/change/v3` at `/changes/<name>`. It names its
`workflow`, its `task`, its current `step` (a step's name, `done` or
`dropped`), `links` such as a branch or a pull request, the `notes` made at
each step, and when it `started`.

## Capabilities

- `start --task <path> --workflow <path> [--name <slug>] [--link k=v]`
  writes a change at the workflow's first step. The name defaults to the
  task's title as a slug. It refuses `workflow::start::no_task`,
  `no_workflow`, `bad_workflow` (no steps, or a step named twice), `exists`
  and `bad_link`, and writes nothing.
- `brief --change <path> [--step <name>]` prints the step's brief. Its first
  line is `board-brief: /changes/<name>`. `{task}`, `{change}`, `{step}`
  and `{<link key>}` in the step's text are filled in; any other `{...}`
  stays. The task, the links sorted by key, the notes made at the step and
  the `workflow next` command follow. It refuses `no_change`, `finished`
  and `no_step`, which names the workflow's steps.
- `next --change <path> [--to <step|done|dropped>] [--stay] [--note <text>]
  [--link k=v]` moves the change to the next step, or past the last to
  `done`. `--stay` keeps it at its step, to add a note or a link. A note is
  recorded at the step being left, by the calling session when Board knows
  it. The write expects the change as it was read, so when another `next`
  moved it first this one is refused and the first move stands; run it
  again.
- `list [--context <path>]` lists the open changes, each with its step, the
  step's actor and the holder: the latest note at the current step. With a
  context, only changes whose task sits under the context or references it.
- `list --workflows [--context <path>]` lists the workflows. With a context,
  only those whose `applies_to` names it or that are stored under it, and
  `execute` marks the one that runs it: the board's own record first, then
  a mounted board's, then one stored under the context. When the context is
  a mounted board, that board's own workflow comes before one in a
  repository mounted inside it.
- A context and a reference match when they lead to the same place,
  whichever of them runs through a link.
- Either `list` leaves out a change or a workflow that its schema refuses
  and names it in `warnings`. A record whose only fault is a reference that
  does not resolve is still listed.

A mounted board's record names paths from that board's root, so its
reference reaches the context below the board's mount, a mounted change
follows the workflow and the task of its own board, and a person who acts on
a mounted workflow's step is given by the path here. A record that names
a target outside its board through a foreign ref reaches the target's path
in this board.
