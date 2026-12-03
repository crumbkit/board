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

`bypass/grant/v1` sits at `/bypasses/<id>`. Board refuses a put that
overwrites or removes a file under `/bypasses/` as
`board::put::written_once`:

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
  printed. A flow check's or the merge gate's scope names the check after
  `#`, and a gate that judged a plan revision or a head ends `@<pin>`.
- `class` is process, owner, signing or leak, set by Board from its
  registry of gates (docs/plugins/built-in/bypass/README.md).
- `by` is the session `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID`
  named. Board does not verify it, and no gate reads it.
- `change` names the change the bypass serves, `question` the owner's
  question, and `finding` a leak's gitleaks fingerprint or boundary
  finding id, never the matched text.

A grant's state is never stored: `list` and `check` derive it each time.
They read only records at `/bypasses/<id>` in the board the gate runs in,
never one elsewhere or in a mounted repository, and they read the class
again from the registry. A record whose class differs, whose `at` is after
now, whose window is over 24 hours or whose reason is short is `invalid`
and admits nothing.

## Capabilities

- `grant`: input `gate`, `scope`, `reason`, `confirm`, and optionally
  `for` (minutes, 1 to 1440, default 60), `change`, `finding`, `project`
  (where the owner's question is filed, default `bypass`).
  Output `path`, `class`, `until`, `state` (`active` or `pending`), and for
  a signed class `effect` and `question`, with `next`.
- `check`: input `gate` and `scope`. Output `admitted`, the `grant` and
  `how` (`granted` or `signed`); `waiting`, each live grant that admits
  nothing yet, with its `state` and `effect`; and `ignored`, each invalid
  record with `why`.
- `list`: input `days`, default 7. Output `grants`: every invalid grant
  first, then each grant whose `until` falls in the last days, newest
  first, each with its fields, `state` (`active`, `pending`, `refused`,
  `expired` or `invalid`), `how` and, for an invalid one, `why`. It writes
  nothing.

## Codes

- `bypass::grant::unconfirmed`: `confirm` is not `I bypass <gate> for
  <scope>`.
- `bypass::grant::reason_short`: the reason has fewer than 20 words.
- `bypass::grant::not_a_gate`: the code is no gate, a flow check's or the
  merge gate's scope names no check id, or a gate that judged a plan
  revision or a head has no `@<pin>`.
- `bypass::grant::no_asker`: a signed class needs a session in the
  environment to name as the question's asker.
- `bypass::grant::no_effect`: Board named no pending effect for the owner
  to sign.
- `bypass::board::refused`: Board refused a query, put or decide the call
  made; nothing more was written.
