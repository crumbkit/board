# What a plugin reaches, and its review

This file holds detail for docs/plugins/starlark.md.

## Reach

A plugin never signs, sees no credential, and never reads or writes a
path with a `.board` segment, under `/effects/` or `/orders/`, or under the
`effects/` or `orders/` folder at the root of a mount, such as
`/repos/team/effects/` (`board::plugin::protected`). Segments compare
without case, and a `.` or `..` segment is refused too. It writes only the
plugin's own types (for a copy, those of the built-in plugin it customises,
whatever the copy's record lists in `writes`; for a board's own plugin, the
types its record lists in `writes`) and anything under
`/plugins/<name>/data/`; any other type is `board::plugin::undeclared_write`.
Both checks catch a plugin writing what it never meant to. Neither is a
security boundary, and neither are the limits in
[builtins.md](builtins.md): review before install keeps
harmful plugins out of a board.

## Review before install

A plugin is reviewed before its code reaches a board, and Board does not
check for a review when the code runs. Board's own plugins are
reviewed in their pull request. Before an agent writes or
changes a board's `/plugins/<name>/plugin`, `main.star` or a module
`main.star` loads, it puts a brief at `/reviews/plugin-<name>-<blob8>/brief`,
where `<blob8>` is the first 8 characters of the code blob it will write
([starlark.md](../starlark.md), Writes). The code blob covers `main.star` and
every module it loads, so editing any one of them needs a new review. The
brief's `subject` pins `/plugins/<name>/main.star` at the blob it will
write, and its `focus` names each module `main.star` loads with that
module's blob, because a brief's subject pins one record. The agent then
runs `board review run`, which starts a reviewer with no other context. The review
checks that the code does what the record's summary says, that its `writes`
and `board.call` targets are what that needs, that it changes or deletes no
record it should not, that nothing works around a limit or the protected
paths, and, for a copy, the diff from the shipped source. The agent writes
the plugin only after a report that approves, and names that report in its
commit message.
