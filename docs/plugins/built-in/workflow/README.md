# The workflow and rules plugins

This file holds detail for docs/plugins/built-in.md. The `workflow` and
`rules` plugins are shipped Starlark folders, `plugins/workflow/` and
`plugins/rules/`, each a `plugin.json`, its schemas under `types/` and a
`main.star` (docs/plugins/starlark.md, Shipped folders). Their READMEs say
what each records and offers.

## Workflow

- `start`, `brief`, `next` and `list` read records with `board.get` and
  `board.records`, whose `board` field says which mount holds a record, and write one record with `board.put`. `start` writes
  with `expect = "none"`, so a change already at the path refuses it.
  `next` writes with the blob it read, so a `next` that another call
  overtook between its read and its write is refused and the first move
  stands. `crates/board-cli/src/tests/shipped_code.rs` runs that race.
- `list --context` reads each candidate task's references with
  `board.refs`. A record in a mounted board names targets, and a change its
  workflow and task, from that board's root, so the plugin puts the record's
  `board` before each.
- `list --context` compares real paths, in which each link is replaced by
  what it leads to. `board.refs` gives the real path of a target that
  resolves, but it ends the call for a path that does not. For the context,
  and for a target that does not resolve, the plugin runs the program
  `board refs --missing`, which also says where a path with nothing at it
  would be. It compares a path that Board cannot follow, such as one in a
  mount whose commit is missing, as written, and refuses
  `workflow::list::not_resolved` when `board` cannot run. A board's own copy
  of the plugin declares no programs, so it compares the context as written.
  On a board with about 1,600 changes, following the context adds
  about 0.6 s to a call, and each different target about 0.05 s.
- `approved` reads every `changes/approval/v1` and `v2` in one query each and returns
  before reading anything else when there are none, since `plans.waiting`
  calls it on every waiting line. It reads the reopen and stop records,
  whose times are in their names, and calls `plans.open` once, only when a
  change would otherwise stall for lack of activity and the caller gave no
  `asked`. `plans.waiting` gives `asked` from the questions it has already
  read, so the waiting line reads the open questions once. A call to
  `plans.open` that fails, as in a board without the plans plugin, counts
  no questions.
- The plugin declares the former names `changes` and `github` and ships
  their schemas byte for byte, which
  `crates/board-cli/tests/built_in_boundary/workflow.rs` checks against digests
  taken before the Rust plugins were removed.
- A call of a capability that `changes` or `github` offered before 0.2.0 and
  the plugin does not, such as `github.push` or `changes.round`, is
  refused with `board::plugin::no_capability`. The message says it was
  removed in release 0.2.0, and the hint says what replaces it, such as
  `git push` or `gh pr create`, or that nothing does. The plugin's
  `removed` list in `plugin.json` holds the table.

## Rules

- `for-path` reads every `rules/rule/v2` and `v1` with `board.records` and
  matches each rule's `paths` with a port of SQLite's GLOB in `glob.star`.
  `crates/board-cli/src/tests/shipped_code.rs` compares it with SQLite on
  every pattern of up to three characters over the GLOB metacharacters, and
  on curated patterns, against short texts.
- `for-path` finds the file a path names by running the program `board`:
  `get --json --fields location`, which reads no index, and `refs --missing`
  when `get` reads no file there. Asking `board.refs` in place of `get`
  would also find an `applies_to` that names the file through a link, and
  roughly doubled the time of a call on a large board.
- A mounted board's rule is matched below its `board`, the mount that holds
  it.
