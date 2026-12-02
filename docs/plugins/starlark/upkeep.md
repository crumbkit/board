# Keeping the interpreter current

This file holds detail for docs/plugins/starlark.md. Board carries a trimmed
copy of starlark 0.14.3 and starlark_syntax 0.14.2 in `vendor/starlark/`,
wired in through `[patch.crates-io]` in the root Cargo.toml. Two patches
make it from the crates.io sources, and both are kept in
`vendor/starlark/patches/`:

- `trim.diff` removes what plugin code must not reach and caps repetition.
- `cap.diff` adds `starlark::values::memory_limit`, a byte budget for the
  thread that evaluates. The arena charges each value and raw block before it
  allocates it; dicts and sets charge 48 bytes for each entry inserted, at 18
  insert sites; and `join`, `replace`, `repr`, `str` and `*` check the buffer
  they are about to build. Its 43 lines in 13 existing files are the charge
  sites.

`crates/board-plugin-code/tests/vendored.rs` pins the vendored versions and
the SHA-256 of both patches, so a change to either changes its digest there
in the same commit.

## For each new upstream release

1. Unpack the release's crates.io sources and apply `trim.diff` with
   `git apply --3way`, then redo by hand the two Cargo.toml edits, because
   upstream's manifests use workspace form and the crates.io copies are
   normalised.
2. Port `cap.diff`. Check each new allocation or insert site upstream added
   against the charge sites: an uncharged site is a gap in the cap.
3. Run starlark's own tests. 918 pass and 1 fails, the json 128-bit test
   the trim breaks; any other change needs a reason.
4. Run `crates/board-plugin-code`'s tests. The 13 memory probes in
   `tests/limits.rs` and `tests/probes.star` each must be refused at the cap
   and the next run must pass, so an uncharged site fails the gate.
5. Regenerate both patches, update their digests and the version in
   `tests/vendored.rs`, and check `cargo deny check` for the crates the
   release brings.

The first release after 0.14.3 also raises the owner's question of offering
the cap upstream, which upstream's new `Evaluator::set_max_heap_size` may make
welcome.
