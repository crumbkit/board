# The rules mod's upgrade block

This file holds detail for [../rules-claude-code.md](../rules-claude-code.md).
It says how the rules mod tells a session that a Board upgrade is waiting.

The session-start hook runs `board --json upgrade check` beside
`rules.check`. When check names `board upgrade apply`, says Board is a
release build, and does not find it below `min_board`, the hook runs
`board --json upgrade apply` itself, with what is left of the start check's
120 seconds, and needs at least 10 of them. It never runs apply on a source
build. When the answer names steps, an apply, or notes in `/notes/` that
other machines left and this machine has not shown, the first message carries
a `boardUpgrade` block. The block gives one line saying what apply did or the
code it failed with, each other step with why it is needed, and each note's
heading with its first 40 words, within 1,500 words in all. When the first
message has already gone, the block follows as one hidden row. The step text tells the agent to run each step through its
shell, and to file one question with `plans.ask`, titled "Install the newest
Board on this machine", when the harness refuses one. Every machine uses that
title, so the questions deduplicate.

The mod keeps the blob ids of the notes it showed in
`$XDG_STATE_HOME/board/notes-shown.json`, up to 200 of them, so each note shows
once per machine. A note the 1,500-word cap left out is not kept, so it shows
in a later session. A check that fails puts its code in the block, so the
session knows the upgrade state is unknown. `plugins/rules/claude-code/hooks/upgrade.ts`
builds the block, and `docs/architecture/released/upgrading.md` says what
check and apply do.
