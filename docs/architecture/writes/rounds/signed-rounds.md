# Signed rounds setting

This file holds detail for [rounds](README.md). It says how each board
chooses whether its owner checks need signed rounds, and what the changes
plugin reads to decide.

## The setting

A board keeps the setting at `/settings/signed-rounds`, a
`changes/signed-rounds/v1`:

| Field | Meaning | Type |
| --- | --- | --- |
| `$type` | Record type | const `changes/signed-rounds/v1` |
| `state` | Whether owner checks need signed rounds | `on` or `off` |
| `set` | When the owner was asked; orders the owner's approvals | timestamp |

A board with no record is off.

`board changes signed-rounds` says the board's state and why.
`board changes signed-rounds --state on|off` asks the owner through
Board's `decide`, for the capability `changes.signed-rounds` at
`/settings/signed-rounds`, showing the record it would write. The pending
effect goes to the personal board, as every decide's does, and names the
board's root. Once the owner approves with Touch ID, the same command run
again finds that effect, because it reuses the newest record already asked
for that state, and writes the record. Any agent may ask; only the owner's
approval writes. Both directions need the owner: turning on, because a
board that needs rounds passes no owner check without a signer, and
turning off, so that an agent cannot switch a board off to make its own
answers count. A refused request is asked again with a new record. The
command adds no statement layout and no signing namespace.

## Reading the state

`signed_rounds::reading::read` reads the state on each run and caches
nothing. A board is on when either:

- its record says `on`; or
- the newest approved `changes.signed-rounds` effect for its root, ordered
  by the `set` its record shows, says `on`. Each effect is confirmed with
  Board's `decided`, which checks the owner's signature.

So rewriting, removing or replaying the record leaves an approved `on` in
force, and only a newer approved `off` turns the board off. An `off` whose
`set` is more than 10 minutes after the reading clock is ignored, so an
approval dated far ahead cannot win every later comparison. An approval
Board cannot confirm is passed over and named in the reason.

A record Board cannot read (degraded, the wrong type, or not parsing) and
approvals Board cannot read make the board read on, and the reason names
`changes::signed_rounds::unreadable` with Board's refusal. A personal
board that is not named in the known boards file holds no approvals.

## What changes with the state

Observe reads the state once with the owner's rounds, whenever an owner
check runs (`phases::observe::covered`). `changes owed` reads it once for
every change it observes. Rounds the owner signed and signed
`changes.approve` approvals count in both states.

On a board that is off, `signed_rounds::apply` adds to what owner checks
count each attached or accepted answer whose `written_by` or `by.person`
is set, and each decision whose `by.person` is set and that no hook wrote,
as before rounds. Each counts for every record its typed fields name,
without a digest. What an answer means is still read only from the typed
fields of the option it chose, so an answer to a `plans/question/v1`
counts as the owner's but approves, clears and concerns nothing, on every
board. `signed_rounds::labelled` is the one place that decides which
labelled records count.

On a board that is on, nothing differs from rounds alone.

A missing owner check's detail and remedy say whether the board is on and
why. `changes round` asks nothing for a record whose board is off and lists
it under `not_required`, and the questions pane drops those answers
without a message. `changes round --unsigned true` lists nothing for a
board that is off.

The gates read the setting of the board that holds the change. `changes
round` reads the setting of the board that holds each record, so a record
kept in a mounted board that is off is not asked for even when the change's
board is on; turn the mounted board on to sign it.

## Crash points

1. The command stops after `decide` writes the pending effect. A rerun
   finds the same record and asks with the same effect id.
2. The rerun stops after the owner approves and before the record is
   written. If the approval says `on`, the board already reads on. If it
   says `off`, the record still says on, so the board reads on until a
   rerun writes the record. Every crash leaves the stricter state.
3. The record is written in one commit, whole or not at all.
4. A read writes nothing; the next run reads again.

## Limits

An agent that removes an approval with git outside Board, or rewrites the
known boards file, can make a board read off, as for any approval
([effects](../effects.md)). A Board older than this setting ignores the
record (`board check` lists it as an unknown type), so a Mac that has not
upgraded passes an on board's checks with labelled answers until it
upgrades. A board receives the schema when Board's upgrade re-enables the
changes plugin; until then `--state on` is refused with
`record::unknown_type`.
