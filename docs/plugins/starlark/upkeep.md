# Keeping the interpreter current

This file holds detail for docs/plugins/starlark.md. Board carries a trimmed
copy of starlark 0.14.3 and starlark_syntax 0.14.2 in `vendor/starlark/`,
wired in through `[patch.crates-io]` in the root Cargo.toml. Five patches
make it from the crates.io sources, and all are kept in
`vendor/starlark/patches/`:

- `trim.diff` removes what plugin code must not reach and caps repetition.
  It also adds `starlark::any::HostState`, the host state a run hands its
  builtins, with Board's one `unsafe` line:
  `unsafe impl ProvidesStaticType for HostState<T>`. It is sound because
  `T: 'static`, so `HostState<T>` is its own static type; a port must
  check that this still holds.
- `cap.diff` adds `starlark::values::memory_limit`, a byte budget for the
  thread that evaluates. The arena charges each value and raw block before it
  allocates it; dicts and sets charge 48 bytes for each entry inserted, at 18
  insert sites; and `join`, `replace`, `repr`, `str` and `*` check the buffer
  they are about to build. Its 43 lines in 13 existing files are the charge
  sites.
- `depth.diff`, applied after `cap.diff`, makes every walk into a value
  that starlark does not already bound count the levels it descends, past
  the limit `set_depth_limit` sets, in `memory_limit.rs` and five places in
  `values/layout/value.rs`: the two `collect_` methods of `Value`, its
  `Display` and `Debug`, and its `write_hash`, which returns the error
  where the others unwind. So a value nested 100,000 levels deep cannot
  overflow the stack. Equality and comparison keep starlark's own
  recursion limit (`values/stack_guard.rs`), and Board turns the garbage
  collector off, because it copies values recursively. `%` catches the
  unwind itself, and so does its constant folding in
  `eval/compiler/expr.rs`, which discards the error and compiles the
  expression to run later; a comment there says why compiling may go on.
- `buffers.diff`, applied after `depth.diff`, adds `memory_limit::Held`,
  which counts a temporary Rust buffer against the budget while it lives
  and returns the bytes when it is dropped. `split`, `rsplit`,
  `splitlines`, `sorted` (with its sort's scratch space), `reversed`, a
  string slice with a step and `tuple` of an iterable of unknown length
  hold the vector they build before the heap holds their result, since a
  split builds 16 bytes of slices for each byte of input and a range is
  lazy, so `reversed(range(1 << 30))` would build 8 GiB.
- `syntax.diff` makes starlark_syntax's lexer refuse the opening quote of
  an f-string (`f"`, `f'`, `fr"` or `fr'`) when the dialect disables
  f-strings, as Board's does. Upstream's lexer reads f-strings whatever
  the dialect says, and its parser reads the expressions in the braces
  recursively before it refuses the f-string, so brackets inside them
  would escape the source gate in `crates/board-plugin-code/src/nesting.rs`,
  which skips strings as text. A port must check that every other string
  form still ends where the gate's string scan ends it.

`vendor/starlark/README.md` names the crates' origin and licence and says
which files Board changed, and `vendor/starlark/LICENSE` holds the Apache
License 2.0 text, as the licence asks of a modified copy.
`crates/board-plugin-code/tests/vendored.rs` pins the vendored versions, the
SHA-256 of each patch and the SHA-256 of each file a patch changes, so a
change to a patch or to a patched file changes its digest there in the same
commit, and a patched file cannot drift from its patch.

## For each new upstream release

1. Unpack the release's crates.io sources and apply `trim.diff` with
   `git apply --3way`, then redo by hand the two Cargo.toml edits, because
   upstream's manifests use workspace form and the crates.io copies are
   normalised.
2. Port `cap.diff`, then `depth.diff`, `buffers.diff` and `syntax.diff`.
   Check each new allocation or insert site upstream added against the
   charge sites: an uncharged site is a gap in the cap. Check each Rust
   buffer a builtin builds in proportion to its input the same way: one
   that neither `check` nor `Held` counts is a gap. Check
   each new recursion into a value's children the same way: one that
   reaches no `nest`, `try_nest` or `stack_guard` is a gap in the depth
   limit, which `tests/nesting.rs` should catch.
3. Run starlark's own tests. 918 pass and 1 fails, the json 128-bit test
   the trim breaks; any other change needs a reason.
4. Run `crates/board-plugin-code`'s tests. The 13 memory probes in
   `tests/limits.rs` and `tests/probes.star` each must be refused at the cap
   and the next run must pass, so an uncharged site fails the gate. Two more
   probes build a value that is small on the heap but huge as JSON; they
   check that Board's JSON writer (`src/budget/json.rs`), which sits outside the
   patch, still refuses it quickly.
5. Regenerate the patches, update their digests, the patched files'
   digests and the version in `tests/vendored.rs`, and check
   `cargo deny check` for the crates the release brings.

The first release after 0.14.3 also raises the owner's question of offering
the cap upstream, which upstream's new `Evaluator::set_max_heap_size` may make
welcome.
