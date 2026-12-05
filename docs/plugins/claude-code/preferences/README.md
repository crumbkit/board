# The preferences mod

This file holds detail for docs/plugins/claude-code.md. It says what
`board-preferences` runs and what block it adds.

`board-preferences`, in `plugins/preferences/claude-code/`, adds the
owner's preferences to each Claude Code session as one block named
`boardPreferences`. It only reads.

As the session starts, the mod runs `board --json call preferences.load` in
the session's directory. Board maps the directory to the board that holds
or mounts it, as `rules.check` does. When no board holds the directory,
Board refuses with `board::config::not_found`, and the mod runs the call
again with `--personal`. That call has no board facet, so only the
personal board's preferences that name no board apply. The mod keeps the answer for the session and
sends it in the first request, and again after a compaction or `/clear`.

The block is the `text` that `preferences.load` wrote, with the budgets
docs/plugins/built-in/preferences/README.md gives. When Board refuses, is
missing, or does not answer within 10 seconds, the block names the failure
and says to run `board preferences load`. When neither the session's
directory nor a personal board is known, the mod adds no block.

The mod does not know the session's role, so it loads with none, and a
preference that sets `roles` is left out of its block. A session that has a
role runs `board preferences load --role <role>` itself.
