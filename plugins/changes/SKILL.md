---
name: changes
description: 'Walks one change to a repository from its plan to its pull request and gathers its records. Use it to start, resume or list work on a repository the board mounts, or for a /flow request.'
---

# changes

The gate is the contract. A change follows a flow, a list of phases, each
with an instruction and the checks that gate leaving it. `next` says what
the current phase still lacks, and `advance` moves on only when no check
that blocks is missing.

This skill says when to take each step and which calls need judgement. The
tools carry the rest: `board changes <word> --help` gives each word's flags
and the properties that go on stdin, `next` gives each phase's
`instruction` and each missing check's `remedy`, and the plugin's README.md
says what each word reads, writes and refuses. A refusal's message names its
next step. The leaves in `guide/` beside this file hold the detail.

## Which leaf to read

| When | Read |
| --- | --- |
| Writing or amending the plan | `guide/plan.md` |
| Starting a builder, attaching records, the write guard | `guide/build.md` |
| An approval, a signature, a waiver or a recheck | `guide/owner.md` |
| Advancing, merging, syncing, the work-in-progress limit, ending a change | `guide/land.md` |

## Steps

1. Every change does a task. Run
   `board -C <board> changes start --mount /repos/<name> --title '<title>' --task <task>`,
   or leave out `--task` to add a task titled as the change. Read every path
   in the output's `docs` and `surfaced`, and note each `obligations` entry
   and its `close` line. Ask before changing a file that matches an
   `ask_first` pattern.
2. Run `board -C <board> changes next --path /changes/<name>` whenever you
   start a phase or lose context; `board -C <board> changes open` lists
   the changes in progress. Do what `instruction` says and follow each missing check's
   `remedy`. When `ask` is set, only the
   owner or a reviewer can pass the checks left, so put `ask` to them. Stop
   where the change's `stop` says, or the flow's when it has none, unless
   told otherwise.
3. Write the plan (`guide/plan.md`), build it (`guide/build.md`), get the
   owner's checks (`guide/owner.md`), and land it (`guide/land.md`). Never
   move a phase with `board put`.

## Calls that need judgement

**Disjointness.** Before you write the plan, run `changes open` and compare
each open change's planned paths with yours. Two changes that edit the same
files cannot build at once unless one rebases on the other. Decide which
lands first, say so in the plan, and have the second rebase. Start a
builder only for a change whose files no change in build also edits, unless
the plans name the order.

**What goes in `considered`.** List each surfaced record you read and do
not build on, in groups that share one reason, with a line saying why it
does not apply. Cite the records you do build on in `uses`. The gates read
paths only in those fields, never in the plan's text, so a record named
only in prose counts as unread.

**When to ask the owner.** Ask when a check only the owner can pass is
missing, when the plan's `ux` or `data` answer is not none, when a
prototype has its answer, or when two open changes conflict and the order
matters to him. Ask through the plans skill. Do not ask about what a gate's
`remedy` already settles.

**When to pause new work.** Pause new work when more than five items wait
on the owner, or one has waited more than two days, and ask him one
question when the ranking is unclear. Pause a change with `changes pause`
and resume it with `changes resume`. The work-in-progress limit is in
`guide/land.md`.

**Prototype verdicts.** Record a verdict with `changes verdict --state
settled` only from the owner's own words: ask him for it in one sentence
and for the artifact version he means. Ask again when a prototype has had
no new round for three days. Record `abandoned` only when he says so.

## Prototypes

When the owner wants to try an idea, run
`board -C <board> changes prototype --mount /repos/<name> --question '<question>' --parent <task>`.
Start one builder from the brief it returns; the owner iterates with it
directly, and it commits and pushes only to `proto/<name>`.

## Runs

To run a change to a stop, such as on a "/flow" request, make one
`board -C <board> changes run` call with `--inline true` and follow the
returned brief's `steps` and `stopping`. Start new work with
`--mount /repos/<name> --title '<title>'` (`board ls /repos` lists the
mounts), or resume a change with `--path /changes/<name>`. Read the
request's words as flags:

- "plan this and stop" is `--through plan`.
- "up to review" or "until review" is `--until review`.
- "small: <title>" is `--flow small`, with that flow's own stop.
- "write a flow" is `--flow flow-authoring`, with `--mount /` or the mount
  of the repository the flow is for.
- A request that names no phase leaves the stop out, so the change's or
  the flow's stop holds.

When `stop.reached` is true, record `changes stop --reason reached` and
report to the person. An agent never moves its own stop. The README's
"Runs" section has the rest.

## Flows

A board's own flow at `/flows/<name>` wins over a shipped one. Run
`changes reflow` to move a change to another flow or take up an edit, and
start a change with `--flow flow-authoring` to write a flow. The README's
"Flows" section has the rest.

## Refusals that need judgement

- `changes::gate::unmet`: run `next` and fix each missing check.
- `changes::paths::outside_plan`: the plan has no paths, or git cannot list
  the diff. A file the diff edits outside the plan's paths does not refuse;
  `changes pr` lists it in the pull request body, so do not rewrite the
  plan for it.
- `changes::phase::final`: the change is done or dropped. To correct its
  plan, send the plan again with `"correct": true`; otherwise `start` a new
  change.
- `changes::guard::*`: read `guide/build.md`.
