# The handoff mod

This file holds detail for docs/plugins/claude-code.md. It says when
`board-handoff` tells a session to hand off and what it writes.

`board-handoff`, in `plugins/handoff/claude-code/`, tells a session to hand
off before it runs out of context or seven-day account usage. The mod adds
no capability. Its prompt tells the session to load the handoff skill and
follow its steps, and to use `board call handoff.write`, which the built-in
handoff plugin offers (docs/plugins/built-in/handoff.md), only where `board
plugin list` shows that plugin enabled. A board that has not enabled it
refuses the command with `board::plugin::not_enabled`.

## The context limit

After each turn Claude Code gives a mod the session's context and the
account's rate-limit windows (`session.measure`). The mod counts the tokens
in the session's context from `context.tokens` in that payload. Claude Code
leaves that count out only before the session has used any input tokens, such
as just after `/clear`. The mod reads such a payload as no reading: it makes no
context check that turn, re-arms nothing, and still checks usage.

When the count reaches 280,000 tokens, the mod submits one prompt that
names the count and the limit and tells the session to hand off now. The session gets this prompt even when it was told about
account usage earlier. A count back under the limit, as after `/compact`,
re-arms the prompt.

A session that runs through compaction, such as a long-running orchestrator
that relies on Claude Code's auto-compaction, can opt out of the context
prompt and keep the usage prompt. The mod skips the context check for a
session whose id names a file in `board-handoff/compacts/` under the
account's Claude config directory, such as
`~/.claude/board-handoff/compacts/<session id>`; what the file holds does
not matter. `/handoff-compacts` writes that file for the session it runs in,
and an agent can write it from the shell. Deleting the file turns the
context prompt back on at the next turn.

The limit is a token count, so it does not depend on the size of the window
the model reports. Both limits, 280,000 tokens and 97% of the seven-day
window, are fixed in the mod's `DEFAULTS`, and the mod reads no setting from
the board.

## Account usage

When the account's seven-day window reaches 97% usage, the mod submits the
same kind of prompt, once, and writes `trigger.json` in `board-handoff/` under
the account's Claude config directory. The prompt and the file name the
account's email and plan, as `claude auth status` prints them before and after
`claude /usage`; a check during which the account changed asks no handoff and
says so in the log. When `claude auth status` fails or names no email, the
figure still counts, the prompt names "an account the mod could not name", and
the file holds no account. The five-hour window prompts no
handoff, because it resets within hours, and a five-hour trigger that an
earlier version of the mod left tells no session. Every session on that
account checks the file every 30 seconds. A session whose own latest reading
of that window is under 97% and newer than the trigger is not told, because
the trigger is stale for it. Its next reading at or over the share tells it
and writes a fresh trigger. A session whose reading is older than the trigger,
such as an idle one, or that has no reading of that window yet, is told, once,
until the window resets.

A usage reset lowers a window's share but keeps its reset time. So when a
session measures that window 10 points or more under its share, the mod marks
the trigger expired. The margin keeps a session whose reading lags from
clearing a real crossing. Each session that sees the expired trigger can then
be told again if the window crosses later.

## Handoff lines

When the told turn ends, the session shows `handoff: cd <dir> && claude
--resume <id>  # <its handoff line>` and keeps it in `sessions/<id>.json`,
with the keys of the crossings it was told about (`context-tokens` for the
context limit). `/handoff-lines` prints every session's line. The mod does not
end a session and cannot make the model obey the prompt.
