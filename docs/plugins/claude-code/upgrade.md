# The rules mod's upgrade block

This file holds detail for [../rules-claude-code.md](../rules-claude-code.md).
It says how the rules mod tells a session that a Board upgrade is waiting.

The session-start hook runs `board --json upgrade check` beside
`rules.check`. When the answer names steps, or notes in `/notes/` that this
machine has not shown, the first message carries a `boardUpgrade` block. The
block lists each step with why it is needed, and each note's heading with its
first 40 words. The step text tells the agent to run each step through its
shell, and to file one question with `plans.ask`, titled "Install the newest
Board on this machine", when the harness refuses one. Every machine uses that
title, so the questions deduplicate.

The mod keeps the blob ids of the notes it showed in
`$XDG_STATE_HOME/board/notes-shown.json`, up to 200 of them, so each note shows
once per machine. A check that fails puts its code in the block, so the
session knows the upgrade state is unknown. `plugins/rules/claude-code/hooks/upgrade.ts`
builds the block, and `docs/architecture/released/upgrading.md` says what
check and apply do.
