# bypass

A Board plugin that gives every gate one way past it. An agent that a gate
refused records why it goes on, the owner sees each use, and a gate that
guards the owner's choice, signing or a leak waits for the owner.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable bypass

This writes the schemas it ships to `.board/types/bypass/`. An owner,
signing or leak grant also needs the plans plugin, which files the owner's
question.

## Records

`bypass/grant/v1` sits at `/bypasses/<id>` and is written once:

```json
{
  "$type": "bypass/grant/v1",
  "gate": "changes::wip::full",
  "scope": "/changes/x",
  "class": "process",
  "reason": "<at least 20 words>",
  "by": {"session": "local_0a1b"},
  "at": "2026-12-03T10:00:00Z",
  "until": "2026-12-03T11:00:00Z"
}
```

- `gate` and `scope` are the refusal's code and the `bypass_scope` it
  printed; a flow check's scope ends `#<check id>`.
- `class` is process, owner, signing or leak, set by Board from its
  registry of gates (docs/plugins/built-in/bypass/README.md).
- `change` names the change the bypass serves, `question` the owner's
  question, and `finding` a leak's gitleaks fingerprint or boundary
  finding id, never the matched text.

`bypass/break-glass/v1` sits at `/bypasses/<id>/break-glass`. It names the
`grant`, the `answer` that chose break-glass, the pending `effect` whose
signature ratifies the use, and `at`, when a gate first admitted through
it.

A grant's state is never stored: `list` and `check` derive it each time.

## Capabilities

- `grant`: input `gate`, `scope`, `reason`, `confirm`, and optionally
  `for` (minutes, 1 to 1440, default 60), `change`, `finding`, `project`
  (where the owner's question is filed, default `bypass`) and `by` (default
  the session `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID` names).
  Output `path`, `class`, `until`, `state` (`active` or `pending`), and for
  a signed class `effect` and `question`, with `next`.
- `check`: input `gate`, `scope` and `at_merge`, true for merge, the
  settings write and the board signature. Output `admitted`, the `grant`
  and `how` (`granted`, `signed`, `break-glass` or `answered`), the
  `break_glass` record it wrote or found, and `waiting`: each live grant
  that admits nothing yet, with its `state` and `effect`.
- `list`: input `days`, default 7. Output `grants`, newest first, each with
  its fields, `state` (`active`, `pending`, `refused` or `expired`), `how`
  and `break_glass`. It writes nothing.

## Codes

- `bypass::grant::unconfirmed`: `confirm` is not `I bypass <gate> for
  <scope>`.
- `bypass::grant::reason_short`: the reason has fewer than 20 words.
- `bypass::grant::not_a_gate`: the code is no gate, or an unmet flow
  check's scope names no check id.
- `bypass::grant::no_asker`: a signed class needs a session or person to
  name as the question's asker.
- `bypass::board::refused`: Board refused a query, put or decide the call
  made; nothing more was written.
