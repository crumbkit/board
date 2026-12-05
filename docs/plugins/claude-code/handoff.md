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

When the count reaches the param `handoff-context-tokens`, the mod submits one
prompt that names the count and the limit and tells the session to follow the
handoff workflow now. The session gets this prompt even when it was told about
account usage earlier. A count back under the limit, as after `/compact`,
re-arms the prompt. Without a value in the board the limit is 280,000 tokens.

The limit is a token count, so it does not depend on the size of the window
the model reports. Version 0.1.1 compared a share of that window with
`handoff-context-share` instead, and a 1,000,000-token window kept that share
from being reached. Version 0.1.2 no longer reads `handoff-context-share`.

To change the limit, write a new default to the heuristic:

```bash
board -C ~/Code/board get /params/heuristics/handoff-context-tokens \
  | jq '.default = 300000' \
  | board -C ~/Code/board put /params/heuristics/handoff-context-tokens
```

`board -C ~/Code/board call params.get --name handoff-context-tokens` prints
the value in force. The mod reads `handoff-context-tokens` and
`handoff-usage-share` together with `board --personal call params.get` when
it first needs them, and again when it next needs them after its copy is over
5 minutes old. A measurement or the 30-second poll can start that refresh. So
a changed value reaches running sessions within 5 minutes, without a restart.
One `params.get` call takes about 0.36 seconds, which is too slow to run after
every turn. When `board` is missing or refuses, the mod keeps the value it
last read, or uses 280,000 tokens and 85% usage when it has read none, and
logs that once.

## Account usage

When a rate-limit window reaches `handoff-usage-share`, the mod submits the
same kind of prompt, once, and writes `trigger.json` in `board-handoff/` under
the account's Claude config directory. Every session on that account checks
the file every 30 seconds. A session whose own latest reading of that window
is under `handoff-usage-share` and newer than the trigger is not told, because
the trigger is stale for it. Its next reading at or over the share tells it
and writes a fresh trigger. A session whose reading is older than the trigger,
such as an idle one, or that has no reading of that window yet, is told, once,
until the window resets.

The mod acts only on a fresh reading.
`plugins/handoff/claude-code/hooks/register.ts::freshWindows` drops a window
whose reset time is missing or already past, or whose figure is not a
percentage between 0 and 100. When the payload carries `measuredAt`, an ISO
time or epoch milliseconds, it also drops a window measured more than
`MAX_READING_AGE_MS` (5 minutes) ago, measured more than `MAX_CLOCK_SKEW_MS`
(60 seconds) ahead of the session's clock, or whose `measuredAt` is a string
that is not a readable time. Claude Code refreshes the figure every turn, so a
reading older than a few turns is not current. A `measuredAt` up to 60 seconds
ahead is clock skew between processes, so it is not taken as a bad figure.
Only fresh windows update the session's own reading of each window and can
write or clear `trigger.json`. A window the payload leaves out is read as no
window, so a plan with no five-hour window never crosses one.
The session's own prompt says the figure came from Claude Code's reading in
its latest turn and how old that reading is. The `why` in `trigger.json` says
instead that another session took the reading and how old it was when that
session wrote the trigger, and a session told through the trigger also reads
when the trigger was written and how many minutes ago.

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
