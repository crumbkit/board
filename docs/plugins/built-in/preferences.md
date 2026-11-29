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

The `board` facet is `personal` for the personal board. Another board is
named by the last part of its root directory, lowercase, with each run of
other characters made one `-`, such as `studio` for `~/Code/studio`. `repo`
is the GitHub `owner/name` of the caller's `origin` and `org` its owner.
`path` holds each logical path of the caller's directory. A directory no
board holds or mounts has no `board` facet, so a preference that sets
`when.board` does not apply there.

## The block

`load` reads the board the call opened and the personal board. It lists
the role's preferences first, then `priority: high`, then by name, at most
45 lines of 150 characters within 9,000 bytes, and names those it left
out. Its budget is 100 ms at p90 (architecture/performance/budgets.md).

## Migrating

`migrate` adds `$type` to each untyped file of the board the call opened
and replaces its `scope` line: `all` becomes no `when`, and the board's
name becomes `when.board`. With `yes` it writes them in one bulk commit,
or nothing when any file is refused. Run it in each board.

The `board-preferences` mod puts the block in each Claude Code session
(claude-code/preferences.md).
