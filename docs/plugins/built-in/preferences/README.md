# Preferences

This file holds detail for docs/plugins/built-in.md. The `preferences`
plugin keeps the owner's preferences as Markdown records,
`preferences/preference/v1`, at `/preferences/<name>.md` in any board.
plugins/preferences/README.md lists its fields, capabilities and codes.

## Scoped rules and refinement

A preference applies when every facet its `when` sets matches the session:
`board`, `repo`, `org` and `path`. A refinement names its parent in
`refines` and sets each of its parent's facets to a subset, so it applies
only where its parent does; `write` refuses one that does not narrow.
`load` shows only the most specific preference of a chain that applies,
and marks two refinements of one preference that both apply as
conflicting. A preference is guidance; a rule's `on_failure` stays the one
way Board refuses or warns.

## The session's facets

The `board` facet is the id of the session's board, as `board id show`
prints it (docs/architecture/records/ids/board.md), so two boards whose
folders share a name stay apart and moving a board's folder changes
nothing. A board that holds no id has no `board` facet until
`board id show --apply` gives it one. The block names the board by
`personal` or the last part of its root directory, and nothing matches on
that name. `repo` is the GitHub `owner/name` of the caller's `origin` and
`org` its owner. `path` holds each logical path of the caller's
directory. A directory no board holds or mounts has no `board` facet, so
a preference that sets `when.board` does not apply there.

## The block

`load` reads the board the call opened and the personal board. It lists
the role's preferences first, then `priority: high`, then by name, at most
45 lines of 150 characters within 9,000 bytes, and names those it left
out. Its budget is 100 ms at p90 (docs/architecture/performance/budgets.md).

## Migrating

`migrate` rewrites each untyped file of the board the call opened in the
layout `write` renders for the same preference, keeping the file's own
date and its body's text. Its `scope` becomes `when`: `all` becomes no
`when`, and the board's name, as the home script gave it, becomes
`when.board` with the board's id. A board that holds no id refuses such a
file in the dry run. The dry run also refuses a file holding a line the
layout has no place for, such as a comment, a blank line, an unknown key
or a value over several lines, and names that line. With `yes` it writes
them in one bulk commit, or nothing when any file is refused. Run it in
each board.

The `board-preferences` mod puts the block in each Claude Code session
(docs/plugins/claude-code/preferences/README.md).
