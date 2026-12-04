# changes

A Board plugin, built into Board as `crates/board-plugin-changes`, that walks an agent through one change to a mounted
repository, from its plan to its pull request, and gathers every record the
change produces. SKILL.md holds the procedure; each flow's phases hold
their own instructions, which `next` returns.

## Records

`changes/change/v2` at `/changes/<name>.json` holds the change, the flow it
follows and its phase. The records it owns sit in `/changes/<name>/`: its
plans, a prototype's record and its understanding checks. Git history holds earlier phases.

```json
{
  "$type": "changes/change/v2",
  "title": "Let a suite declare a timeout",
  "mount": "/repos/board",
  "flow": "/flows/development/3f2a9c0de1b47a65",
  "phase": "build",
  "suite": "/suites/board-gates",
  "surfaced": ["/repos/notes/tasks/retry.md"],
  "route": "owner",
  "plan": "/changes/suite-timeout/plans/20261101T120000000000Z",
  "task": "/repos/notes/tasks/suite-timeout.md",
  "head": "a3f9c0d",
  "tickets": ["/jira/acme/ACME-123"],
  "pulls": ["/gh/octo/widgets/pulls/7"]
}
```

- `title` and `phase` are required. `mount` is left out for a change on
  the board itself, which `start --mount /` starts.
- `flow` references the version of the `changes/flow/v1` the change
  follows, at `/flows/<name>/<version>`, taken when it started or last
  reflowed. "Flows" below says how versions are stored. A prototype follows
  no flow and has none. A change written before versions references its
  own copy at `<path>/flow` until `migrate --flows true` replaces it.
- `phase` is a phase of the flow, `done`, or `dropped` to end a change
  early. `paused` holds a change taken out of `build` to free its place
  under the WIP limit.
- `suite` references the `runs/suite/v1` whose runs the `run` check
  counts. `start --suite` or the repository's contributing docs set it, and
  `attach --suite` changes it.
- `surfaced` lists the open tasks, decisions and evals on the mount when
  the change started, which the `considered` check reads.
- `stop`, when set, says where the active run of the change stops, in
  place of the flow's `stop`. `run` sets it; "Runs" below says what it
  holds back and what clears it.
- `mount` references the repository's `board/mount/v1` record, and `plan`
  the change's current `changes/plan/v1`, which `changes.plan` sets to
  the plan it writes. `board check` reports a reference
  that reaches nothing (`board::ref::dangling`) or a record of another type
  (`board::ref::wrong_type`).
- `tickets` references the `jira/issue/v1` or `github/issue/v2` records the
  change works on, and `pulls` its `github/pull/v2` records. The jira and
  github plugins write those records; `board github ref --ref
  owner/repo#number` writes a GitHub one. Both lists still accept a
  `github/issue/v1` or `github/pull/v1`, which a change written before
  `board github migrate --apply` names, but the plugin reads only v2, and
  `attach` accepts only v2. A stored flow version whose check names a v1
  type counts the v2 record that replaced it, through one table in
  change.rs, `same_kind`. `board refs <ticket>` lists the
  changes that reference a ticket.
- `task` references the `tasks/task/v2` or `tasks/task/v3` the change does. `start` always
  sets it; the development flow's `task` check needs it.
- `head` is the commit under test and review.
- `touched` is the UTC day, `YYYY-MM-DD`, on which `start`, `run`,
  `attach`, `advance`, `plan`, `resume`, `reopen` or `prototype` last wrote the change. The WIP
  limit reads it. `sync`, `drop`, `pause` and `verdict` leave it as it is.
- `over_limit` is the reason given for the latest move into `build` past
  the WIP limit, which `pr` puts in the pull request body.
- `merge_commit_url` is the merge commit's GitHub page, which `sync` sets
  when the pull request merged. `dropped_reason` is why the change was
  dropped, which `sync` and `drop` set. `next` shows both.
- `route`: `owner` (nobody else owns a CODEOWNERS pattern), `ask-first`
  (someone else does) or `unowned` (no CODEOWNERS pattern names anyone).

`changes/plan/v1` at `/changes/<name>/plans/<stamp>.json`, beside its text
at `<stamp>.md`. The plan the change's `plan` names is its current plan,
and every reader of the plan, the gates and `brief` among them, reads
that one record.

```json
{
  "$type": "changes/plan/v1",
  "text": "/changes/suite-timeout/plans/20261101T120000000000Z.md",
  "uses": ["/repos/board/STANDARDS.md", "/rules/pair-refusals", "/evals/board-standards-selection"],
  "paths": ["/repos/board/plugins/changes/**", "/repos/board/docs/plugins.md"],
  "records": ["/suites/board-tests/runs/20261025T101500Z-a3f9"],
  "considered": [{"records": ["/plans/old-timeout"], "why": "It sets the deploy timeout."}],
  "owed": [{"rule": "/rules/board/docs-owed", "why": "The docs sweep follows the release."}],
  "answers": {"ux": "none", "data": "stored", "lifecycle": "none"}
}
```

- `text`, each of `uses` and each of `records` are references. `uses`
  names the standards documents, rules, decisions, evals and other
  changes the plan relies on.
- `paths` holds the files and SQLite `GLOB` patterns, by logical path, that
  the change will edit, in which `*` also matches `/`. A build change's plan
  always has them; a prototype's plan has none.
- `file`, for a plan kept in a repository file, holds the file's logical
  path under the change's mount and the git blob id it held when the plan
  was sent, as `{"path": "/repos/inbox/docs/plans/suite-timeout.md",
  "blob": "<40 or 64 hex digits>"}`. `text` then names a two-line note
  that names the file and the blob. See "A plan kept in a file".
- `lifecycle` names the change's `changes/lifecycle/v1`, which
  `changes.lifecycle` sets and a revised plan keeps while Board still reads a
  `changes/lifecycle/v1` there. It is left out when the change has none.
- `records` lists the runs, reviews, decisions and other records `attach
  --ref` attached while this plan was the change's plan. A revised plan
  starts with the `records` of the plan it replaces, in order, and that
  earlier plan record is left as it was. The records a change owns
  are those every one of its plans lists.
- `considered`, left out when empty, holds the surfaced records the plan
  read and does not rely on: each group is `records`, one or more
  references, and `why`, the reason in words.
- `owed`, left out when empty, holds the obligations the change leaves for
  later: each is `rule`, the path of a `rules/rule/v1`, and `why`. A plan
  written before the rename names the rule `control`, and a path under
  `/controls/` or a `controls/control/v1` reads as its `/rules/` form.
  `board check` does not follow `rule`, because an obligation is deleted
  once its work is done and a plan snapshot never changes. `plan` checks the
  path when it writes it: a record that is missing is left out with the
  warning `changes::ref::dangling`, and an owed path that is no rule is
  `changes::ref::wrong_type`. A plan's text
  takes no such paths: the `considered` and `obligations` checks read only
  these fields. A `### Considered` or `## Obligations left owed` heading
  earns the output's `warnings` entry
  `changes::plan::considered_in_text`; `plan` still writes the plan.

`changes/prototype/v1` at `/changes/<name>/prototype.json` makes the change
a prototype, and its path names the change. A prototype answers
`question` on branch `proto/<name>` and never lands. `verdict`, one
sentence, ends it in `done` when settled or in `dropped` when abandoned;
`verdict_artifact` is the URL of the artifact version the verdict means.
The change's phase gives the prototype's state, which `open` reports:
`settled` when done, `abandoned` when dropped and `exploring` otherwise.
A change with nothing at `<path>/prototype` is a build change. When
something is there that Board does not read as a prototype record,
whether the change is a prototype is not known: `next`, `advance`, `plan`
and `pr` refuse with `changes::change::degraded`, `open` counts the
change as unreadable, the WIP limit counts it with the prototypes, and
the write guard advises on the builder's edits.

```json
{
  "$type": "changes/prototype/v1",
  "question": "Does a step list read better than a graph?"
}
```

`changes/change/v1` is the shape before flows: it has no `flow`, `suite`,
`surfaced` or `stop`, and its phase is one of the development flow's.
Every capability reads it as a change on the shipped development flow,
whose suite the repository's contributing docs name, and writes it back as
v1. `reflow` and `attach --suite` refuse it with
`changes::change::not_migrated`; `migrate --apply true` rewrites it as v2.

`changes/attempt/v1` at `/changes/<name>/runs/<stamp>` records one attempt of an
agent that `run` started (the type was `changes/run/v1` before; `migrate
--attempts true` rewrites those records): the `flow`, the version of the flow the change
followed during the run, the `stop` it was given, the
`program` (the file name of argv[0] when it is a slug, never the
arguments), `started` and `ended` in UTC, the `exit` status, the
`cost_usd` and `duration_ms` the agent reported, the `budget_usd` its brief
gave, `sandbox`, whether it ran in a throwaway copy, with `change`, the
name of the change it started there, the `phase` the change ended in, the
`reason` it stopped, and `stopped`, the stop record that says why.

`changes/stop/v1` at `/changes/<name>/stops/<stamp>` records why a run
stopped: its `reason` (`reached`, `waiting`, `refused`, `budget` or
`error`), the `phase`, the ids of the blocking checks `missing` there, the
`plans/question/v1` it left for the owner as `question`, and a one-line
`summary`. The agent writes it with `stop`; when the agent exits without
one, `run` writes it.

`changes/reopen/v1` at `/changes/<name>/reopens/<stamp>` records one move
of a change back to `build` for a fix round: its `reason`, the phase it
left as `from`, and `by`, who reopened it. `reopen` writes one each time,
in the same commit as the change, so every fix round's reason is kept.
`next` shows the newest one's reason while the change is in `build`.

`changes/lifecycle/v1` at `/changes/<name>/lifecycle`, beside its text at
`lifecycle.md`, holds the states, events, transition owners and crash points
of what a change creates, stops, replaces, retires, retries, restores or
migrates, in a record of its own so the plan's 3,000-word limit stays what
it is. `text` is the Markdown, at most 1,500 words: the state table (state,
event, next state, owner of the transition, external system touched), the
crash-point list (each point, what is on disk and in each external system
after a crash there, and the recovery) and the invariants the types must
enforce. `doc` is the repository file, by logical path, where the landed
table lives for the next author. `external` names each external system
whose state the lifecycle touches. The builder's brief names the text and
the reviewer reads it.

`changes/understanding/v1` at `/changes/<name>/understanding/<subject>`
records how the owner showed he understands a change's `data` or `ux`.
Each of `questions` holds the `question`, the owner's `answer` in his own
words, and the `design`'s answer, and may say its `kind` (`predict`,
`choose`, `explain` or `edge`) and whether the answers `matches`.
`rechecks` holds the questions asked again after the merge. Each recheck
names its `point`, a slug. The gate reads only the latest recheck of each
point, so a missed recheck stays in the record and passes once a later
recheck of its point matches.

A board that holds understanding checks written before `point` existed
reports them as degraded (`board::record::invalid`), and the land gate's rechecks check misses
them, until each stored recheck has a `point`. Run
`board plugin enable changes`, then give every stored recheck its `point`
in one batch.

The `understanding-check` skill in `skills/understanding-check/` runs the check.

The day of the last sync lives in Board's cache, keyed by the path of the
board's checkout, so the stale warning is per checkout: another clone or
worktree of the board, or a cleared cache, reports `changes::sync::stale`
until a sync runs there. When the cache does not take the day, `sync` and
`migrate` say why in `unrecorded`.

`migrate [--apply true]` rewrites each `changes/change/v1` of the board's
own as a `changes/change/v2`. It keeps the phase, `paused` included, sets
`surfaced` to `[]`, sets `suite` to the suite the mount's contributing docs
name, which a v1 change looked up on every `next`, and points `flow` at the
version of the shipped development flow, whose phases are v1's, writing
that version when the board lacks it; a prototype gets no flow and no
suite. A v2 change
is left as it is, so a second run finds nothing. A change of the shape
before the split of `changes/change/v1` is rewritten from that shape first:
it moves `records` to the plan the change names, a prototype's fields to its
prototype record and a `/changes/sync` day to the cache, and records each
GitHub `pull_request` or `issue` URL through `github.ref`, which needs the
github plugin enabled. Without `--apply` it writes nothing and says what
it would. With `--apply` it writes every rewritten record in one commit,
whose message ends in the trailer `Board-Bulk: migrate changes`.

A dry run and `--apply` both check each rewritten record against its
schema. `left` lists each change and understanding check it leaves as it is, with why:

- a field no shape has;
- a rewritten record that fails its schema;
- a prototype record already at `<change>/prototype` that Board does not
  read, or whose question or verdict differs from the old change's;
- with `page`, a GitHub page that `github.ref` refused, such as one GitHub
  answers with 404. `recorded` lists the github records already written for
  the change's earlier pages; they stay, and the next run uses them.

The rest migrate. A failure of gh itself, such as gh being signed out or
offline, says nothing about the page, so migrate stops with
`changes::migrate::gh_failed` and says to check `gh auth status`. A
refusal from Board itself, such as the github plugin not being enabled,
also stops it. Either stops it before it writes the changes, and the next
run keeps the github records already written.

`migrate --flows true [--apply true]` also replaces each change's own copy
of its flow with a reference to the flow's version. For each
`changes/change/v2` whose `flow` names a record outside `/flows/`, it
writes that flow's version when the board lacks it, points the change at
it, and removes the copy when it sits at `<path>/flow`. Identical copies
share one version. A copy that is not a flow Board reads stays where it is
and is listed under `unreadable` with `changes::flow::unreadable`. A
change whose rewritten record fails its schema stays as it is, with its
copy, and is listed under `left` with the reason. The rest go on. A
`changes/attempt/v1` or `changes/run/v1` that names its flow by name is rewritten to name its
change's version; one whose change follows no version is listed under
`left`. A run that names a copy the migration replaces is rewritten to
name that copy's version. A run whose rewritten record fails its schema
stays as it is and is listed under `left`, and the copy it names stays too.
`migrate --plans true [--apply true]` moves each open change's `Considered`
and `Obligations left owed` sections from its plan's text to the plan's
`considered` and `owed` fields, in a new plan snapshot, and leaves `touched`
as it was. A line that reads as neither paths and a reason nor a label, a path
that reaches nothing, and an owed path that is no rule are listed under
`plan_fields.unread` with `changes::migrate::unread`, and that change keeps
its old plan. A path that exists but is degraded is accepted, so this
migration can run before `plans.migrate` and `evals.migrate`. The commit's
trailer is `Board-Bulk: migrate plans`.
`migrate --attempts true [--apply true]` rewrites each stored
`changes/run/v1` as a `changes/attempt/v1` in place, at the same path, and
lists the paths under `attempts`. A record whose rewrite fails the new schema
stays as it is and is listed under `left`. With `--flows true` too, each run is
written once, with the new type and its flow's version. The commit's trailer is
`Board-Bulk: migrate attempts`, or `migrate flows` with `--flows`. A stored flow
version whose check names `changes/run/v1` keeps working: a records check reads
an attempt of either type.

`board plugin enable` writes the new schemas, and from then on a question or
eval that still holds words in `blocks` or `decision` is degraded and drops
out of `plans.open` and `evals.open`. So apply `plans.migrate`,
`evals.migrate` and `rules.migrate --owed_by true` in the same step as
`plugin enable`, with `changes.migrate --plans true`. Read the dry runs first
on a throwaway copy of the board, where enabling the plugins changes nothing
that anyone else reads.

The output's `flows` holds `applied`, `versions` (the versions written), `changes` (at most 100, with `total` and `truncated`),
`copies` (the count removed), `runs`, `unreadable` and `left`. The commit's
trailer is `Board-Bulk: migrate flows`. A second run writes nothing. Each
board runs its own migration, including a board nested in another.

A v1 change and a migrated one both meet the development flow's gates,
below, which block on more than the gates before flows did:

- leaving plan, `owner-approval` needs a `plans/decision/v1` that the owner
  signed, whose `refs` name the change and whose `decides` names a revision
  of the plan, or an answer that approves the plan, on every route, unless
  the plan answers `ux` none and `data` none. Before
  flows only an `ask-first` change needed a decision, and any decision
  passed, a rejection or an agent's stub included. `considered` is new, and
  passes for a migrated change, whose `surfaced` is empty;
- leaving review, `ui-paths`, `data-paths` and `obligations-settled` are
  new. Before flows the reviewer read the UI-path and data-path rules,
  and no gate read obligations;
- leaving land, `test-sections` is new: the plan needs text under What the
  tests prove and What the tests do not prove.

The build gate's checks were there before flows, under other ids:
`check-run` is now `suite-run` and `recheck` is now `rechecks`, which
reads understanding checks only when the plan answers `data` stored. A review verdict
of `changes` still fails `review`.

## Capabilities

- `start --mount (/repos/<name> | /) --title '<title>' [--task <path> | --task-repo <repo>] [--name <name>] [--handle @<you>] [--flow <name or path>] [--suite <path>]`
  creates the change in the first phase of its flow, and a plan with an
  empty section for each heading the flow's `plan-sections` check names. A
  flow with no such check, such as `small`, gets Problem, Outcome, Out of
  scope, UX and Data. On the development flow the plan also has Failure
  paths, Consumers and Lifecycle. Failure paths has one row per step that can fail: what
  fails, the state it leaves, the recovery, and the order of the check
  against the destructive step it guards. Consumers lists every caller and
  reader of what the change produces or alters, and names the files
  searched. Lifecycle says why nothing changes state, or names the record
  `board changes lifecycle` writes and summarises its states in one line. Give the plan's
  `answers` beside its text: `ux` is none or mockups, `data` is none or
  stored, and `lifecycle` is none or record; each section holds the reason. The plan
  may also answer `gates`: none, tightens or loosens; leaving it out answers none, so
  `changes plan` never refuses a plan for leaving it out. The change points
  at the stored version of its flow, and `start` writes that version when
  the board lacks it. "Flows" below says how the flow is chosen; `flow` in the output
  names it and its phases. `--task` names the task the change
  does, and must be a `tasks/task/v2` or `tasks/task/v3` (`changes::ref::wrong_type`). Without
  it, `start` adds a task titled as the change through `board
  tasks add`, in `--task-repo` or, when that is left out, in the repo the
  caller's git remote routes to. A caller in a git repository with no
  `origin` is refused with `changes::task::unrouted`. It reads `CODEOWNERS`
  (`.github/`, root, `docs/`, the first found) to set the route and list
  `ask_first` patterns. `docs` lists the contributing docs found
  (`CONTRIBUTING.md` at the root, in `.github/` or in `docs/`, and
  `AGENTS.md`). `suite` is `--suite`, a `runs/suite/v1`, or else the first
  inline-code path in the docs that holds one, looked up in the
  repository's own board first; the change stores it. `surfaced` lists, at
  most ten of each with `total` and `left_out`: the open tasks of the notes
  repo that holds the change's task and under `/projects/<mount name>/`,
  the change's own task left out; the decisions under that project or
  whose `refs` name the mount or a path under it, newest first; and the
  evals whose `mounts` name the mount or that sit under the project. The
  change records their paths. `obligations` lists at most ten obligation
  rules on the mount, `<mount>/**`, by `rule`, `summary` and
  `close`, which says how to close that obligation, as `rules.for-paths` gives them,
  and `obligations_left_out` counts the rest; both
  are empty when the rules plugin is not enabled. Refuses an existing name (`changes::change::exists`), a
  repository path holding nothing (`changes::mount::not_found`) and a flow
  neither the board holds nor the plugin ships (`changes::flow::not_found`).
  A flow whose first phase is `build`, such as `small`, starts the change
  there, and `start` checks the WIP limit as `advance` into `build` does;
  `--over_limit '<why>'` goes past it. A flow that cannot run, as "Flows"
  below says, is `changes::flow::invalid`, with each of its `problems`.
  `--mount /` starts a change on the board itself, which edits only the
  board's own records, such as a flow-authoring change. It has no
  repository, so `start` reads no CODEOWNERS, contributing docs, suite or
  obligations on a mount, its route is `unowned`, and `note` says so. Its
  agent runs in the board's root, with no worktree. A flow with a `paths`,
  `run` or `rule-paths` check reads a repository, so `--mount /`
  refuses it with `changes::mount::needs_repository`, naming those checks;
  `reflow` refuses moving such a change to one too.
- `run (--path /changes/<name> | --mount (/repos/<name> | /) --title '<title>' [--task <path>] [--name <name>] [--flow <name or path>] [--over_limit '<why>']) [--through <phase> | --until <phase>] [--inline true] [--budget <usd>] [--sandbox true [--for /changes/<name>]]`
  starts a change as `start` does, or resumes the one at `--path`, sets its
  `stop`, and builds its run brief. "Runs" below says what it does.
- `stop --path /changes/<name> --reason <reason> --summary '<one line>' [--question <path>]`
  writes a `changes/stop/v1` with the change's phase and the blocking
  checks missing there. It leaves the change's `stop` as it is. `--question` must be a `plans/question/v1`
  (`changes::ref::wrong_type`). A question whose `blocks` does not name this
  change earns the output's `warnings` entry
  `changes::stop::question_unlinked`, and the stop is still recorded. Each
  call writes a new record.
- `next --path /changes/<name> [--through <phase>]`: reads the gate, and
  first writes the change's missing route and head as "Filling" below says;
  it writes nothing else. The change's `flow` (its name and phases), its
  phase, each gate check as `pass` or `missing` with a `detail`, its
  `actor`, whether it `blocks`, and when missing its `remedy`; the
  instruction, with its placeholders filled; and `sync`.
  An instruction that names `changes plan` or `changes.plan` ends with how
  to give its input, JSON on stdin with the fields `path`, `text`, `uses`
  and `paths`, plus `considered` and `owed` when the plan has them, and a
  one-line example. When a check of the change's flow names `answers`, the
  fields and the example include `answers`, such as
  `{"path":"/changes/<name>","text":"<text>","uses":["<use>"],"paths":["<mount>/<path>"],"answers":{"ux":"none","data":"none","lifecycle":"none"}}`.
  Every change that `start` writes has a plan. For a change with a plan,
  the instruction says that `board changes plan` replaces the plan, so all
  fields must be resent, with `considered` and `owed` when it has them. When
  every missing check that blocks is the owner's or a reviewer's,
  `waiting_on` names them and `ask` holds the question to put to them,
  built from those checks' details and remedies. `amended` lists the
  headings each `plan-amend` since the last full plan filled, stepping
  over an amendment that only added paths, and is left out when there is
  none. `filled` lists, one line each, what "Filling" recorded or only
  suggests, and is left out when there is neither. When the change has no
  task and exactly one open task has its title, the `task` check's remedy
  names `board changes attach --path <change> --task <that task>`.
  `--through` names a phase of the change's flow, such as `land`. The
  output then adds `ahead`: for each phase after the current one, up to and
  including that phase, the phase's name and each of its checks with
  `check`, `blocks` and `applies`, which says whether the check's `when`
  holds under the plan. A check that applies has a `status`. A `sections`,
  `considered`, `field`, `exists`, `rule-paths` or `planned-rule-paths`
  check reads only the plan or the change record, so it is judged now as
  `pass` or `missing`, with its `detail` and, when missing, its `remedy`.
  Every other kind needs work that has not happened yet, such as a run or
  a review, so its status is `later`, with its `remedy`. So is a `field`
  check on `head` or `pulls` while the change has none, and a `rule-paths`
  check, which reads the diff, while the change records no head. A `later`
  remedy names a value that is not known yet as a placeholder, such as
  `<head>` or `<suite>`. A check whose `when` reads an answer the plan
  leaves out, or a section pattern that cannot be read, is `missing` with
  the detail and remedy the gate in its phase would give. A check judged
  `pass` ahead can still fail when its phase comes, after a later edit.
  Without `--through` there is no `ahead`, and the output is unchanged. A
  `--through` that names no phase of the flow is refused with
  `changes::next::bad_through`, whose `phases` lists the flow's phases.
- `sync` in the output of `open` and `next` is `{synced, stale, code,
  command}`: the day of the last sync, or null; `stale` when that is
  before today in UTC or null and sync has a pull request to read, with
  `code` `changes::sync::stale`; and `command`, `board changes sync`.
  Sync reads the pull request of a change in the board's own tree that is
  past its plan, not ended and records one. `next` is stale only for such a
  change, and `open` only when some open change is one. Neither runs gh, so both work
  offline. `advance` runs the sync first instead, as below.
- Filling: `next` and `advance` record, before they read the gate, what a
  change in a phase that is not final or paused lacks and Board can find.
  A change with no route takes the route its mount's CODEOWNERS gives, as
  `start` derives it with no handle, and `unowned` when CODEOWNERS names
  no owners. A change with no head takes the HEAD of the caller's checkout
  when the checkout is of the repository the mount reads, has a branch
  checked out other than the one the mount follows, and holds a commit
  that branch lacks. When the mount's clone lacks that commit, the
  checkout's own ref of the followed branch decides. The head is filled
  only when the change's plan has paths and the checkout's commits since
  the followed branch touch one of them. Otherwise it is only suggested,
  in a `filled` line that starts `head not filled:`. The head is also
  only suggested in four other cases. Another open change on the mount
  records that commit. Another open change records a commit beyond the
  followed branch that the commit builds on, or that builds on the commit.
  The checkout's branch has the name of another open change on the mount,
  such as a branch `a` while `/changes/a` is open. Another open change in
  build, review or land that records no head plans paths those commits
  touch. A change in plan does not count, because its work is not on a
  branch yet. A paused change does not count either, because `next` and
  `advance` never fill a paused change. Board can still fill the wrong
  head in four cases, and the `review` check, which judges the head, is
  where they are caught. The first is commits of another change that
  records no head and whose plan has no paths yet. The second is commits
  of a paused change that records no head. The third is commits of a
  change that records no head and is in a phase that only a board's own
  flow defines, because only build, review and land count. The fourth is
  commits of work that has no change. Board never fills a task.
- `attach --path /changes/<name> [--ref <path>] [--ticket <path>] [--pull <path>] [--task <path>] [--route <route>] [--head <sha>] [--suite <path>]`
  adds a reference once or sets the fields. `--head` takes a full commit as
  given, and stores the full commit that 7 or more hex digits name in the
  mount's clone. A prefix that names several commits is refused with
  `changes::attach::head_ambiguous`, whose `matches` lists them, and one
  that names no commit, or a clone Board cannot read, with
  `changes::attach::head_unknown`. `--task` sets `task`, and must
  be a `tasks/task/v2` or `tasks/task/v3`. `--suite` sets `suite`, and must be a
  `runs/suite/v1`. `--ref` adds to the `records` of the plan the change names, and
  refuses a change whose `plan` names no plan record
  (`changes::attach::no_plan`).
  `--ticket` to `tickets` and `--pull` to `pulls`. Refuses a reference that
  reaches nothing (`changes::ref::dangling`), and a ticket or pull that is
  not a record of a type its list accepts (`changes::ref::wrong_type`).
- `advance --path /changes/<name>` moves to the next phase of the change's
  flow, and from its last phase to `done`, when every check that blocks
  passes. Otherwise it refuses, `missing` lists the failed checks that
  block and `remedies` what to do for each, in order. The code is that of
  the first: `changes::ux::not_agreed`, `changes::ux::no_neighbours`,
  `changes::ux::no_version` or `changes::ux::not_conformed` for a `mockups`
  check, `changes::data::not_signed` for an `understood` check
  of the data without rechecks, `changes::paths::outside_plan` for a
  `paths` check, `changes::prototype::never_lands` for a prototype's
  `verdict` check, else `changes::gate::unmet`. It fills first, as `next`
  does: the output's `filled` says what it recorded, and so does `filled`
  in the fields of each refusal that follows a fill. Moving into `build` is also subject to the WIP
  limit, below; `--over_limit '<why>'` goes past it. Moving into `done`,
  once the gate passes, reads the change's newest pull request with
  `gh api repos/<owner>/<repo>/pulls/<n>`, as `sync` does. The change
  moves only when GitHub reports it merged, and then records
  `merge_commit_url`. An open pull request, one closed without merging, a
  404 and a newest pull reference that is not a `github/pull/v2` Board
  reads are refused with `changes::land::not_merged`, whose message says to
  merge with `board github merge --change <path>` or, for a closed one, to
  drop the change. A gh failure is `changes::land::gh_failed`. Neither
  writes anything. A change that records no pull request moves into
  `done` without gh. Once GitHub reports the merge, and before it writes
  the change as `done`, `advance` closes through `tasks.done` each task
  still open that the plan names under a `## Closes at merge` heading and
  that is the change's own task or attached to it. When `tasks.done`
  refuses one, the change stays in its phase, the tasks closed before it
  stay closed, and `advance` refuses with `changes::land::tasks_not_closed`,
  naming the task and the refusal; running it again skips the closed
  tasks. Before it reads GitHub, `advance` into `done` refuses with
  `changes::land::tasks_open` while a task attached to the change is
  neither done nor dropped and the current plan does not name it under
  `## Closes at merge`, as `sync` leaves such a change `owed`; a plan whose
  text Board cannot read names no task. A change that records no pull
  request has no merge to close its named tasks, so while one of them is
  open `advance` refuses with `changes::land::no_merge` and closes nothing;
  the remedy is to attach the pull request, or for the owner to close each
  task. The call receives `GH_TOKEN`, `GITHUB_TOKEN` and
  `GH_CONFIG_DIR` for gh. A paused change is refused with
  `changes::phase::paused`. Leaving `dropped` is
  `changes::phase::final`, which points to `open` and `start`. `advance` on
  a change already `done` succeeds and writes nothing, with
  `outcome: already_done`, its `merge_commit_url` and a `line` that says so.
- A stale board: before it reads the change, `advance` runs the sync when
  the last sync was before today and sync has a pull request to read, the
  test by which `open` reports `stale`. Its gh calls take at most 30
  seconds in all, in place of sync's 540. The output's `synced` lists each
  change that sync ended, as `{path, to}`, and is left out when no sync
  ran. Each change the sync left for someone to act on is a warning with
  its code, `changes::sync::owed`, `changes::sync::pull_not_found`,
  `changes::sync::pull_unreadable` or `changes::sync::unread`, and a
  detail that starts with its path. A sync that finishes records today,
  as `sync` does. A sync cut short, at its 30 seconds or by one gh call
  that runs past its own 20 seconds, as a hung gh does, writes the moves
  it made, records no day, and adds `changes::sync::stale` to `warnings`
  with the reason. One that gh fails, or whose write is refused, ends no
  change and adds `changes::sync::gh_failed` or `changes::sync::stale`.
  None of these refuses the advance, which then reads its change: one the
  sync ended is `already_done`, or refused with `changes::phase::final`,
  and a refusal carries `synced` and `warnings` in its fields.
- Sync closes each task a plan closes at merge through `tasks.done` as it
  reads that change's pull request, before the one commit that ends the
  changes. When a later gh call fails or the commit is refused, those
  tasks stay closed while their changes stay in their phases, and the
  warning or refusal says so. The next sync ends those changes, because
  their tasks are then closed.
- The cost: the first advance of each day reads every open change's pull
  request, one gh call each, about 6 seconds for 13 of them at 0.4 to 0.5
  seconds a call. A board whose reads take more than 30 seconds is cut on
  every advance, records no day, and never reads the changes after the
  cut, because the sync reads them in the same order each time; run
  `changes sync`, which has 540 seconds, on such a board.
- `reflow --path /changes/<name> --flow <name>` moves the change to the
  current version of the flow named, the board's own or a shipped one,
  writing that version when the board lacks it, and returns `path`, `flow`
  and `phase`. A change not yet migrated loses its own copy, unless a run
  names that copy, which then stays. It refuses a flow without
  the phase the change stands in, `build` for a paused change
  (`changes::reflow::no_phase`, whose `phases` lists the flow's), a flow
  that is not there (`changes::flow::not_found`), a v1 change
  (`changes::change::not_migrated`) and a done or dropped one
  (`changes::phase::final`). It also restores a version that went missing.
- `pause --path /changes/<name>` moves a change in `build` to `paused`,
  which frees its place. A prototype can be paused too, and `verdict`
  still ends a paused prototype. It refuses any other phase
  (`changes::pause::not_building`).
- `resume --path /changes/<name>` moves a paused change back to `build`.
  It refuses a change that is not paused (`changes::resume::not_paused`),
  and is subject to the WIP limit, which `--over_limit '<why>'` goes past.
- `reopen --path /changes/<name> --reason '<why>' (--session <id> |
  --program <name> | --person <name> | --agent '<name>')
  [--over_limit '<why>']` moves a change back to the `build` phase of its
  flow for a fix round, such as from `review`, and writes a
  `changes/reopen/v1` with the reason, the phase it left and who reopened
  it. It returns `path`, `from`, `to` and `warning`. It refuses a call
  that names nobody, through Board's input check, or whose only actor is
  a blank agent name (`changes::reopen::no_actor`). It refuses a change
  whose flow has no `build` phase before the phase it stands in, such as
  one in `plan` or already in `build`, or a prototype
  (`changes::reopen::no_build`, with `phases`), a done or dropped change
  (`changes::phase::final`), a paused one (`changes::phase::paused`) and
  a v1 change (`changes::change::not_migrated`). It is subject to the WIP
  limit, which `--over_limit '<why>'` goes past; the refusal's `override`
  repeats the flags given.
- `drop --path /changes/<name> --reason '<why>'` ends a change that is not
  `done` or `dropped` in `dropped` and records the reason in
  `dropped_reason`. It returns `path`, `from`, `to` and `task`, which stays
  open; close it with `tasks.drop` or `tasks.done`. A change already ended
  is refused with `changes::phase::final`.
- `sync [--dry_run true] [--limit <n>]` reads the pull request of each
  change of the board's own, under `/changes/`, in any phase but `plan`,
  `done` and `dropped`, with `gh api repos/<owner>/<repo>/pulls/<number>`,
  once each, for up to 20 seconds each. It returns `changes`, one entry for
  each such change by path, at most 100 by default, with `total`, `moved`
  and `truncated`. Each entry has `path`, `phase`, `to`, `status`, `code`,
  `pull_request`, `task`, `detail` and `command`:

  | `status` | When | What sync does | `code` |
  | --- | --- | --- | --- |
  | `merged` | GitHub says it merged | Closes each open task the plan names under `## Closes at merge`, as `advance` does, then `to` is `done`, and `merge_commit_url` is set; `detail` names the tasks it closed, or with `--dry_run true` those it would close, says when the change left `build` or `review`, whose gates it did not pass, and says when sync moved it from `land` without evaluating the land gates | none |
  | `owed` | It merged, but a `tasks/task/v2` or `tasks/task/v3` that its plans' `records` reach, through any link, is not done or dropped and the plan does not name it under `## Closes at merge`; or `tasks.done` refused a task the plan names there | Leaves it and closes nothing more; `detail` names the tasks, or the task and the refusal | `changes::sync::owed` |
  | `closed` | It closed without merging | `to` is `dropped`, and `dropped_reason` says so with the day it closed | none |
  | `open` | It is open | Leaves it | none |
  | `not_found` | GitHub answers 404, which it also answers when gh's account cannot see the repository | Leaves it; `detail` says to check `gh auth status`, and `command` drops it | `changes::sync::pull_not_found` |
  | `unread` | Board cannot read something the change depends on, such as a task beneath a mount that cannot be read | Leaves it; `detail` names what and the fix, and it has no `command`. Git or the index failing still refuses the whole sync | `changes::sync::unread` |
  | `pull_unreadable` | The newest of `pulls` is not a `github/pull/v2` record Board reads | Leaves it; `detail` says to migrate a `github/pull/v1` record with `board github migrate --apply`, and `command` attaches another | `changes::sync::pull_unreadable` |
  | `no_pull_request` | The change records no pull request | Leaves it; `command` resumes it when it has a `head`, else drops it | `changes::sync::no_pull_request` |

  Every move is written in one commit, and today's day goes to the cache. With `--dry_run true` nothing is written. When gh fails in any
  other way, cannot run, runs past 20 seconds, or the gh calls together run
  past 540 seconds, sync refuses with
  `changes::sync::gh_failed` and writes no change; a task an earlier entry
  closed stays closed, and the next sync skips it. A merged change moves to `done`
  from any of those phases; `from` is in git history, so a change that
  skipped review shows it. Sync closes a change's own `task` only when the
  plan names it under `## Closes at merge`; each entry names it. The
  call receives `GH_TOKEN`, `GITHUB_TOKEN` and `GH_CONFIG_DIR` for gh, and
  may run for 600 seconds.
- `open [--kind build|prototype] [--limit <n>]`: read-only. Changes not
  `done` or `dropped`, by path, at most 100 by default, with `total`,
  `truncated`, `unreadable` and `sync`. Each names its `task`, `kind` and
  `flow`, the flow's name and phases, left out for a prototype and for a
  change whose flow version Board does not read; and a
  prototype also its `question`, `state` (from its phase), `verdict`,
  `verdict_artifact` and `branch`. `--kind` keeps one kind; `--kind prototype` also lists the
  settled and abandoned prototypes, since their verdicts are what is looked
  for.
- `prototype --mount /repos/<name> --question '<question>' --parent <task> [--title '<title>'] [--name <name>]`
  adds the prototype's task under `--parent` through `board tasks add
  --parent`, in the parent's repo. It writes a change in `build`, its prototype
  record with its question, and a plan whose text is the question, and returns
  `path`, `task`, `branch` and the `brief` its one builder starts from. The
  owner then iterates with that builder for as many rounds as he likes.
  The task is added before the change is written, so a refused write leaves
  it behind for `tasks.drop`. Refuses an existing name
  (`changes::change::exists`), and a `--parent` that is not under a
  `tasks/` directory (`changes::task::not_a_task_path`), before it adds
  anything. It is subject to the WIP limit for prototypes, which
  `--over_limit '<why>'` goes past.
- `verdict --path /changes/<name> --state settled|abandoned --verdict '<sentence>' [--artifact <url>]`
  records what a prototype found and ends it: `done` when settled,
  `dropped` when abandoned. It then closes the prototype's task through
  `tasks.done` or `tasks.drop`, unless the task is already done or
  dropped. Refuses a change that is not a prototype
  (`changes::prototype::not_prototype`) and one already ended
  (`changes::phase::final`).

- `pr --path /changes/<name>` drafts the pull request. It writes the body
  to `/changes/<name>/pr.md`, replacing an earlier one, whether or not the
  change already records a pull request, and returns `path`, `command`,
  `pull_request` and `unreadable`. It never opens or edits the pull request,
  never runs `gh` or git, and makes no model calls. See "The pull request
  body".
  When the change's newest pull request or one of its tickets is a
  `github/pull/v1` or `github/issue/v1` record, it refuses with
  `changes::pr::not_migrated`, listing them in `fields.records`, and
  writes nothing; run `board github migrate --apply` and try again.

- `plan` takes `{path, text, uses, paths, answers}` as JSON on stdin:
  `board changes plan` with the JSON piped in. It also takes `path`, `text`,
  `uses` and `paths` as flags, with `--uses` and `--paths` repeated once for
  each item, but a call with a flag reads nothing on stdin, so a plan that
  needs `considered`, `owed` or `answers` goes on stdin whole.
  A missing `uses` is an empty list. `answers` holds the plan's typed
  answers, `{"ux": "none" | "mockups", "data": "none" | "stored",
  "lifecycle": "none" | "record"}`, which the plan record keeps and a
  flow's checks read in `when.answers`. Under a flow whose checks read an
  answer, `plan` refuses a plan that leaves that answer out, before it
  writes anything (`changes::plan::no_answers`, whose `answers` lists each
  field left out with the words it takes). It keeps each path once. It refuses a build change's
  plan with no paths (`changes::plan::no_paths`) and a path that does not
  start with the change's mount and `/` (`changes::plan::outside_mount`,
  whose `paths` lists them). It writes the plan record and its text and points the change's `plan` at the
  text, in one write, in any phase but `done` and `dropped`
  (`changes::phase::final`). With `"correct": true` it writes a done or
  dropped change's plan too, and the change keeps its phase. It refuses a
  plan whose first `# ` heading is the title of another change that is not
  dropped, before it writes anything (`changes::plan::other_change`, whose
  `other` names that change): such a text is most likely the other change's
  plan, as when two agents build their input in one shared file. It finds
  that change at the name `start` derives from the heading, so a change
  started with another `--name` is not found. A first heading that differs
  from the change's title in any other way gives the warning
  `changes::plan::title_differs`, because many plans shorten their change's
  title. The new plan keeps the `records` of the plan
  the change named before. A plan whose text, `uses`, `paths` and `answers` equal
  those of the plan record the change names writes nothing and returns
  that record with `unchanged: true`; otherwise `unchanged` is false. It keeps each reference in `uses` once. It
  refuses a directory in `uses` (`changes::plan::directory`) and a text over
  6,000 words (`changes::plan::too_long`), so a pasted log cannot become a
  plan. It writes the plan and adds a `warnings` entry for each fault that
  the gates catch at `advance`: a text over 3,000 words
  (`changes::plan::too_long`), Markdown documents in `uses` over 3,000 words
  in all (`changes::plan::uses_too_long`), each with the word count, and a
  reference in `uses`, `considered` or `owed` that reaches nothing, or a
  record Board marks degraded for anything but a broken reference of its
  own (`changes::ref::dangling`). It leaves each such reference out of the
  plan and lists it; a `considered` group left with no record is left out,
  so the `considered` check then names any surfaced record the plan no
  longer considers. It also warns with `changes::plan::sections_missing`
  of each heading that a `sections` check of the change's flow, in any
  phase, requires and the text lacks, such as the development flow's two
  test sections, which land reads; it reads no check's `when`. Words are
  separated by whitespace. The `uses` limit comes from
  `/evals/board-standards-selection` in the owner's board: agents that chose
  standards from each directory's `index.md` stayed within it.
  In place of `text`, `plan` takes `file`, the logical path of a Markdown
  file under the change's mount; the input's schema refuses both or
  neither. It reads the file's blob at the change's head and checks and
  warns of that text as it does of `text`, then writes the plan record with
  `file` and, as its text, a note naming the file and the blob. It refuses
  a change that records no head (`changes::plan::no_head`), a path outside
  the mount (`changes::plan::outside_mount`), and a file the head does not
  hold or git cannot read (`changes::plan::file_missing`); see "A plan kept
  in a file".
- `plan-amend --path /changes/<name> [--proves <text>] [--does-not-prove <text>] [--paths <path>]...`
  writes a new plan version that only adds text under the
  headings "What the tests prove" (`proves`) and "What the tests do not
  prove" (`does_not_prove`) of the change's current plan, paths to its
  `paths`, or both. It takes no owed entries, which still need the owner's
  resend with `plan`. `--paths` repeats, one path each time: a mounted
  path or SQLite GLOB pattern, such as `/repos/board/crates/x/tests/a.rs`,
  or a path inside the repository, such as `crates/x/tests/a.rs`, read
  under the change's mount. A path the plan already lists is skipped, and
  a path outside the mount is refused as `changes::plan::outside_mount`.
  The output lists the paths added in `paths`, and its `warnings` name
  them: `changes::amend::paths_added` when each is a test, doc or
  CHANGELOG path, which keeps an owner approval of an earlier revision,
  and `changes::amend::approval_lapsed`, naming the others, when any is
  not, because such a path lapses that approval (Flows says how
  `owner-approval` judges a revision). The owner chose this line in
  `/projects/board/answers/20261129T0312Z-a922` in his board. Board reads
  the path inside the repository, split on `/`, by name only:

  - first, these are other paths whatever else they match: a path outside
    the mount or with an empty, `.` or `..` segment; a path under a
    directory named `bin`, `scripts`, `ci`, `tools`, `.github`, `.gitlab`,
    `.circleci`, `.buildkite` or `.config`, or under any directory at the
    root whose name starts with `.`, such as `.forgejo` or `.woodpecker`,
    which run the gates or configure CI; a path under a directory named
    `skills` or `.claude`, whose Markdown instructs agents; a file named
    `AGENTS.md`, `CLAUDE.md`, `SKILL.md` or `STANDARDS.md` in any case and
    any directory, such as `docs/CLAUDE.md`; a script or configuration file
    wherever it sits, by its extension (`sh`, `bash`, `zsh`, `fish`, `ps1`,
    `yml`, `yaml`, `toml`, `json`, `ini`, `cfg`, `conf`, `env` or `lock`) or
    a `.config.` in its name, such as `tools/test.sh`, `tests.yml`,
    `tests/fixtures/a.json` or `test.config.ts`; and a path with a GLOB
    character (`*`, `?` or `[`) in any segment, because plan paths match the
    whole path and a GLOB `*` also matches `/`, so `docs/**` can reach
    `docs/skills/x/SKILL.md` and `*/tests/a.rs` can reach `bin/tests/a.rs`.
    Add each file by its own path;
  - a CHANGELOG path's last segment is `CHANGELOG.md` or `CHANGELOG`;
  - a test path has a directory named `tests`, `test`, `__tests__` or
    `spec`, or is a source-language file (`rs`, `py`, `ts`, `tsx`, `js`,
    `jsx`, `mjs`, `cjs`, `go`, `rb`, `swift`, `kt`, `java`, `ex`, `exs`,
    `c`, `cc`, `cpp`, `h`, `cs` or `php`) whose stem (the part before its
    first `.`) is `test` or `tests`, starts with `test_` or ends with
    `_test`, `_tests` or `_spec`, or whose name holds `.test.` or `.spec.`;
  - a doc path has a directory named `docs` or `doc`, or a file name that
    ends in `.md` in any case;
  - any other path is another path. Directory names compare exactly, so
    `Docs/a.md` is a doc path by its `.md` and `Docs/a.rs` is not. Board
    does not read the checkout, so a Markdown file that instructs agents
    under another name, outside those directories, still counts as a doc. So
    does a doc that a gate reads, such as
    `docs/architecture/performance/budgets.md`, whose budgets `xtask bench`
    enforces, or `docs/architecture/errors.md`, which a board-model test
    reads: the owner's answer covers doc files, so changing one keeps the
    approval.

  Paths compare as exact strings, so adding a file that a planned GLOB
  already covers, such as `src/main.rs` to a plan that lists `src/**`, still
  adds it, and when it is another path it lapses the approval.

  Text goes under the heading
  when the plan's text has it with nothing under it, or after the text
  under a new `##` heading when it has none; every other byte of the text
  is kept. The new plan copies `uses`, `paths` with the added paths after
  them, `considered`, `owed`, `answers`, `lifecycle` and `records`, and
  becomes the change's plan. When it fills a heading, the same write puts
  a `changes/amendment/v1` at
  `/changes/<name>/amendments/<stamp>`: `plan`, the version it wrote,
  `from`, the version it added to, and `sections`, the headings it filled.
  An amendment that only adds paths writes no amendment record, so the
  record's schema is unchanged, and the output's `amendment` names the
  plan version it wrote; `next` steps over its plan to the one before
  when it lists amendments, since that plan differs from it only by
  having fewer paths. A `plan` resend that keeps the text and every other
  field and only adds paths looks the same, so `next` keeps listing the
  amendments from before it.
  `next` lists, as `amended`, each amendment since the last plan `plan`
  wrote, oldest first, and the pull request body lists them under "Plan
  amendments", so the owner sees what was added after the plan was
  approved. It refuses an input that fills no heading and adds no path
  (`changes::amend::nothing`), a heading that already holds text
  (`changes::amend::section_held`, whose `sections` names them), and a
  change with no plan record (`changes::amend::no_plan`), and a plan kept
  in a file (`changes::plan::in_file`, whose `file` names it): edit the
  file, commit it, record the commit with `attach --head` and send the plan
  again with `file`. Like `plan`, it
  refuses a done or dropped change (`changes::phase::final`) and a text
  over 3,000 words (`changes::plan::too_long`). It writes nothing when it
  refuses.
- `lifecycle`, given as JSON on stdin with `path`, `text`, `doc` and
  `external`, since `external` is a list, writes the change's
  `changes/lifecycle/v1` and its text and sets the plan's `lifecycle`. A
  second call replaces the first. Refuses text over 1,500 words
  (`changes::lifecycle::too_long`), a `doc` that is a pattern
  (`changes::lifecycle::doc_is_a_pattern`) or outside the change's mount
  (`changes::lifecycle::doc_outside_mount`), a `doc` with a `.`, `..` or
  empty segment or a trailing slash (`changes::lifecycle::doc_not_a_file`),
  a change that names no plan
  (`changes::lifecycle::no_plan`), and a change that is done or dropped
  (`changes::phase::final`).
- `brief --path /changes/<name>`: read-only. `brief_line`,
  `board-brief: /changes/<name>`, which comes first; a builder's first
  message is the brief as `brief` prints it, or starts with that line (see
  "The write guard"). The text path of the plan the change names,
  even once a reference in it breaks,
  `lifecycle`, the text path of its lifecycle record, left out when it has
  none or the plan answers `lifecycle` none (or, for a plan with no typed
  answer, its Lifecycle section says None), which counts outside the 600 words as the plan's text does,
  `warnings`, left out when empty, whose `changes::brief::no_rule` entry
  says a rule a `planned-rule-paths` check of the change's flow names does
  not exist, so only the plan's typed answers guard what it would list,
  with one entry naming every such missing rule that the same guard leaves,
  and whose `changes::ux::not_agreed` entry, for a plan that answers `ux`
  mockups, says what the plan gate's mockups check would say, such as a
  mockup no attached owner's decision or answer names,
  `mockups`, the artifacts such a plan's Mockups list names, left out when
  it names none,
  `answers`, the plan's typed answers, left out when it gives none,
  `rules`, each rule that applies to the plan's `paths`, once, from
  `rules.for-paths`: its `rule`, its `summary` and at most three of
  the planned paths it `matched`, with `matched_left_out` counting the
  rest. Both are left out when every planned path reached the rule.
  Rules that matched only some planned paths come first, then the others,
  each group by rule path. Each rule's path and summary are fitted
  first, skipping any that do not fit, and matched paths are added after
  while room remains. A version rule is left out of `rules` when
  `rules.for-paths` gives it `versions_found` 0: its capture finds no
  version in the files the planned paths reach, at the commit each mount
  pins. A planned file that is missing or unreadable, or a planned pattern
  that matches no file yet, keeps the rule. `rules_left_out` names up to 20 rules left out, as many as fit,
  each as `{rule, reason}`. The rules the word limit dropped come first
  with the reason `no room in the brief's 600 words`, then those version
  rules with `no version found in the matched files`. `rules_unnamed`
  counts the rest.
  `rules_command` lists every rule: run its `argv` without a shell and give
  it its `stdin`. It is null when the plan has no paths. The brief also
  holds one line per record the plan uses (a rule's `summary`, else its
  `requirement`; a decision's `decision`; an eval's question and verdict; a
  document's first heading), `left_out`, the phase and instruction `next`
  gives, and `rules_check`, the `rules check` command for the change's mount. It holds at
  most 600 words, counting each rule with its path and matched paths,
  each left-out rule with its reason, and each line with its reference.
  Rules are counted before lines, but lines keep up to a quarter of the
  limit. A line that does not fit is skipped, and `left_out` counts the
  lines it dropped. The full requirement of a rule is `rules.for-path` away. It
  fails with `changes::brief::rules_missing` when the Board that runs
  it does not offer `rules.for-paths`, such as when the rules
  plugin is not enabled.

The WIP limit counts, for each repository, the active build changes in
`build`, and apart from them the active prototypes in `build`. The limit,
for each, is the `wip_limit` of the board's `/settings/changes`, a
`changes/settings/v1`, or five when the board has no record there:

```json
{"$type": "changes/settings/v1", "wip_limit": 5}
```

`wip_limit` is a whole number from 1 to 4,294,967,295; 5.0 reads as 5. A
file there that does not parse or has no `$type`, a record of another
type, one Board marks degraded, or one whose `wip_limit` is missing or not
such a number makes every move into `build` refuse with
`changes::wip::bad_limit`, whose fields hold `path`, `kind`, `type`,
`code` and `value`; a bad file never stands for the default.

A change's repository is the clone Board says its `mount` reads, keyed by
that clone's `origin` as git gives it without the user's config, in its
stored form: `owner/name` for GitHub, in any case, scheme (`git+ssh://`
too), scp form, `www.` or ssh port, and the URL in lower case otherwise.
An origin that is another local clone, by absolute path or `file://` URL,
is followed to that clone's origin, through at most three clones. Two
mounts of one repository count together, even from two clones. A clone
whose origin git cannot read is keyed by its path, a chain of local clones
that runs out by its last clone, and a mount Board cannot resolve by the
mount. Origins are read from each clone's git config, and never from a
repository around a directory that is not one. Each `git log` has 10 s,
and all of them 20 s; past that the move is refused with
`changes::wip::timeout`. A prototype in `build` is always `exploring`,
because `verdict` moves it out of `build` in the same write that sets its
state. A paused change holds no place. Only the board's own changes, under
`/changes/`, count. A change is active when the newest of these days is
one of the last N days, in UTC, today included; with N at 3 on 2026-11-04,
that is 2026-11-02 to 2026-11-04:

- `touched`;
- the day its `head` was committed, by `git log -1` on that head in the
  repository its mount names, so git resolves an abbreviated head;
- the day a `runs/run/v1` that its plans' `records` reach, through any link,
  `finished`.

A review report has no day of its own, so a review keeps a change active
through the `attach` that records it.

N is 3, or `BOARD_CHANGES_ACTIVE_DAYS` when that is set. A value that is
not a whole number of at least 1 is refused with
`changes::wip::bad_active_days`. A change with none of those days is idle.

When as many other active changes of the kind as the limit hold places for
the repository, `advance` into `build`, `resume`, `reopen` and `prototype`
refuse with `changes::wip::full`, unless `--over_limit '<why>'` is given.
The refusal's fields, and with `--over_limit` the output's `warning`, hold
`mount`, `repository`, the key counted, `unread`, each mount whose origin
git could not read, or whose chain of local clones ran out, with the
reason, `kind`, `limit`, `active_days`, `active`, the changes holding
places, `idle`, each idle change of the kind in `build` for the repository
with its `action` and `command`, and `override`, the command with
`--over_limit`. The action is `sync` for a change with a pull request,
`resume` (`changes.next`) for one with a head, and `drop` otherwise. With
`--over_limit` the call goes ahead, the change records the reason in
`over_limit`, and `warning.code` is `changes::wip::over_limit`. A call
without it is refused, so an agent reads the idle list and records why it
goes past the limit, which a warning in a successful result would not make
it do. The limit is checked when a change moves into `build` and never
appears in a gate.

A path that holds no change is `changes::change::not_found`; a degraded
change is `changes::change::degraded`.

### Runs

`run` sets the change's `stop` to `--through` or `--until` a phase, else
keeps the stop the change has, else takes its flow's. The phase must be one
of the flow's, or `done` (`changes::run::no_phase`). Giving both is
`changes::run::two_stops`, and naming no change, or both a path and a
mount, is `changes::run::which_change`. A v1 change, a prototype
(`changes::run::no_flow`), a paused change and an ended one are refused.

A `through X` stop is reached when the change stands in X and X's gate has
no blocking check missing, or stands later. An `until X` stop is reached
as soon as the change stands in X or later. `next` returns `stop` with
`reached`, and when it is reached its instruction says to stop and record
`stop --reason reached`. `advance` refuses to move a change that stands in
the stop's phase, or later, with `changes::run::stop_reached`, before it
reads the gate, so the refusal is the same whether or not the phase's
checks pass. Its message tells the agent to record `changes.stop --reason
reached` and end the run, and tells the person who started the run that
they move the stop by starting a later run with `--through` or `--until`.

Recording a stop with `changes.stop` does not clear the change's `stop`,
so an agent that records its stop and carries on still cannot advance
past it. For a run that starts an agent, `run` clears the stop in the same
write as the attempt record, once the agent has exited; `next` then shows no
stop and `advance` reads only the gate. The stop of an inline run stays
until the person starts a later run, whose `--through` or `--until`
replaces it; `--until done` lets the change advance to `done`. A run
without `--inline` that starts no agent, because its stop is already
reached or because it fails with `changes::agent::not_started` or
`changes::run::worktree`, puts back the stop the change held before.

The run brief holds `brief_line`, the change, its board and flow, the stop
and its rule in plain words, `steps` (each phase from the current one up
to the stop, through its phase for `through`, with who does it and its
instruction), at most 20 `surfaced` records with a count of the rest, the
rules fields `brief` returns, `stopping`, which says how an unattended
agent stops, and `budget_usd`. `--inline true` returns the brief and
starts nothing; inside Claude Code the `changes` skill uses it.

`skills_missing`, when present, names the skills that the phases in
`steps` list in their `skills` and that are not installed: a skill is
installed when `$HOME/.claude/skills/<name>/SKILL.md` exists, the
directory `board skills install` writes to by default. It also gives that
`directory` and `help` saying how to install them. `run` reports them and
starts the agent anyway. A sandboxed run does not report them, since its
agent has a home of its own.

Without `--inline`, `run` reads the agent's argv from `BOARD_AGENT`, a
JSON array of strings, or else from `agent` in the known boards file,
`~/.config/board/config.json`, such as `{"agent": ["claude", "-p",
"--output-format", "json"]}`. With neither it refuses with
`changes::agent::not_set`, and an argv that is not a JSON array of strings
is `changes::agent::invalid`. When the stop is already reached it starts
nothing. Otherwise it makes the worktree `<clone>.worktrees/<name>` on
branch `<name>` from the branch the mount follows, or reuses it, and
starts the argv in the mount's directory there, with the brief line, a
blank line and the brief as JSON on stdin and `BOARD_CHANGE` set to the
change's path. A program that cannot start is `changes::agent::not_started`
and a worktree git cannot make is `changes::run::worktree`. The change is
already started by then, and keeps the stop it held before the run.

`run` waits for the agent, for at most 59 minutes, and has no
`--detach`. When the agent's last line on stdout is a JSON object, as
Claude Code's `--output-format json` prints, it reads `total_cost_usd` and
`duration_ms` from it. When the agent wrote no stop record during the run,
`run` writes one. Its reason is `error` when the agent ran too long or
printed too much. Otherwise, after an exit 0, it is `reached` when the
stop is reached and `waiting` when the change waits on the owner or a
reviewer. Failing those, it is `budget` when the reported cost is over
`--budget`, and `error` otherwise. It then writes the attempt record.
Board does not enforce `--budget`. The budget reaches the agent only as
text in the brief, `run` passes no flag of any agent program, and an agent
that spends past it runs on until it exits or the 59 minutes pass. The run
record's `budget` reason only says, afterwards, that the reported cost went
over it.

`--sandbox true` dry-runs a flow, as the flow-authoring flow's dry-run
phase does. It needs a new change, so `--path` is
`changes::sandbox::resume` and `--inline true` is
`changes::sandbox::inline`. `run` makes a fresh directory
`board-sandbox.<random>` under `TMPDIR` and copies into it, as new git
repositories with no remote, the board's files that git tracks or would
track, uncommitted edits included, and for a change on a repository every
ref of the clone its mount reads, pointing the copy's mount record at it.
It removes every other mount record from the copy, each `board/mount/v1`
with a `repo`, so the copy mounts no other repository; links, which have a
`path`, stay. Ignored files and nested repositories are left out, and a
mount that is not a record of the board's own tree, or a copy git cannot
make, is `changes::sandbox::setup`. `run` starts the change in the copy,
adding its task to the copy's own `/tasks/` when `--task` is left out, and
runs the agent there as above, with `HOME`, `XDG_CONFIG_HOME`,
`XDG_CACHE_HOME` and `XDG_DATA_HOME` inside the directory and a known
boards file that lists only the copy.

The sandbox isolates what the agent does through `board` and git in its
worktree: its puts, including write-through puts, its commits and its
user-level settings land in the copy, never in the real board, the real
repositories or the person's home. It is not an operating-system sandbox.
The agent runs as the person, with the person's permissions, and can read
and write any path it names, the real board and repositories included. It
must authenticate through the variables `run` passes on, since its home
holds no credentials. Nothing removes the directory afterwards.

The attempt record and its stop record are then copied, at the same stamps,
under the change the run is for: `--for`, else the change whose directory
holds the flow `--flow` names by path, else `changes::sandbox::no_change`.
The copy of the run says `sandbox: true` and names the throwaway change in
`change`; the copied stop drops its `question`, which only the copy holds.
`run` attaches the run to that change, and returns the copy's paths, the
throwaway change's `path` and the `sandbox` directory, which it leaves for
inspection.

### Flows

A `changes/flow/v1` record describes the process a change follows: its
`name`, a one-sentence `summary`, the default `stop` of an agent that runs
it (`{"through": "<phase>"}` or `{"until": "<phase>"}`), and its `phases` in
order. Each phase has a `name`, the `instruction` that `next` returns, the
`agent` that does its work (`lead` or `builder`), the `skills` the
instruction relies on, and its `checks`. A check has an `id`, a `kind`, and
optionally an `actor` (`agent`, `owner` or `reviewer`), `blocks`, a `when`
(`route`; `answers`, with `ux` as `none` or `mockups`, `data` as `none` or
`stored` and `lifecycle` as `none` or `record`, each equal to the plan's
typed answer; `section` or `section_not`, each mapping a plan heading to a
pattern matched without case; and `absent`, with the `path`, placeholders
filled, and the `type` of a record that Board must not read whole there,
with no code such as a dangling reference), a `remedy`, `waivable`, and the parameters
of its kind. The schema gives each kind's parameters their own `$defs`
entry, such as `RecordsCheck`. It requires the parameter a kind needs and
refuses a parameter of another kind, so a `tasks` check that holds `min` is
`board::record::invalid`; `min` belongs to both `field` and `records`.
The committed schema is
`crates/board-plugin-changes/types/changes/flow/v1.schema.json`.

The plugin ships three flows, compiled in from
`crates/board-plugin-changes/flows/`. `development` has the phases plan,
build, review and land, and stops through plan. `small` has build, review
and land, and stops through review. Its `not-small` check at build refuses a
diff that edits a path the `ui-paths`, `data-paths` or `gate-paths` rule
lists, and sends the change to the development flow, whose gate checks then
apply. A change already following an older version of `small` keeps it
until `changes reflow`. Its `lifecycle-recorded` check at build,
`lifecycle-paths` at review and `lifecycle-paths-at-land` refuse a diff that
edits a path the `lifecycle-paths` rule lists until Board reads a
`changes/lifecycle/v1` at `/changes/<name>/lifecycle`, so the builder writes
that record and the change stays small. A check that names a rule
`/rules/{repo}/<name>` reads the board's copy when the board holds one, and
otherwise the copy at `<mount>/rules/<name>` in the change's repository; a
check that finds neither passes and names both places. `flow-authoring` writes a flow, on
`--mount /` or the mount it is for: interview the owner, draft the flow at
`<change>/draft`, dry-run it with `run --sandbox`, and adopt it at
`/flows/<name>` once the owner signs a decision naming the draft and the
eval; it stops until adopt. A board's own flow at `/flows/<name>` wins
over a shipped flow of the same name. `--flow` also takes the path of a
flow record, such as a draft.

A flow can run when it is not named `repos` (`changes::flow::reserved_name`),
since `/flows/repos/` holds the links and a flow's versions sit under
`/flows/<name>/`; when it has at least one phase (`changes::flow::no_phases`);
each phase name is used once (`changes::flow::duplicate_phase`) and is not
`done`, `dropped` or `paused` (`changes::flow::reserved_phase`); every
check's kind is one Board knows (`changes::flow::unknown_kind`) and has the
parameter its kind needs (`sections`, `field`, `type` for `records`,
`subject`, `rules`, `path` for `exists`;
`changes::flow::missing_parameter`); every check id is unique in the flow
(`changes::flow::duplicate_check`); every `when` pattern is a regular
expression (`changes::flow::bad_pattern`); the stop names one of its
phases or `done` (`changes::flow::stop_not_a_phase`); and its
instructions, remedies and templated paths name only the placeholders
below (`changes::flow::unknown_placeholder`). `start` and `reflow` refuse
any other with `changes::flow::invalid`, whose `problems` says each
problem, ending with its code, and whose `codes` lists the codes in the
same order. The `flow-valid` check reads a draft the same way, and also
needs a remedy on each check the owner or a reviewer passes
(`changes::flow::no_remedy`).

`start` chooses a change's flow: the one `--flow` names; else the flow the
link `/flows/repos/<mount name>` points to; else the one `/flows/default`
points to; else `development`. A link is a `board/mount/v1` with a `path`,
and Board follows it, so it must point at a flow the board holds. A flow
that is not there is `changes::flow::not_found`, and a file there that is
not a flow Board reads is `changes::flow::unreadable`.

Each version of a flow is stored once, as a `changes/flow/v1` at
`/flows/<name>/<version>`. The version is the first 16 hex digits of the
SHA-256 of the flow's canonical JSON, so identical flows share one path.
`start` writes the version when the board lacks it, in the same commit as
the change, and the change's `flow` references it. Every gate reads that
version, so editing a board's flow never moves a change in flight; `reflow`
takes up the edit. A `changes/change/v1` is the one exception: it names no
stored version, so it reads the shipped flow and takes up an edit to it at
once, until `migrate` stamps a version on it. A missing version makes `board check` report the change
`board::ref::dangling`, and the gates refuse it with
`changes::flow::unreadable`; `reflow` restores it.

`advance` moves a change through its flow's phases in order and then to
`done`. Each gate is the list of the phase's checks whose `when` holds,
evaluated by kind:

| Kind | Passes when |
| --- | --- |
| `sections` | the plan has text under each heading in `sections` |
| `field` | the change sets `field` (`task`, `route`, `head`, `plan`, `tickets` or `pulls`), with at least `min` references; for `tickets` with `types`, at least `min` tickets Board reads as one of them; for `pulls` with `types`, the newest reads as a `github/pull/v2`. A ticket of a type a v2 replaced counts as the v1 the check names |
| `records` | at least `min` attached records of `type` meet `where` (`at_head`, with `unchanged_by` as below, `values`, `no_findings`, `owner_signed`, which counts only a decision the owner signed, or for some checks the owner's answer as below, and `refs`, each of which a record's refs must name: `plan` is the plan, its text or the change), from different actors when `distinct` names a part of `by` |
| `run` | an attached run of the change's suite with `scope` is clean, passing and on `head` |
| `paths` | the diff edits only the plan's paths |
| `tasks` | every attached task but the change's own is done or dropped, or is named under the plan's `## Closes at merge` heading, which Board closes when the pull request merges; each path that section names is the change's own task or an attached task. Only a level-two `## Closes at merge` heading counts, running to the next heading of level one or two; lines in a fenced code block are not read; a path counts as a whole word, bare, in backticks or as a Markdown link's target. The detail of a passing check names the named tasks still open, which close at merge |
| `understood` | a decision the owner signed whose `decides` names an attached understanding check of this change's `subject`, or an answer the owner signed whose chosen option, in a `plans/question/v2`, names that record in its `refs`, each bound by the round that covers it; with `rechecks`, each such check also holds rechecks of that many points, and the latest recheck of every point matches |
| `mockups` | the `agreed` part: a version record of each mockup under UX, `/artifacts/<id>/versions/<id>`, is the `decides` of a decision the owner signed or in the `refs` of the chosen option of the owner's attached answer, bound by the round that covers it; the `neighbours` part: UX lists its neighbours; the `versioned` part: each mockup item names a version, as `version <id>` or a `/artifacts/<id>/versions/<id>` path; the `built` part: for each mockup version the plan names, the newest `changes/conformance/v1` at `head` lists no difference left unsettled, where the owner's answer to a difference's `question`, or the answer its `accepted` names, settles it, and the detail lists each element left; both `agreed` and `neighbours` when `part` is left out |
| `considered` | each path in the change's `surfaced` that still reaches something is in the plan's `uses` or its `considered` field |
| `obligations` | no obligation rule applies to the plan's paths, except those in the plan's `owed` field; a board without the rules plugin enabled has none |
| `rule-paths` | the diff edits no file that the rules in `rules` list in their `paths` or `applies_to`; the detail names at most ten such files and counts the rest |
| `planned-rule-paths` | `rules.for-paths` on the plan's paths reaches none of the rules in `rules`; `when` says which plans the check asks this of |
| `flow-valid` | at least one `changes/flow/v1` is attached, and each can run and gives a `remedy` to every check whose actor is the owner or a reviewer; the detail lists each problem with its phase and check id |
| `exists` | something is at `path`, its placeholders filled; a placeholder with no value yet leaves it missing |
| `covered` | the attached review reports cover every commit from the merge base with the branch the mount follows to `head`, as `review.covered --change` counts them; the detail and the remedy name the range still to review and at most 20 uncovered commits |

A `rule-paths` or `planned-rule-paths` check whose rules the board
does not hold passes, and its detail says that no such rule exists. When
`rules.for-paths` fails, a `planned-rule-paths` check is missing with its
refusal as the detail. A kind Board does not
know reads but is always missing. A flow stored before the rename names
these rules in `controls`, under `/controls/`, and names the kinds
`controlled-paths` and `planned-controlled`; it reads as `rules`, each path
in its `/rules/` form, with the new kind names, and keeps its version path.
`rules.migrate --rename` stores it again under the new names. A rule is found at
either prefix and of any of its types, `rules/rule/v1`, `rules/rule/v2` or
`controls/control/v1`.

A check's `actor` (`agent`, the default, `owner` or `reviewer`) says who
can make it pass. A check with `blocks: false` is reported but never
refuses `advance`. A missing check carries a `remedy`: the flow's, or else
its kind's own. A `waivable` check passes when an attached
`plans/decision/v1` that the owner signed names `<change>#<id>` in its
`refs`, or when the owner's attached answer chose an option, in its
attached question, whose text names `<change>#<id>`; waivers are the one
owner check that still reads an option's text. Its detail names
the decision or the answer; its remedy says so. A path followed by `#`,
or by `?` or `.` and a letter or digit, is a longer name, so a waiver
option approves no plan and `.../m1.png` does not name `.../m1`. A `board-ref`
with a `#` fragment resolves to the path before it, and a fragment after
`/` alone is malformed.

Owner checks read what an answer means only from the typed fields of the
`plans/question/v2` option it chose: `approves` names the plan revision it
approves, `clears` names each UX difference it accepts by conformance
record and id, and `refs` names the understanding checks, flow drafts,
evals and mockup versions it concerns. A decision approves or signs off
only what its `decides` names. No owner check other than a waiver searches
an option's, a question's or a decision's text for a path, so an option
such as "Revise <mockup URL>" whose `refs` name the mockup's version agrees
it, and an option whose text names a plan revision but has no `approves`
approves nothing. An answer to a `plans/question/v1`, whose options have
none of these fields, approves, clears and concerns nothing. Tests in
`gates/tests/typed.rs` and `gates/tests/design.rs` pin these cases.

Every owner check (`owner_signed`, `understood`, `mockups`, a waiver, and a
UX acceptance or clearance) reads one rule. An answer or a decision counts
only when the owner signed it: an approved round of `changes round` names it
with its current content. A signed `changes.approve` counts only as the
owner's approval of the revision it names: for owner-approval, and for any
check that counts that approval, such as flow-authoring's owner-confirms.
docs/architecture/writes/rounds/README.md says how a round is read. A decision's
`by.person` and an answer's `written_by` are labels no gate reads. A record
edited after its round stops counting until a new round names it.
A check reads only attached records, the paths in the `records` field of the
change's plans; a decision the plan lists only in `uses` signs nothing.

A `records` check of `plans/decision/v1` with `owner_signed` and no
`at_head`, whose `refs` list is not empty and names only `plan` or `change`,
also counts an attached answer that the owner signed. Its `question` must
also be attached and block the change, and that question's option whose
`id` is the answer's `choice` must name a revision of the change's plan in
its `approves`, exactly `<change>/plans/<id>`, which the round that covers
the answer binds. A longer path, such as `/changes/t/plans/1-x/y`, does
not count. The answer's `words` are not read. The answer meets the check's
`refs` condition. A decision still needs `refs` that name the plan or the
change. Such a check's remedy says to ask the owner with the question
`changes ask` files, to attach the question and the answer with
`board changes attach --path <change> --ref <path>`, and to ask the owner
to sign the answer with `board --personal changes round --records <path>`.

Such a check also counts the owner's Touch ID approval of a plan revision.
`changes.approve --path <change>` refuses with `changes::approve::not_chosen`
unless an attached answer chose an option whose `approves` names a revision
of the change's plan, and with `changes::approve::too_long` or
`changes::approve::hidden_character` when that answer's line, as a round
shows it, has a part too long to read whole or a hidden character. Otherwise it
asks Board's `decide` for the capability `changes.approve` at the change's
path, which writes a pending effect in the personal board. The Touch ID
statement shows the change, the plan it names, the plan's title, a SHA-256
of the plan record and its text, the last attached answer whose chosen
option approves a revision of the plan, and that option's text. The digest leaves out the
plan record's `records`, so attaching a record keeps the approval; any other
edit to the record or its text, on disk or through `put`, needs a new one.
It returns the answer's path, the effect's id and `asked`, `approved` or
`refused`. The owner approves it with `board answer <id> approve`, in the
effects band or in Board.app. `next` and `advance` recompute the digest and
read the approval with `decided`, which checks the signature against the
allowed signers file each time. When Board cannot read the approval, the
check's detail says why.
The statement binds that answer's digest as `answer_digest`, its
question's digest and the records its option names, so an edit of any of
them voids the approval. It does not show the option's `clears` or a
difference id, so `changes.approve` refuses with `changes::approve::unshown`
an answer whose option sets `clears`, or whose `refs` names a record the
statement does not list among the records it binds. A signed approval
counts only as the owner's approval of the revision it names, for
owner-approval and for any check that counts that approval, such as
flow-authoring's owner-confirms, and covers the answer for no other owner
check: data-signed, mockups, waivers and UX
acceptance count the answer only once a round covers it. An approval signed
before rounds binds no digest and also approves only its revision.

Only an explicit approval of the plan counts, and each names the revision
of the plan it approves, a record under `<change>/plans/`. A decision
approves the plan only when its refs name the change and its `decides`
names the revision it approves exactly, such as the current plan's path or
its `.md` file. A decision that decides anything else, such as a section of
the plan, a question or an understanding check, approves nothing, though
its refs or words name the current revision, and so does a decision with
no `decides`. An answer approves the plan only when it chose an option of
an attached `plans/question/v2` whose `blocks` is the change, and that
option's `approves` names the revision exactly, as the question
`changes ask` files does. A choice to revise, a choice in any other
question, and an option whose text alone names the current revision
approve nothing. Either approval counts only when the round that covers it
binds the revision, so an edit of the revision in place after the owner
signs stops it counting. Record
the owner's reply to that question with `plans answer`, never as a
decision. A Touch ID approval approves the revision whose digest
it signed; `next` tries each revision, newest first.

The approval counts while the current plan does not differ from that
revision in substance. The plan differs in substance when its `answers`
differ, a `gates` answer left out counting as none, when the text of its
Outcome, Out of scope, UX, Data or Gate changes section differs once runs
of whitespace are collapsed, or when its `paths` list a
path the approved revision does not that is not a test, doc or CHANGELOG
path, as `plan-amend` defines them; the detail names those paths. The
rule compares the two revisions, so it holds whether `plan-amend` or a
`plan` resend added the path. A missing section counts as empty text. Any
other change, such as a removed path, an added test, doc or CHANGELOG
path, `owed`, `uses`, `considered`, the Tests sections, Problem or a
decision log, is routine. A passing check
whose approval is of an earlier revision names that revision and the
routine parts changed since, and the reviewer raises a finding when such a
change alters what the owner approved. A missing check names the approved
revision and the parts the current plan changes. An approval of a revision
Board no longer reads lapses too. When Board refuses to list the
revisions, the check is missing and quotes the refusal.

Two limits apply. `owner-approval` is a check of the plan phase, so the
lapse applies in full only while the change is in plan. The gate of each
later phase carries the flow's owner-approval checks of earlier phases,
with their `when`, and lists one only when it is missing: when no approval
counts and at least one approving answer or decision lapsed through an
added path that is not a test, doc or CHANGELOG path, or through a changed
`gates` answer or Gate changes section, whether a round covers it or not,
or when Board cannot list the plan's revisions, so it cannot tell; the
check then quotes Board's refusal. `next` then waits on the owner, and an
approval of the current revision passes it. So a plan rewritten in build,
review or land to loosen a gate goes back to the owner. A plan rewritten
there in its Outcome, Out of scope, UX or Data text, or its `ux`, `data`
or `lifecycle` answer, is not judged against the owner's approval again. And an answer's approval is judged against the approved revision's
record and text as Board holds them now, so it trusts that no one edits a
revision's files in place; only the Touch ID approval's digest notices
such an edit.

The `mockups` check compares versions too. An agreement names a version
record, `/artifacts/<id>/versions/<version>`, in a decision's `decides` or
an option's `refs`. It agrees the mockup whose artifact path is
`/artifacts/<id>`, or whose URL's last path segment is `<id>`, in that
version only. An agreement counts only when its version is the one the
plan's Mockups item names; otherwise the check is missing and names both.
A decision's `urls` and words, and an option's text, agree nothing.

Only a signature proves the owner chose. An answer's `by` and
`written_by`, and a decision's `by.person`, are claims any writer can make,
so a session that relays an approval the owner gave in chat records it and
then asks him to sign it in a round.

These routes still pass a gate without the owner:

1. A flow without `owner-approval`. An agent can write such a flow under
   `/flows/` and move the change onto it with `changes reflow`.
2. A direct phase edit. An agent can write the change record with a later
   phase. `github.merge` reads only the land gate, which has no owner check.
3. A hand-written approval question. The gate identifies the approval
   question by its `blocks` and its `approve` option id, so a question any
   writer files in that shape counts as `changes ask`'s, and an `approve`
   option worded "Reject /changes/<name>/plans/<id> of /changes/<name>"
   counts as approval.
4. An edited question. The gate reads the question's options as they are
   now, so editing an option's text after the owner answered changes what
   the answer counts for. Rewriting an answered option to name the current
   revision binds the old answer to the current plan.

Instructions, remedies and the rules of a `rule-paths` or
`planned-rule-paths` check may name
`{change}`, `{name}`, `{mount}`, `{repo}`, `{plan}`, `{head}`, `{suite}`,
`{draft}` (the name of the first attached `changes/flow/v1`) and `{board}`
(the board's root). A placeholder with no value is left out cleanly: the
text loses it, an inline code span it leaves empty goes too, runs of
spaces become one, and no space is left before punctuation. Other text in
braces stays.

Each gate reads only what its checks need: the change, the records it
references, its plan file, its suite, the diff, the rules plugin's
obligations on the plan's paths, the rules a check names, its
tickets' types, whether something is at each path an `exists` check
names, and the rules `rules.for-paths` finds on the plan's paths. A referenced record Board marks degraded satisfies nothing.

A check's `when` holds when each condition it gives holds: `route`,
`section`, `section_not`, `answers`, each of which the plan's answer must
equal, `answers_not`, which holds unless the plan gives each answer it names,
and `absent`. A plan that leaves out an answer `answers` or `answers_not`
reads keeps the check, missing with `changes::plan::no_answers`. `next`
lists each check of the phase whose `when` does not hold in `not_required`.

A `records` check whose `where` names `at_head` and `unchanged_by`, a list of
rules, also counts a record on an earlier commit when that commit is on the
head's first-parent chain and each commit after it edits only files those
rules list or the change's lifecycle `doc` when it is a Markdown file, one
whose path ends in `.md`, or is a merge whose second parent
is on the branch the mount follows and whose tree is the one `git merge-tree
--write-tree` gives, or is a fix commit. A commit that edits a file outside
the directory the mount shows does not count, even a fix commit. The
pass detail names those commits, and `changes.pr` lists them under Review. A
rebase leaves the record off the chain, so the detail says to merge main in
place of rebasing. A lifecycle `doc` of another kind, such as a Rust source
file, can hold code, so a commit that edits it needs a review of the head,
and the detail names the doc and says it counts only as a Markdown file. The
check reads the lifecycle record as the board holds it now, so a `.md` doc
can still carry behaviour: after a review, the record can be repointed at a
Markdown file that ships or compiles, such as a plugin's SKILL.md or a README
a crate includes with `include_str!`, and a commit that edits it keeps the
review. A rule the board does not hold lists nothing, and the detail names
it.

A fix commit is one that an attached `changes/fix/v1` names. The fix record
lives at `/changes/<name>/fixes/<n>` and holds `report`, the review report it
answers; `commits`, each a `commit`, whole or abbreviated, with the 1-based
numbers of the report's `findings` it answers; and `deviation`, text saying
how the fix departs from the plan, when it does. It counts only when the
report has no critical, high or medium finding, every finding number it
gives is one of the report's, and it gives no `deviation`. Otherwise the
check says why, and the head needs a new review. A review with only low
findings therefore takes one fix round without a second review, and a fix of
a medium finding needs a review of the fix range. The land gate's
`review-covered` check also bounds the round: it counts a fix commit only on
the first-parent chain after the head of the report the fix record answers,
and only before the first commit that a report with a critical, high or
medium finding, or a finding with no severity, reviews. Such a report at the
same head as the answered report ends the round at once. A fix record that
names a commit before its report's head does not count. The review gate's
`review` check does not apply this bound.

The development flow's gates:

| Leaving | Checks |
| --- | --- |
| plan | `plan-sections`, the eight sections; `considered`; `task`; `route`; `owner-approval`, unless the plan answers `ux` none and `data` none, a `plans/decision/v1` that a round the owner signed names, whose `refs` name the change and whose `decides` names a revision of the plan, or an attached answer that a round the owner signed names and binds, whose chosen option, in an attached question blocking the change, names a revision of the plan in its `approves`, or the owner's Touch ID approval of `changes.approve` for the current plan, on every route; `mockups` and `mockup-versions`, when the plan answers `ux` mockups; `data-signed`, an `understood` check of the data, when it answers `data` stored; `lifecycle-declared`, a `planned-rule-paths` check of `/rules/{repo}/lifecycle-paths`, when it answers `lifecycle` none; `lifecycle-record`, an `exists` check of `/changes/{name}/lifecycle`, when it answers `lifecycle` record; `gates-declared`, a `planned-rule-paths` check of `/rules/{repo}/gate-paths`, when it answers `gates` none or leaves it out; `gate-sections`, text under Gate changes, when it answers `gates` tightens or loosens; `loosening-decision`, the owner's decision or answer counted as `owner-approval` counts one but whose `refs` name the change, when it answers `gates` loosens; `obligations`, which does not block |
| build | `head`; `suite-run`, waivable; `tasks` |
| review | `review`, a report on `head`, or on an earlier commit when each commit after it edits only paths `/rules/{repo}/record-paths` lists or the lifecycle record's `doc` when it is a Markdown file, cleanly merges the branch the mount follows, or is a fix commit a `changes/fix/v1` names, with no critical or high finding; `design-conformance`, the `built` part of `mockups`, when the plan answers `ux` mockups; `paths`; `ui-paths` and `data-paths`, `rule-paths` checks of `/rules/{repo}/ui-paths` when the plan answers `ux` none and `/rules/{repo}/data-paths` when it answers `data` none; `lifecycle-paths`, the same check of `/rules/{repo}/lifecycle-paths` unless Board reads a `changes/lifecycle/v1` at `/changes/{name}/lifecycle`; `lifecycle-none-paths`, the same check when the plan answers `lifecycle` none, whether or not a record exists; `gate-paths`, a `rule-paths` check of `/rules/{repo}/gate-paths` when the plan answers `gates` none or leaves it out; `obligations-settled`, with the escape heading `Obligations left owed` |
| land | `test-sections`, What the tests prove and What the tests do not prove; `pull-request`; `rechecks`, which does not block, rechecks of two points, the latest recheck of each matching, when the plan answers `data` stored; `lifecycle-paths-at-land` and `lifecycle-none-paths-at-land`, the two review checks of `/rules/{repo}/lifecycle-paths` again, so each re-reads the diff at the recorded head and a record removed after review is gated; `gate-paths-at-land`, the review's `gate-paths` check again; `review-covered`, a `covered` check, so `board github merge` refuses a head whose commits no attached report covers |
| build, for a prototype | Never passes: `verdict` ends a prototype instead. |

Three layers identify a lifecycle change. The `lifecycle` answer is required,
so skipping it takes an answer of none. `lifecycle-declared` refuses that answer
when the plan's paths reach the lifecycle-paths rule. `lifecycle-paths`
refuses a diff that edits such a path until Board reads a
`changes/lifecycle/v1` at `/changes/<name>/lifecycle`, so rewriting or
removing the heading after the plan gate does not switch it off, and
`lifecycle-none-paths` refuses the same diff while the plan answers none,
even with a record present. Both run again at land. Board does not tie a
lifecycle record to the plan it describes, so a record written for an earlier
plan switches off `lifecycle-paths` for a later one; this is an accepted gap. The diff checks trust the head recorded on the
change, so moving that head or pushing after it is not gated. A repository with no
lifecycle-paths rule has only the answer, and `brief` warns about that.

The `gates` answer says whether a change changes a gate. A change loosens a
gate when it turns a refusal into a warning, lets an approval or a review
survive more commits, skips a check, or widens what a rule exempts.
`gates-declared` refuses an answer of none, or no answer, when the plan's
paths reach the gate-paths rule, and `gate-paths` refuses a diff that edits
such a path while the plan answers none, at review and again at land. A plan
that answers tightens or loosens names each gate it changes, and how, under
Gate changes. A plan that loosens a gate needs the owner's decision or
answer, counted by the same test as `owner-approval`, so a decision an agent
wrote does not count, even when the plan answers `ux` none and `data` none.
Board does not detect a loosening from the diff; the reviewer judges whether
the answer is true.

A check's `when.answers` holds when each answer it names equals the plan's.
When the plan record gives no typed answer for one, the check is missing
with the code `changes::plan::no_answers`, its actor is the agent whatever
the check's own actor, and its remedy says to write the plan again with
`answers`. A change keeps
the stored version of the flow it started under, so a change started
before the development flow named `answers` still follows the version
whose checks read the plan's prose with `section` and `section_not`, and
passes or fails as it did. In that version "No UI change" counts only when
a reason follows it, and "None" only as a word of its own followed by a
full stop, a colon or nothing. Each item of
the `### Mockups` list names one mockup, by its first URL or, without one,
by its first board path in inline code; other links are not mockups. The
`### Neighbours` list names the open changes and artifacts in the same
area and the components the design reuses; the gate checks that it
exists, and the reviewer judges what it says. A critic with a clean context writes the
`changes/conformance/v1` at `/changes/<name>/conformance/<n>`: it screenshots
the built page with Playwright, compares it with the named version of the
mockup, and lists each missing or different element, with `verdict` `match`
only when none is. A builder that cannot build an element stops and files a
`plans/question/v2` in place of a substitute, whose `blocks` names the
change and whose option with the id `accept` lists in `clears` the
conformance record and the difference's `id`, and names it in the
difference's `question`; the owner's signed answer to it that chose
`accept` clears that difference, and an answer that chose another option
clears nothing. One acceptance clears only the differences its `clears`
names, which the round shows in full and binds with the conformance
record, so it cannot clear a difference the owner did not see, one added to
the record later, or one in another change. A difference with no `id`
cannot be cleared this way, and a record that gives two differences the
same `id` clears none of them: each stays blocking with
`changes::ux::repeated_difference`. When an
answer to the question leaves a difference blocking, the detail names one
code: `changes::ux::question_not_owner` when no round the owner signed names
it with its current content, `changes::ux::question_unrelated` when the
question does not block the change, `changes::ux::question_not_accepting`
when it did not choose `accept`, and `changes::ux::question_unnamed` when
the chosen option's `clears` does not name the difference's record and
id, or the difference has no `id`. When the owner has already accepted a difference, the critic
names the answer in the difference's `accepted`. The gate reads that path,
attached or not, and the difference stops blocking when Board reads a
answer there that the owner signed, as the question route counts an
owner's answer, under the change's own folder or under `/projects/<repo>/`
for the change's repository, answering a question whose `blocks` names the
change. A record whose
differences are all settled this way passes whatever its `verdict` says.
Otherwise the detail names the difference and one code:
`changes::ux::acceptance_dangling` when Board reads nothing there,
`changes::ux::acceptance_not_answer` for another type,
`changes::ux::acceptance_not_owner` when no round the owner signed names
the answer with its current content, `changes::ux::acceptance_elsewhere` outside the change and
its project, `changes::ux::acceptance_unrelated` when its question does
not block the change, `changes::ux::acceptance_not_accepting` when the
answer did not choose its question's `accept` option, and
`changes::ux::acceptance_unnamed` when the chosen option's `clears` does
not name the difference's record and id. When Board holds the answer or its question but cannot
read it, the detail adds Board's code.
The newest record at the head, by its `at`, decides each
mockup version. `design-conformance` is waivable, so an owner's decision
or answer naming `<change>#design-conformance` passes a partial build or a page
Playwright cannot screenshot, such as an iOS or terminal screen. An attached understanding
check Board does not read fails an `understood` check. A repeating task
never reaches `done`, so drop it to release the `tasks` check. A run counts
toward `run` when it sits under `<suite>/runs/`, has no `fail` or `error`,
and names `head` in `versions`.

The typed answers of a plan snapshot move through these states:

| State | Event | Next state | Owner |
| --- | --- | --- | --- |
| no plan | `changes.plan` with answers, under a flow that names answers | snapshot with answers | the agent |
| no plan | `changes.plan` without answers, under a flow that names answers | no snapshot; refused with `changes::plan::no_answers` | the agent |
| snapshot without answers | the change is on a stored flow version that matches prose | unchanged; gates read the prose | Board |
| snapshot without answers | `changes.migrate` moves the change to the new flow version | snapshot copy without answers; checks that name an answer report missing | the agent writes the plan again |
| snapshot with answers | `changes.migrate` copies the plan | snapshot copy with the same answers | Board |
| snapshot | `changes.plan` again | a new snapshot; the old one is kept | the agent |

`changes.plan` checks the answers before it writes, and writes a snapshot in
one commit, so a crash leaves the previous snapshot or the new one. A
snapshot is never edited after it is written. A plan a migration writes
fresh has no answers, and a migration's copy of a plan carries the source's
answers unchanged, so a migration never invents an answer.

A change moves into `done` through these states:

| State | Event | Next state | Owner |
| --- | --- | --- | --- |
| last phase, pull request open | `advance`, gate passes | unchanged; refused `changes::land::not_merged` | the agent merges with `board github merge --change` |
| last phase, pull request closed unmerged | `advance` | unchanged; refused `changes::land::not_merged` | the agent drops the change |
| last phase, pull request merged | `advance`, gate passes | `done`, with `merge_commit_url` | Board |
| last phase, pull request open | `github.merge --change`; GitHub reports the merge | `done`, through `advance` | Board |
| last phase, pull request open | `github.merge --change`; a merge queue holds it | unchanged; `queued` is true | the agent runs `advance` once it merges |
| any open phase but plan, pull request merged | `sync` | `done`, after it closes the tasks the plan closes at merge, or left while another task is open | Board |
| last phase, no pull request | `advance`, gate passes | `done`; while a task the plan closes at merge is open, unchanged and refused `changes::land::no_merge` | Board; the owner closes the task |
| last phase, an attached task open that the plan does not close at merge | `advance` | unchanged; refused `changes::land::tasks_open` | the agent closes or names the task |
| last phase | gh fails | unchanged; refused `changes::land::gh_failed` | the agent checks `gh auth status` |

`advance` reads GitHub before it writes, so a crash or a refusal leaves the
change in its phase, and running it again reads GitHub again. It closes
the tasks the plan closes at merge after GitHub reports the merge and
before it writes the change, so a crash between them leaves those tasks
closed and the change in land; running `advance` or `sync` again skips
them and moves the change. `github.merge`
sends the merge before it runs `advance`; a crash between them leaves the
pull request merged and the change in land, and `advance` then moves it.
The write names the change's blob, so a concurrent writer makes it fail
with nothing written. A change in `done` or `dropped` never moves again.

The review gate's `paths` check reads the whole change's diff, whatever
range a review report covers: `git diff --name-only --no-renames
--merge-base <follow> <head>` in the repository the mount names, which
diffs from the merge base of `head` and `<follow>`, the ref the mount
follows as `board refs` reports it. It runs without the user's or
system's git config. A rebased change leaves out what the followed branch
gained, and a review of only the fix commits still checks every commit of
the change. The check fails, saying why, when the change has no head,
when nothing is at its mount, when its mount is a plain directory ("<mount>
is not a mount"), and when git cannot give the diff. A rename counts as
deleting one path and adding another. Each file it lists, by its path under
the mount, that no `paths` of the plan the change names matches with
SQLite's `GLOB` is a file the change adds to its plan's paths. The check
passes and its detail names those files, saying their rules were not in the
brief, and `pr` lists them in the pull request body. The change does not
write its plan again for them, and nothing about them is stored: each
reading computes them from the diff. The `ui-paths` and `data-paths` checks
read the same diff, so an added file those rules list still fails them.
An `obligations` check reads the diff too, in any phase. It asks for the
obligations on the planned paths and on each added file, with `*`, `?` and
`[` in the file's name escaped so the name matches only itself, so an
obligation on an added file blocks the check as one on a planned path does,
and its detail then says the obligations apply to the plan's paths or to the
files the change adds to them. It asks for the added files 100 to a call.
When the change has a head and git cannot list its diff, the `obligations`
check fails with `changes::gate::unmet` and git's reason. The `paths`
check's passing detail names at most ten added files and counts the rest.
A plan with no paths, or a diff git cannot list, fails the `paths` check
with `changes::paths::outside_plan`.

Commits match when one is a prefix of the other and both have at least 7
digits.

## The pull request body

`pr` returns:

- `command`: `gh pr create --title '<title>' --body-file '<file on disk>'`,
  quoted for a POSIX shell. Run it from a checkout of the repository on the
  change's `head`. The title is the change's `title` with its whitespace
  collapsed to single spaces.
- `pull_request`: when the newest of `pulls` is a `github/pull/v2`, the
  page its repository and number give. `command` is then `null`, because
  `gh pr create` would open a second pull request. `pr.md` is still
  written, with the same body as before the pull request existed. Send it
  to the open pull request with
  `board github pr-edit --number <n> --body "$(cat <file>)"`, which passes
  the boundary check; `<file>` is pr.md on disk.
- `unreadable`: the references that reach nothing or that Board marks
  degraded.

`pr` reads every reference, in any phase. A reference degraded only by a
broken reference of its own is still read.

| Section | From |
| --- | --- |
| (first) | The plan's Outcome. |
| Why | The plan's Problem. |
| Out of scope | The plan's Out of scope, when it has text. |
| What the tests prove | The plan's section of that name, then each attached `runs/run/v1`: suite, scope, results by outcome, summary. |
| What the tests do not prove | The plan's section of that name, then each run's limits: targeted, not clean, not on `head`, and each case that failed, errored or was skipped. Says so when no run is attached. |
| Review | Each attached `review/report/v1`: verdict, author, range, findings by severity. |
| Evidence | The change, the plan, and every reference with its type (`file` for a file that is not a record, `directory` for a directory), or the code that hid it. |
| Work in progress | The change's `over_limit`, when set. |
| Plan amendments | Each `changes/amendment/v1` since the last plan `plan` wrote, oldest first, with the headings it filled, when there are any. |
| Files added to the plan's paths | Each file the change's diff edits that no path of its plan matches, when there are any, as the review gate's `paths` check names them, at most 50 with a count of the rest. When the change has no head or git cannot list the diff, it says why instead. |
| `Closes <issue>` | The page of each `github/issue/v2` in `tickets`, from its repository and number. |

Plan headings match without case. A plan section holds its subsections, and
a `#` line inside a code fence is not a heading. An empty plan section
becomes a line that names it. The plan's sections are copied as written.
For a plan kept in a file, the sections come from the file at the change's
head, and Evidence cites the file as the plan. `pr` refuses, writing nothing,
when that file cannot be read there, with the code the plan reader gives (see
"A plan kept in a file").
Text from a referenced record is put on one line, so it cannot add a heading
or a list item. Paths and free text (a run's suite and summary, a case and
its note, a report's author) go in inline code; empty text shows as
`(empty)`. Each run names at most 20 failed, errored or skipped cases and
counts the rest. Evidence is listed by logical path, since a board path
has no URL.

## A plan kept in a file

A plan record whose `file` names a repository file is read from that file.
The gates, `next`, `brief`, `ask`, the tasks a merge closes and `pr` share
one reader, which runs git in the clone the change's mount names, as the
`paths` check does:

| The change's head | What the reader gives | Code |
| --- | --- | --- |
| Holds the blob the record names at the file's path | The blob's text | none |
| Is not recorded | No text | `changes::plan::no_head` |
| Holds no file at the path, is not in the clone, or the mount names no repository | No text | `changes::plan::file_missing` |
| Holds another blob at the path | No text, naming both blob ids and the head | `changes::plan::file_differs` |

With no text, each `sections` check is missing with the reader's detail,
and `advance` refuses with its code; `pr` and `ask` refuse with it. A check
whose `when` reads a plan section, such as the prose flows' ui-paths,
data-paths and lifecycle-none-paths, is missing with the same detail and
code, never left out as not required. `brief` warns with the code. The
tasks a merge closes are read from the plan only while it can be read, so
an unread plan names none and the merge's tasks stay owed. The remedy of a
missing `sections` check tells you to fill the sections in the file, since
`plan-amend` refuses such a plan. Send the plan again with `file` after
committing the file, which writes a new revision.

The record's note and the question `ask` files name the blob and the
command that prints it, `git cat-file -p <blob>`, run in the mounted
repository, so the owner can read the exact text being approved. The
`approve` prompt is titled by the file's first heading while git can read
the blob, and by the change's title otherwise.

The owner-approval check judges a file plan's revisions by the text of the
blob each record names, never by the note its `text` holds, so an edit to
the file's Outcome lapses an approval and an edit that only adds the two
test sections keeps it, as for a board plan. A revision whose blob git
cannot read counts as unreadable: an approval of it lapses, and when the
current revision's blob is unreadable every approval of an earlier one
lapses, in every phase. The approval's content digest covers the record,
whose `file` names the blob. A plan record with no `file` is read as
before. docs/architecture/security.md states the limits of a blob id as a name for the
approved text.

## The write guard

`claude-code/` holds a Claude Code mod, `board-changes`, that runs before
every Edit, Write and NotebookEdit. Install it with
`claude plugin install board-changes@board`. It needs `git`, and `board` on
`PATH` or in `~/.local/bin`, `/opt/homebrew/bin` or `/usr/local/bin`.

1. It places the file: it expands a leading `~/` from `HOME`, follows every
   symbolic link, and takes a file that does not exist yet from its nearest
   directory that does. A path it cannot place, such as `~user/x` or a link
   that leads nowhere, is admitted with a `changes::guard::unknown` line.
2. It finds the git repository that holds that directory, through its
   common directory, so a worktree counts as its repository. It lists the
   mounts of each board in `boards` of `$XDG_CONFIG_HOME/board/config.json`
   (by default `~/.config/board/config.json`). A mount holds the file when
   the file's repository is a worktree of the mount's `repo`, compared as
   spelled. When the repository's `origin` is a local path or a
   `file://` URL, a mount holds the file when that origin is a worktree of
   the mount's `repo`. Otherwise a mount holds the file when both
   repositories' `origin` remotes name the same repository; ssh and https
   forms, letter case and a trailing `.git` do not matter. So a separate
   clone is guarded too. A file that no mount holds is admitted, so plans,
   other board records, memory and scratch directories stay writable. A
   repository with no `origin` that is no worktree of a mount is admitted.
   A repository whose directory is listed in `boards`, or a worktree of
   one, is admitted even when another known board mounts it, because a
   board holds records and no code. Its board records, in the listed
   directory and in each linked worktree, are still refused with
   `changes::guard::board_record`. In a linked worktree the guard reads
   the mount records from the worktree's own branch, and the refusal names
   the worktree. A file inside a known board repository's git directory
   is refused with `changes::guard::unknown`, since the guard cannot tell
   a board record from other git data there. When the config cannot be
   read, a path that ends like a change or mount record is refused the
   same way. The guard compares the repository's directory
   with each listed directory, with symbolic links followed, and they must
   be equal: a board inside a larger repository does not exempt that
   repository. The listed directory
   must be the repository's main checkout. A listed directory that is
   itself a linked worktree exempts nothing, so its repository stays
   guarded. The guard reads this from the config. It does not test for a
   board root marker such as `.board/board.json`, because a code
   repository can commit a board of its own, as Board's own source does.
   Listing a code repository in `boards` exempts it and all its worktrees
   from the guard, so list only boards there.
3. Otherwise it reads the acting agent's first user message: a subagent's
   own, or the main conversation's. The first line that holds text must be
   `board-brief: /changes/<name>`, or `{` opening the JSON object
   `changes.brief` prints, whose `brief_line` field holds that line. Text
   may follow the object. The guard checks that line, and does not
   check that `changes.brief` produced it, so a parent agent can write the
   line itself.
4. It reads that change from each known board that mounts the file's
   repository, and takes the board whose change names, as its `mount`, a
   mount that holds the file. It admits the call when that change's
   `phase` is `build`; a paused change is advised to resume. When
   no board's change names such a mount, the first listed board that holds
   the change advises on the edit. The guard chooses no mount itself, so a
   repository mounted several times, such as at `/repos/<name>` and
   beneath another change, admits the builder of a change to any of those
   mounts. It then reads `<change>/prototype` with `board get`, and when a
   prototype record is there it asks `board check --healthy` whether Board
   reads it, because `board get` prints a degraded record as it prints a
   valid one. When a readable prototype record is there, the file's
   checkout must also be on branch `proto/<name>`. When the record there is
   degraded or of another type, the edit is admitted with a
   `changes::guard::unknown` line.

Before any of that, the guard refuses three kinds of file to every agent,
brief or not, because they change only through board commands: the board
config, each known board's change records (`changes/<name>.json`, its
`prototype.json` and its `plans/<stamp>.json`) and its mount records. A
plan's text, `changes/<name>/plans/<stamp>.md`, stays writable.

Only `board_record` refuses, and `unknown` in a board's checkout. Every other
code is advice: the edit runs and
the guard adds one line to the tool result that starts with the code, says
the edit ran, and names what to do. The guard remembers the last verdict on
each agent's edits of each mount, counting an edit that needed no advice. A
later edit by the same agent whose line would say what that verdict said,
apart from the file, runs with no line. A line that says something new, such
as another phase, branch or change, is given in full, and so is advice that
returns after an edit that needed none, such as a change paused again after
an edit in build. `unknown` advice and every refusal are given on every
edit. The guard keeps these verdicts until the mod reloads, and `/clear` or
`/resume` starts over:

- `changes::guard::board_record`: the file is the board config, a change
  record or a mount record. The refusal names the board command to use.

- `changes::guard::no_brief`: the first message starts with neither the
  brief line nor the brief as `changes.brief` prints it, or names a change
  no such board holds. Start a change and build from `changes.brief`.
- `changes::guard::not_building`: run `changes.advance` until the change is
  in `build`.
- `changes::guard::wrong_mount`: the brief's change is for another
  repository.
- `changes::guard::wrong_branch`: the brief's change is a prototype, and
  the file's checkout is not on `proto/<name>`.
- `changes::guard::unknown`: the path could not be placed, git, the config
  or `board` failed, or the conversation could not be read. The line says
  what failed. In a known board's checkout, or for a record-shaped path when
  the config is unreadable, the edit is refused; elsewhere it runs.

The guard sees only Edit, Write and NotebookEdit. It advises agents that
follow the process and refuses only Board's own records. When a lookup
fails for a file in a known board's checkout, it refuses with
`changes::guard::unknown`; for any other file it admits the edit with that
line. It cannot see:

- files written through Bash, such as `sed -i` or a heredoc;
- a prototype's builder that switches its checkout to `proto/<name>` for
  the edit and back before it commits. The guard reads the branch at the
  moment of the edit;
- a clone of a mounted repository with no `origin` remote, or one whose
  `origin` points somewhere else, such as a fork or an ssh host alias like
  `git@github-work:owner/name.git`;
- a brief line that a parent agent wrote by hand;
- a first message that has left the newest 4,096 entries of a conversation,
  or that a compaction replaced, before the agent's first guarded edit. The
  guard keeps a brief it has found for each session and agent until the mod
  reloads, and `/clear` or `/resume` starts over. With no brief kept and a
  full window of 4,096 entries, the guard advises with
  `changes::guard::unknown`, since the oldest row left may be one another
  agent wrote;
- an agent that lost a line of advice in a compaction. The guard has
  already given that line to the agent, so it is not given again for that
  mount until the verdict changes.

The guard advises on an edit of every mounted repository that is not itself a
known board, including the notes repositories a personal board mounts, such
as `/repos/notes`.

### The brief check

The same mod checks each Agent call whose prompt has a line that is
`board-brief: /changes/<name>`, or starts with a rendered brief whose
`brief_line` is one; either marks a builder's prompt. It takes the change
from that leading brief, else from the first such line, and drops any
punctuation after the path. A prompt that names a change only by its
path, as a reviewer's or a planner's does, is not checked and causes no
`board get`. The mod reads the change from each known board with
`board get`, and acts on the first board that holds it in `build`. Each
`get` may take up to 5 seconds, and the agent starts without waiting for
them. It reads the change's plan record the same way, and runs two checks:

- `changes::brief::no_line`: the brief line is not the prompt's first
  non-empty line. The advice names that first line. The edit guard reads
  the builder's first line, and Claude Code may put the session's context
  before the rest of the prompt. A first line with punctuation after the
  path is advised too, because the edit guard reads the path as written.
- `changes::brief::not_rendered`: no JSON object in the prompt that holds
  `brief_line` has the change's brief line, path, phase and plan text. The
  object may be pretty or compact, with its keys in any order and with text
  before or after it. The advice names the first field that differs, or
  says the prompt holds no JSON object with a `brief_line` field, and names
  the command that renders the brief.

`not_rendered` compares only those four fields, so it misses a brief
rendered in the same plan and phase whose other fields have changed since,
such as its rules, uses or warnings.

A failed check never blocks the call, and the mod never changes the call's
input: Claude Code's auto-mode classifier refuses a call whose input differs
from the input it reviewed. The agent runs with the prompt the lead wrote,
and the mod adds the advice to the lead's tool result once the agent
returns, so the lead fixes the prompt for the next builder. A prompt with no
brief line, a change no known board holds in `build`, and a `get` that fails
leave the call untouched. The check does not read the
subagent type or the tools the agent has.

`claude plugin test plugins/changes/claude-code` runs the mod's tests.

## Installing

Run `board plugin enable changes` in a board. Enabling writes the schemas to
`.board/types/changes/` and names the plugin in `.board/board.json`. The type
stays at v1 and changes in place while the plugin has one user; after such a
change, enable it again.

`start`, `prototype` and `verdict` call the tasks plugin through a nested
`board call`, which syncs and pushes a notes repo, so each may run for 120
seconds instead of Board's default limit.

## Tests

`crates/board-cli/src/tests/built_in/changes.rs` and its modules run the
`board` binary in process against real git repositories mounted beside the
board and a stand-in gh. They are the former pytest suite. The crate's own
tests cover the gates, the check kinds and `when` conditions the gates
interpret, the four flows of the configurable-flows design read and checked
against the flow schema, the WIP limit's window and origin forms, the pull
request body, the brief's fitting of rules, and the manifest and its
committed schemas.

## Asking the owner and what is owed after the merge

`changes.ask`, with `path`, `project` and `by`, the asking session or person,
on stdin, files one `plans/question/v2` through `plans.ask` and attaches it
to the change. Its approving option's `approves` names the current plan
revision, and its `refs` name each attached data understanding check and
the version record of each mockup the plan lists that Board holds, so one
answer passes `owner-approval`, `data-signed` and `mockups`. When the plan
answers `gates` loosens, the question quotes the plan's Gate changes
section and the approving option names that section, because the same
answer also passes `loosening-decision`. Its other option has none of
these fields. Run again, it finds the same open question and attaches it
once.

`changes.round --records <path>...`, run in the personal board, asks the
owner to sign with one Touch ID up to 20 answers and decisions, each named by
its board, its path and the SHA-256 of its content. It refuses before writing
with `changes::round::empty`, `changes::round::too_many`,
`changes::round::unread`, `changes::round::not_owner_record`,
`changes::round::unbound` (a typed field names a record the board holding
the answer or decision does not hold),
`changes::round::repeated_option` (an answer's question gives two options
one id), `changes::round::too_long` (a line too long to show whole, or
lines that together pass 1,200 characters, which the owner cannot read in
the signer's 20 seconds) or `changes::round::hidden_character` (a shown
part holds a control, bidirectional or zero-width character), and otherwise
returns `at`, `effect`, `state` (`asked`, `approved` or `refused`) and the
`items`. The same list gives the same effect, which the owner approves with
`board answer <effect> approve` in the effects band or Board.app.
`changes.round --unsigned true` writes nothing and lists, by board, the
attached answers and decisions of open changes that no signature covers.
The questions pane asks one round of the answers it recorded when its list
empties or the owner presses "Sign answers".

The development flow asks the rechecks at land without blocking, so a change
merges first. `changes.owed` lists each change done in the last 14 days whose
last phase has a missing check that does not block, with its detail and
remedy and the predict and edge questions of its understanding checks to ask
again. `changes.open` warns `changes::owed::rechecks` with the count while
that list is not empty.

`changes.ready` lists the changes that wait only on the owner. A change is
listed when it stands in its flow's last phase, every missing check there
that blocks is the owner's, and the owner has something to do: a missing
check of his, or an open question whose `blocks` names the change and that no
answer names. A change done in the last 14 days that still misses a check
of the owner's in its last phase that does not block is listed too, as
`changes.owed` would list it. To stay cheap, `changes.ready` reads the gate
only of a change an open question blocks, or one with a check of the
owner's in its last phase that can apply: a check whose `when` names a
`route` or `answers` that the change and its plan record do not give is
passed over before any gate is read. Each row has the change's `path`,
`title`, newest `pull`, `head`, its `kind`, the `check` it waits on (null
when only a question holds it), `waits_on`, what that check or question
asks, the `questions` that block it, the `days` since it was touched,
`failing`, and `done`, true for a done change that owes a recheck. `kind` is
`recheck` for an understanding check that does not block, `data-sign-off`
for one that does, `deviation` for a `mockups` check, and `land-choice` for
any other check or a question alone. Only a flow whose last phase has such
checks gives `data-sign-off` or `deviation`; the shipped development flow
gives `recheck` and `land-choice`. `failing` is `ci_failed` when the newest
attached run at the head failed, `conflict` when `git merge-tree
--write-tree` of the head against the branch the mount follows reports a
conflict, `stale` when reviews are attached and none covers the head, and
null otherwise. A branch that is only behind is not failing. A merge check
that git cannot answer within 2 seconds, or that would start after the
read's merge checks have spent 2 seconds in all, leaves `failing` null and
adds a `changes::ready::merge_unread` warning naming the change. Rows come
oldest first, with the failing ones last. `failing false` runs no merge
check and leaves every `failing` null. `questions` takes question paths and
lists only the changes those questions block.

A change in flight keeps the flow version it stored; `changes reflow --path
<change> --flow development` takes up these gates. A board that wants the
former gates writes its own `/flows/development`, which wins over the shipped
flow.
