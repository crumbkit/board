# Rounds

This file holds detail for docs/architecture/writes.md. It says how the
owner signs a list of answers and decisions with one Touch ID, and how the
changes gates read that signature.

An answer's `written_by` and a decision's `by.person` are fields any writer
can set, so no gate reads them. An owner check (owner-approval, data-signed,
mockups, a waiver, a UX acceptance or clearance, and the flow-authoring
decision checks) counts an attached answer or decision only when the owner
signed it: an approved round names it with its current content, or a signed
`changes.approve` statement followed it.

## What a round is

`board --personal changes round --records <path>...` builds a round. For
each path it finds the board that holds the record, through the personal
board's mounts, and reads the record there. Each item names:

- `board`: the root of the board that holds the record, with symbolic links
  resolved, so one board has one name however a caller reaches it;
- `path`: the record's path in that board;
- `type`: `plans/answer/v1` or `plans/decision/v1`;
- `digest`: `sha256:` and the SHA-256 of the record's canonical JSON;
- `line`: what the owner reads, which is a decision's text, or an answer's
  question, the text of the option it chose and its words, cut at 240
  characters.

The round asks Board's existing `decide` for the capability `changes.round`
at `/rounds/<id>` in the personal board, showing `{"round": [items]}`. The
`<id>` is the first 16 hex digits of the SHA-256 of that shown record, so the
same list asks at the same path and gets the same effect id. The effect id
covers the board root, plugin, op, path and shown record, so the signature
covers every item and no other list. The statement is the `board/approve/v1`
approval that `Effect::approval` builds for every capability, signed in the
same namespace, so a round adds no statement layout and no namespace.

`changes round` refuses before it writes anything:

| Code | When |
| --- | --- |
| `changes::round::empty` | no path is given |
| `changes::round::too_many` | more than 20 different paths are given, because the owner reads the whole list in the signer's 20 seconds |
| `changes::round::unread` | a path reaches no record, or Board cannot read it, or Board cannot read the owner's rounds for `--unsigned` |
| `changes::round::not_owner_record` | a record is not a `plans/answer/v1` or a `plans/decision/v1` |

`changes round --unsigned true` writes nothing. It lists the attached
answers and decisions of this board's open changes that no signature covers,
by board, so an asker can build the next round from the list.

## The questions pane

The plans mod for Claude Code keeps the path of each answer it records.
When the answer it records empties its list, it runs `changes.round` once
with every recorded path, at most 20, and its toast says the round waits
for one Touch ID in the effects band. While recorded answers wait for a
round, the pane shows a "Sign answers" button that asks the same round.
When `changes.round` fails, the answers stay recorded for the next round,
and the toast gives Board's code and the `board changes round` command
that asks again.

## States

| State | Where it lives | Owner | Event that leaves it | Next state |
| --- | --- | --- | --- | --- |
| built | memory of `changes round` | `round.rs` | every item reads, is an answer or a decision, and the list holds 1 to 20 items | asked, or refused with nothing written |
| asked | `/effects/pending/<id>` in the personal board | Board's effects | the owner answers with `board answer`, in the effects pane or Board.app | approved or refused |
| approved | `/effects/answered/<id>` with a `board/seen/v1` that holds the owner's signature | Board's effects | none; it is kept | approved |
| refused | `/effects/answered/<id>` with a refusing `board/seen/v1` | Board's effects | none; it is kept | refused |

Each item of an approved round has a state that observe computes on every
run and never stores. The item covers its record while the record at its
board root and path has the digest the round names. Once the record changes,
the item covers nothing, and only a new round that names the new content
covers it again.

## How the gates read rounds

Observe reads the rounds only when a check of the current phase is an owner
check. It reads the personal board's answered `changes.round` effects with
one query. For each round with an item that names this board's root and an
attached or accepted answer or decision with the same digest, it calls
`Host::decided`, which checks the owner's signature against the allowed
signers file. The paths those rounds name, and the answer that a signed
`changes.approve` followed, form `Observed::covered`. The predicate
`gates::owner_gave` is true only for a path in that set.

A pending or refused round covers nothing. A board with no personal board
has no rounds, so nothing is covered there. When Board cannot read the
rounds, every owner check is missing and its detail ends with Board's
refusal.

## Crash points

1. `changes round` stops after reading its items and before `Host::decide`.
   Nothing is written. Run it again.
2. It stops after `Host::decide` writes the pending effect and before it
   prints. The effect stays pending. A rerun with the same list computes the
   same effect id, finds the pending effect and writes nothing new.
3. `board answer` stops while it writes. It writes the seen record and moves
   the effect from pending to answered in one commit, so both land or
   neither does.
4. Observe stops while it reads rounds. It writes nothing, and the next run
   reads again.
5. The questions pane stops after recording answers and before it calls
   `changes.round`. The answers stay uncovered, and
   `changes round --unsigned true` lists them for the next round.

## Fault tests

- `crates/board-plugin-changes/src/round/tests.rs::an_empty_list_and_one_over_twenty_refuse_and_twenty_with_repeats_are_admitted`
- `crates/board-plugin-changes/src/round/tests.rs::the_same_list_asks_at_the_same_path_and_another_list_at_another`
- `crates/board-plugin-changes/src/round/tests.rs::an_approved_round_covers_its_items_and_a_pending_or_refused_one_covers_nothing`
- `crates/board-plugin-changes/src/round/tests.rs::an_approved_round_covers_nothing_once_its_record_changes_or_in_another_board`
- `crates/board-plugin-changes/src/round/tests.rs::with_no_personal_board_no_round_covers_anything`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_labelled_answer_leaves_owner_approval_missing_until_the_owner_signs_a_round_of_it`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::round_refuses_each_bad_list_and_writes_no_effect_and_a_good_list_asks_once`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::unsigned_lists_an_attached_answer_until_a_round_covers_it`
- `plugins/plans/claude-code/tests/plans.test.tsx`, "a changes.round that
  fails keeps the answers for the next round"

## Invariants

- No gate counts an answer or a decision unless an approved round, or a
  signed `changes.approve` statement, names its path with its current
  content.
- A round's effect id covers the board root, path, type and digest of every
  item, so a signature over one list never covers another.
- A round names at most 20 items.
- A pending round that the owner never answers covers nothing, and a later
  round may name the same items.
