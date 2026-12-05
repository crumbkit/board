# The handoff mod

This file holds detail for docs/plugins/claude-code.md. It says when
`board-handoff` tells a session to hand off and what it writes.

`board-handoff`, in `plugins/handoff/claude-code/`, tells a session to hand
off before it runs out of context or account usage. The mod adds no
capability. Its prompt tells the session to load the handoff skill and
follow its workflow, and to use `board handoff write`, which the
built-in handoff plugin offers (docs/plugins/built-in/handoff.md), only
where `board plugin list` shows that plugin enabled. A board that has not
enabled it refuses the command with `board::plugin::not_enabled`.

## The context limit

After each turn Claude Code gives a mod the session's context and the
account's rate-limit windows (`session.measure`). The mod counts the tokens
in the session's context from `context.tokens` in that payload. Claude Code
leaves that count out only before the session has used any input tokens, such
as just after `/clear`. The mod reads such a payload as no reading: it makes no
context check that turn, re-arms nothing, and still checks usage.

When the count reaches 280,000 tokens, the mod submits one prompt that
names the count and the limit and tells the session to follow the handoff
workflow now. The session gets this prompt even when it was told about
account usage earlier. A count back under the limit, as after `/compact`,
re-arms the prompt.

The limit is a token count, so it does not depend on the size of the window
the model reports. Both limits, 280,000 tokens and 97% usage, are fixed in
the mod's `DEFAULTS`; version 0.1.5 stopped reading them from the board.

## Account usage

When a rate-limit window reaches 97% usage, the mod submits the
same kind of prompt, once, and writes `trigger.json` in `board-handoff/` under
the account's Claude config directory. Every session on that account checks
the file every 30 seconds. A session whose own latest reading of that window
is under 97% and newer than the trigger is not told, because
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
