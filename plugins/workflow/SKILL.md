---
name: workflow
description: 'Workflows kept as records, and changes that move through their steps. Use it to start a change, to get the brief for its step, to move it on, or to list open changes.'
---

# workflow

A workflow at `/workflows/<name>` lists steps, each with an actor and the
brief that actor gets. A change at `/changes/<name>` follows one workflow for
one task. The plugin records where the change is; it checks nothing else.

## Start a change

1. Find the workflow: `board workflow list --workflows --context <project>`.
   The row with `execute: true` is the one to use for that project.
2. Run `board workflow start --task <task> --workflow <workflow>`. Add
   `--link branch=<branch>` or any other `--link <key>=<value>` the steps
   need. Pass `--name <slug>` when the task's title makes a poor name.

## Work a step

1. Run `board workflow brief --change /changes/<name>` and follow the text.
   Its first line, `board-brief: /changes/<name>`, says which change the
   work belongs to.
2. When the step is done, run `board workflow next --change
   /changes/<name>`. Add `--note '<what you did or found>'` for the next
   actor, and `--link pr=<url>` when the step made a pull request.
3. To leave a note without moving the change, add `--stay`. To jump to a
   step, or to stop, pass `--to <step>`, `--to done` or `--to dropped`.

When `next` is refused because the change moved after you read it, run
`board workflow list` to see where it is now, and run `next` again if the
step is still yours.

## See what is open

`board workflow list` lists each open change with its step, actor and the
latest note at that step. `--context <path>` keeps the changes whose task
sits under or references that path.

## Record an approval to land

When the owner says a change must land, run `board workflow approve
--change /changes/<name> --plan <plan> --through <step|done> --words
'<their words>' --source <answer or decision> --after <newest|none>`. Use
`--relayed_by <local_ id>` in place of `--source` when another session passed
on their message. `board workflow approved --stalled` lists approved changes
that are not moving, each with its cause; fix or raise each one.
`withdraw`, `release` and `reopen-approval` record the owner taking an
approval back, letting a change go, or undoing a record. When someone the
workflow's releasers do not list withdraws, releases or reverses an
approval, the change is stalled as `release_unlisted` until it is done or
dropped. A done or dropped change is never listed as approved.
