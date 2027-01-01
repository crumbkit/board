# workflow

A Board plugin, shipped as the Starlark folder `plugins/workflow/`, that
keeps workflows as records and hands an agent the brief for one step of one.
It has no gates, hooks, runner or mods: it writes down where a change is and
what the next actor should do, and nothing else.

Run `board plugin enable workflow` in a board. This writes the schemas the
plugin ships to `.board/types/`. The plugin was once two plugins, `changes`
and `github`, and declares both as former names, so a board whose `plugins`
list names either reaches it, and `board call changes.list` runs
`workflow.list`. It ships the active `changes/*` and `github/*` schemas so
existing records validate. A call of a capability those plugins offered that
no longer exists, such as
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

- `approval`, optional, is how `approved` judges a change approved on this
  workflow: `window_hours`, how long a change stays moving after its newest
  activity, and `releasers`, the Actors who may release one. A releaser
  matches a release whose `by` holds every field the releaser gives, such
  as `{"person": "ana"}`. Without `window_hours` no change stalls for lack
  of activity; without `releasers` anyone may release.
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

## Approvals

An approval record is a `changes/approval/v2`, or an older `changes/approval/v1`, at
`/changes/<name>/approvals/<stamp>-<hex>`. Its `kind` is `approve`,
`withdraw`, `release` or `reopen`; it holds `at`, `by`, and `why`, which
every kind but `approve` needs. An `approve` also holds `plan`, the plan
record, `plan_blob`, the plan's git blob when approved, `through`, a step of
the change's workflow or `done`, the owner's `words`, and either `source`,
the answer or decision that holds the words, or `relayed_by`, the session
that passed on a message that held them. A `reopen` holds `reverses`, the
record it undoes; any kind may hold `reverses` to correct an earlier record.

The current approval is derived on every read and never stored. Records sort
by `at`, then path. Walking from the newest, a record is void when a later
record that is not void reverses it. The newest record that is not void and
is an `approve`, `withdraw` or `release` decides: `approve` means approved
through its step; `withdraw` and `release` mean not approved. A reopen voids
only its target, so the approval before a release counts again. When the
deciding record shares its `at` with another record that is not void, the
change is stalled as `simultaneous` until a later record settles it.

A change that is `done` or `dropped` is never listed, whatever its approval
records say. An approved change is `reached` when its step is at or past
`through`. Otherwise it is `stalled` with a cause when its deciding records
share a time (`simultaneous`), its plan's blob differs from `plan_blob`
(`plan_changed`), or someone the policy's
`releasers` do not list ended its approval (`release_unlisted`). A record
ends an approval when it is the deciding `withdraw` or `release`, or when it
reverses an `approve` newer than the deciding record. Else it is `moving` when its
newest activity, its `started`, a note, or an approval, reopen or stop
record, falls within the workflow's window, or when an open question's
`refs` or `blocks` names it, as `plans.open` lists them, or as the caller
passes them in `asked`. Anything else is
`stalled` as `no_activity`. Nothing is refused for the policy; the board's
owner acts on what `approved` reports.

- `approve --change <path> --plan <path> --through <step|done> --words
  <text> (--source <answer|decision> | --relayed_by <local_ id>) --after
  <record|none>` records an approval.
- `withdraw`, `release` and `reopen-approval --change <path> --why <text>
  --after <record|none>` record the other kinds; `reopen-approval` also
  takes `--reverses <record>`, and the others may.
- Every write takes `--session`, `--person` or `--agent` for who acts, and
  `by` also names the calling session when Board knows it and `--session`
  is not given. It refuses
  `workflow::<capability>::no_author` when no one is known. Each refuses
  `workflow::approval::moved` when `--after` does not name the change's
  newest approval record, or `none` when it has some. `at` is now, or one
  second after the newest record when that is not earlier, so records
  written in turn never share a time. `approve` refuses `no_step`,
  `no_plan`, `bad_source` and `no_source` (neither or both of `--source`
  and `--relayed_by`); `reopen-approval` refuses `no_record` when
  `--reverses` names no record of the change.
- `approved [--stalled] [--format markdown] [--asked <path>]...` lists each approved change,
  oldest approval first, with its `step`, `through`, the `approval` in
  force, `approved_at`, `active_at`, `state` and `cause`. `stalled` counts
  the stalled ones; `--stalled` lists only them. `--format markdown` also
  gives the list as Markdown in `markdown`, a backlog to read or publish.
  An approval record or change that its schema refuses is named in
  `warnings`. `--asked` gives the paths the open questions name, so a
  caller that has read them, such as `plans.waiting`, spares the read of
  `plans.open`.

A mounted board's record names paths from that board's root, so its
reference reaches the context below the board's mount, a mounted change
follows the workflow and the task of its own board, and a person who acts on
a mounted workflow's step is given by the path here. A record that names
a target outside its board through a foreign ref reaches the target's path
in this board.
