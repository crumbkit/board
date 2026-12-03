---
name: bypass
description: 'Bypasses a gate that refused, with a reason that is recorded and shown to the owner. Use it when a gate refuses and fixing the cause or waiting is worse than going on.'
---

# bypass

Every gate can be bypassed. A gate is a refusal of an action Board could
perform, made because a policy says no. A refusal because Board cannot act,
such as bad JSON or a held lock, is no gate: fix its cause.

## Bypass a gate

1. Fix the cause when you can. Bypass only when fixing it or waiting is
   worse than going on.
2. Take the code and the `bypass_scope` the refusal printed, and run:

       board bypass grant --gate '<code>' --scope '<scope>' \
         --reason '<at least 20 words>' --confirm 'I bypass <code> for <scope>'

   The reason says what refused, why fixing it or waiting is worse, and
   what puts it right. The owner reads it. Add `--change /changes/<name>`
   when the bypass serves a change, and `--for <minutes>` for a window
   other than 60 minutes, at most 1440.
3. Run the refused command again before `until`. It needs no flag.

A process grant counts at once. An owner, signing or leak grant waits for
the owner: `grant` gives the pending effect, which the owner signs with
`board answer <effect> approve` and Touch ID, and a question. When the
owner cannot sign, an answer choosing `break-glass` lets it through, and
the use is shown until the owner signs or refuses the effect. An owner
grant whose question was answered `signed` lets the change go on until
merge.

`board bypass list` shows the grants of the last 7 days with their state;
`--days` reaches further back.

## Codes

- `bypass::grant::unconfirmed`: pass `--confirm` exactly as the hint gives it.
- `bypass::grant::reason_short`: write at least 20 words.
- `bypass::grant::no_asker`: an owner, signing or leak grant files a
  question that names who asks; set `BOARD_SESSION`, or pass the input as
  JSON on stdin with `"by": {"session": "<id>"}`.
- `bypass::grant::not_a_gate`: the code is no gate, or an unmet flow check's
  scope names no check id (`/changes/<name>#<check id>`).
