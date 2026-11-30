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
- `question` and `chosen`, for an answer: the SHA-256 of the question the
  answer names, read in the same board, and the text of the option it chose
  there. The owner checks read an answer's meaning from its question (what
  it `blocks` and the text of the chosen option), so the round binds the
  question as well as the answer. A question that gives two options the
  same id has no chosen option: `changes round` refuses an answer to it,
  no item matches one, and no gate reads either option;
- `line`: what the owner reads. An answer's line gives the chosen option's
  id and text, the answer's words and the question's `blocks` in full, as
  `chose [approve]: <text> / words: <words> / blocks: <change> / asked:
  <question>`, and cuts only the question, to fit 1,200 characters. A
  decision's line gives what it `decides`, its `refs`, its `urls` and its
  text, all in full. Each part shown in full holds at most 600 characters,
  its label included, and the whole line at most 1,200, so a line never
  hides text a gate reads; a record with a longer part is refused rather
  than cut. The cut question keeps at least 60 characters;
- `bound`: each understanding check (`changes/understanding/v1`) and flow
  draft (`changes/flow/v1`) that a decision's `decides`, `refs` or `urls`
  name, or that the chosen option of an answer names, with the SHA-256 of
  its canonical JSON without its `rechecks`. Data sign-off and flow
  adoption read those records through the decision or answer, so rewriting
  one after the round, or writing one where the round found none, stops
  the item counting, while a recheck added later does not. Other records
  an item points at, such as the change, its plan revisions or a task,
  change routinely and stay bound by path; the plan's revisions are judged
  by the approval's revision rules.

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
| `changes::round::repeated_option` | an answer's question gives two options the same id |
| `changes::round::too_long` | a part of a line shown in full passes 600 characters, a line passes 1,200, or the lines of the round together pass 6,000, which the owner cannot read in the signer's 20 seconds |

Board stores a round at `/rounds/<id>` rather than at a time, as the plan
first said, because the same list then asks at the same path and gets the
same effect id. Two lists whose 16-digit prefixes collide still get different
effect ids, since the id covers the full SHA-256 of the shown record.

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
| built | memory of `changes round` | `round.rs` | every item reads, is an answer or a decision whose line fits, and the list holds 1 to 20 items whose lines fit together | asked, or refused with nothing written |
| asked | `/effects/pending/<id>` in the personal board | Board's effects | the owner answers with `board answer`, in the effects pane or Board.app | approved or refused |
| approved | `/effects/answered/<id>` with a `board/seen/v1` that holds the owner's signature | Board's effects | none; it is kept | approved |
| refused | `/effects/answered/<id>` with a refusing `board/seen/v1` | Board's effects | none; it is kept | refused |

Each item of an approved round has a state that observe computes on every
run and never stores. The item covers its record while the record at its
board root and path has the digest the round names and, for an answer, its
question has the digest the round names, and each bound record has the
digest the round names. Once the record, the question or a bound record
changes, the round covers nothing, and only a new round that names the new
content covers it again.

## How the gates read rounds

Observe reads the rounds only when a check of the current phase is an owner
check. It reads the personal board's answered `changes.round` effects with
one query. When there are any, it places each attached or accepted answer
and decision where it lives, with one `refs` call: a record reached through
a mount is named by the mounted board's root and its path there, as
`changes round` names it. An item matches a record when its board, path and
digest match and, for an answer, the question the gate reads for it (the
attached record at the path its `question` names) has the item's question
digest and chosen option text.

For each round with a matching item, observe then checks the round as
`changes round` would have built it:

1. A round with no items or more than 20, one whose lines together pass
   6,000 characters, or one kept at a path its items do not give, counts
   for nothing, since `changes round` never asks one.
2. Observe rebuilds every item from the current records, in the board each
   names, and the round counts only when the rebuilt list equals the signed
   one. A line or type that the records do not give means an agent wrote the
   round itself, so the round counts for nothing. A record or question that
   changed since means the round is stale.
3. It calls `Host::decided`, which checks the owner's signature against the
   allowed signers file.

The paths those rounds name form `Observed::covered`, with the answer a
signed `changes.approve` followed when that approval's statement binds the
answer's digest (`answer_digest`). An approval signed before rounds has no
`answer_digest`. It still approves the plan, but it covers no answer. The
predicate `gates::owner_gave` is true only for a path in that set.

A pending or refused round covers nothing. A board with no personal board
has no rounds, so nothing is covered there. When Board cannot read the
rounds, every owner check is missing and its detail ends with Board's
refusal. When Board cannot confirm one round, for example because its
signature no longer verifies, or cannot rebuild it, it passes over that
round, names it in the detail, and the other rounds still count.

## Approvals after plan

An approval counts only when the owner signed it, but the owner-approval
check that a later phase carries judges a lapse over every approving answer
and decision, signed or not. So a change past plan whose approval no round
covers yet keeps its phase, and still goes back to the owner when a later
revision adds a path that lapses that approval: any added path that is
not a test, doc or CHANGELOG path, as before rounds.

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
- `crates/board-plugin-changes/src/round/tests.rs::an_approved_round_covers_nothing_once_its_record_or_question_changes`
- `crates/board-plugin-changes/src/round/tests.rs::a_hand_written_round_of_twenty_one_items_covers_nothing_and_one_of_twenty_covers`
- `crates/board-plugin-changes/src/round/tests.rs::a_round_with_a_false_line_covers_nothing_and_one_with_the_true_line_covers`
- `crates/board-plugin-changes/src/round/tests.rs::a_round_board_cannot_confirm_is_skipped_and_the_others_still_count`
- `crates/board-plugin-changes/src/round/tests.rs::a_question_that_repeats_an_option_id_builds_and_matches_no_item_and_its_twin_does`
- `crates/board-plugin-changes/src/round/tests.rs::a_round_whose_lines_pass_the_reading_limit_is_refused_and_one_at_it_is_admitted`
- `crates/board-plugin-changes/src/round/tests.rs::a_decision_stops_counting_once_the_understanding_check_its_refs_name_is_rewritten`
- `crates/board-plugin-changes/src/round/tests.rs::an_answer_stops_counting_once_the_understanding_check_its_option_names_is_rewritten`
- `crates/board-plugin-changes/src/gates/tests/revision.rs::a_later_phase_waits_on_the_owner_when_an_added_path_lapses_an_uncovered_approval`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_signed_answer_does_not_approve_another_change_once_its_question_is_rewritten`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_hand_written_round_of_twenty_one_items_with_a_false_line_approves_nothing`
- `crates/board-plugin-changes/src/round/tests.rs::with_no_personal_board_no_round_covers_anything`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_labelled_answer_leaves_owner_approval_missing_until_the_owner_signs_a_round_of_it`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::round_refuses_each_bad_list_and_writes_no_effect_and_a_good_list_asks_once`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::unsigned_lists_an_attached_answer_until_a_round_covers_it`
- `plugins/plans/claude-code/tests/plans.test.tsx`, "a changes.round that
  fails keeps the answers for the next round"

## Invariants

- No gate counts an answer or a decision unless an approved round, or a
  signed `changes.approve` statement, names its path with its current
  content, and, for an answer, its question's current content, and the
  current content of each record it binds.
- A round counts only when every item it names, rebuilt from the current
  records, is the item the owner was shown.
- A round's effect id covers the board root, path, type and digest of every
  item, so a signature over one list never covers another.
- A round names at most 20 items, and its lines hold at most 6,000
  characters, no part shown in full over 600.
- A pending round that the owner never answers covers nothing, and a later
  round may name the same items.
