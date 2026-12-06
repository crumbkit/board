# The workflow and rules plugins

This file holds detail for docs/plugins/built-in.md. The `workflow` and
`rules` plugins are shipped Starlark folders, `plugins/workflow/` and
`plugins/rules/`, each a `plugin.json`, its schemas under `types/` and a
`main.star` (docs/plugins/starlark.md, Shipped folders). Their READMEs say
what each records and offers.

## Workflow

- `start`, `brief`, `next` and `list` read records with `board.get` and
  `board.records`, and write one record with `board.put`. `start` writes
  with `expect = "none"`, so a change already at the path refuses it.
  `next` writes with the blob it read, so a `next` that another call
  overtook between its read and its write is refused and the first move
  stands. `crates/board-cli/src/tests/shipped_code.rs` runs that race.
- `list --context` reads each candidate task's references with
  `board.refs`. A record in a mounted board names targets from that board's
  root, which plugin code cannot see, so the plugin also tries each target
  below every folder above the record.
- The plugin declares the former names `changes` and `github` and ships
  their schemas byte for byte, which
  `crates/board-cli/src/tests/built_in/workflow.rs` checks against digests
  taken before the Rust plugins were removed.

## Rules

- `for-path` reads every `rules/rule/v2` and `v1` with `board.records` and
  matches each rule's `paths` with a port of SQLite's GLOB in `main.star`.
  `crates/board-cli/src/tests/shipped_code.rs` compares it with SQLite on
  every pattern of up to three characters over the GLOB metacharacters, and
  on curated patterns, against short texts.
- A mounted board's rule is matched below each folder above it, as the
  workflow plugin resolves references.
