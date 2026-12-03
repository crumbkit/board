# Vendored starlark

This folder holds modified copies of two crates from crates.io:

- `starlark-0.14.3/`, starlark 0.14.3
- `starlark_syntax-0.14.2/`, starlark_syntax 0.14.2

Both are by the Starlark in Rust Authors and Facebook, Inc. and its
affiliates, from <https://github.com/facebook/starlark-rust>, and are
licensed under the Apache License, Version 2.0, whose text is in
[LICENSE](LICENSE). The copyright headers in their source files are kept.

## Modifications

Board changed these copies. Each changed file is one that a patch in
`patches/` touches, and the patches are the full record of the changes:

- `patches/trim.diff` removes what plugin code must not reach, caps
  repetition, and adds `starlark::any::HostState` with one
  `unsafe impl ProvidesStaticType`.
- `patches/cap.diff` adds `starlark::values::memory_limit`, a byte budget
  for the thread that evaluates, and charges it at each allocation and
  insert site.
- `patches/depth.diff`, applied after `cap.diff`, adds
  `starlark::values::memory_limit::set_depth_limit`: `repr`, `str`,
  `Display`, `Debug` and hashing count the levels they descend into a
  value. Past the limit, hashing returns an error and the others unwind,
  which `memory_limit::catch` turns into an error, so a deeply nested value
  cannot overflow the stack. `%` and the `'{}'.format` instruction catch
  the unwind themselves, so their error keeps the instruction's line.
- `patches/buffers.diff`, applied after `depth.diff`, adds
  `memory_limit::Held`, which counts a temporary Rust buffer against the
  budget while it lives, and holds the buffers of `split`, `rsplit`,
  `splitlines`, `sorted`, `reversed`, a string slice with a step and
  `tuple` of an iterable of unknown length.
- `patches/syntax.diff` makes starlark_syntax's lexer refuse the opening
  quote of an f-string when the dialect disables f-strings, so the parser
  never reads the expressions in its braces.

docs/plugins/starlark/upkeep.md says how the copies are made from the
crates.io sources and how to port the patches to a new release.
