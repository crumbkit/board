# Rounds

This file holds detail for docs/architecture/writes.md. It says how the
owner signs a list of answers and decisions with one Touch ID, and how the
changes gates read that signature.

Signed rounds are on only for a board the owner lists in the signed-rounds
file beside the allowed signers file
([signed rounds](../signed-rounds/README.md)); this file describes a board
that is on. An answer's `written_by` and a decision's `by.person` are fields
any writer can set, so no gate there reads them. An owner check (owner-approval, data-signed,
mockups, a waiver, a UX acceptance or clearance, and the flow-authoring
decision checks) counts an attached answer or decision only when the owner
signed it: an approved round names it with its current content. A signed
`changes.approve` covers no answer. It counts only as the owner's approval
of the plan revision its statement names: for owner-approval, and for any
other check that counts that approval, such as flow-authoring's
owner-confirms (`gates::kinds::owners_judged`).

## What a round is

`board --personal changes round --records <path>...` builds a round. For
each path it finds the board that holds the record, through the personal
board's mounts, and reads the record there. Each item names:

- `board`: the root of the board that holds the record, with symbolic links
  resolved, so one board has one name however a caller reaches it;
- `path`: the record's path in that board;
- `type`: `plans/answer/v1`, `plans/answer/v2` or `plans/decision/v1`;
- `digest`: `sha256:` and the SHA-256 of the record's canonical JSON;
- `question` and `chosen`, for an answer: the SHA-256 of the question the
  answer names, read in the same board, and the text of the option it chose
  there. The owner checks read an answer's meaning from its question (what
  it `blocks` and the typed fields of the chosen option), so the round
  binds the question as well as the answer. A question that gives two options the
  same id has no chosen option: `changes round` refuses an answer to it,
  no item matches one, and no gate reads either option;
- `question_path`, for an answer: the question's path, as the answer's
  `question` field gives it, so a reader sees which question the digest
  names;
- `line`: what the owner reads. An answer's line gives the chosen option's
  id and text, its `approves`, its `clears` as `<conformance>#<id>` and its
  `refs`, the answer's words, the question's `blocks` and who wrote the
  answer in full, as `chose [approve]: <text> / approves: <revision> /
  clears: <record>#<id> / refs: <paths> / words: <words> / blocks: <change>
  / by: <by and written_by> / asked: <question>`, and cuts
  only the question, to at most 160 characters with its label. A
  decision's line gives what it `decides`, its `refs`, its `urls`, its
  text and who wrote it, all in full. The `by` part shows each part of the
  record's `by` and its `written_by`; no gate reads them, but they help the
  owner spot a record he did not give. Each part shown in full holds at
  most 600 characters, its label included, and the whole line at most
  1,200, so a line never hides text a gate reads; a record with a longer
  part is refused rather than cut. The cut question keeps at least 60
  characters. Prose is shown with each run of whitespace made one space,
  but each typed path is shown as Board reads it, so two different paths
  never show as the same text and one path never reads as two refs or as
  another part of the line: a backslash shows doubled, and a hidden
  character, the zero-width joiner and non-joiner, whitespace other than a
  space, and a space beside a space, `,` or `/` or at either end show
  escaped, as `\u{a0}`. A record whose prose holds a character that
  `board_model::is_hidden` names, such as a control character, a
  bidirectional override or a zero-width space, is refused, because the
  owner could read other text than a gate reads. The zero-width joiner and
  non-joiner are admitted, as in Board's paths;
- `bound`: each record of these types that a typed field names, with the
  SHA-256 of its canonical JSON without the fields later work adds. The
  typed fields are the chosen option's `approves`, the conformance record
  of each `clears` entry and its `refs`, in a `plans/question/v2`, and a
  decision's `decides` and `refs`. A `plans/question/v1` option has none
  of them, so an answer to it binds nothing. Each field holds one whole
  logical path, so a path that holds a space is bound like any other, and
  no text is searched for a path:

  | Type | Left out of the digest | Read by |
  | --- | --- | --- |
  | `changes/plan/v1` | `records`, which attaching adds | owner-approval |
  | `changes/understanding/v1` | `rechecks` | data-signed |
  | `changes/flow/v1` | nothing | flow adoption |
  | `evals/eval/v1` | `decision`, which records the adoption | flow adoption |
  | `artifacts/version/v1` | nothing | mockups |
  | `changes/conformance/v1` | nothing, so a difference added later needs a new signature | UX acceptance and clearance |

  For a plan revision the item also binds its text, by the text's path and
  the SHA-256 of its bytes, so an edit of the approved plan's record or its
  `.md` in place stops the item counting; a path to the `.md` binds the
  revision beside it too. Rewriting a bound record after the round, or
  writing one where the round found none, stops the item counting, while
  a recheck or an attached record added later does not. A path an answer's
  typed field or a decision's `decides` names that the board holding the
  record does not hold refuses the item with `changes::round::unbound`, so
  a record a gate reads is never left unbound. A decision's `refs`, which
  may name the change itself or a task, change routinely and stay bound by
  path where the board does not hold a record of a type the table lists.

The round asks Board's existing `decide` for the capability `changes.round`
at `/rounds/<id>` in the personal board, showing `{"round": [items]}`. The
`<id>` is the first 16 hex digits of the SHA-256 of that shown record, so the
same list asks at the same path and gets the same effect id. The effect id
covers the board root, plugin, op, path and the whole shown record, so the
signature covers every item and no other list, even when two lists' 16-digit
prefixes collide. The statement is the `board/approve/v1`
approval that `Effect::approval` builds for every capability, signed in the
same namespace, so a round adds no statement layout and no namespace.

A round's 1,200 characters of lines are about 200 words, which a reader
skims in the signer's 20 seconds; split a longer list into several rounds.

`changes round` refuses before it writes anything:

| Code | When |
| --- | --- |
| `changes::round::empty` | no path is given |
| `changes::round::too_many` | more than 20 different paths are given, because the owner reads the whole list in the signer's 20 seconds |
| `changes::round::unread` | a path reaches no record, or Board cannot read it, or Board cannot read the owner's rounds for `--unsigned` |
| `changes::round::not_owner_record` | a record is not a `plans/answer/v1`, a `plans/answer/v2` or a `plans/decision/v1` |
| `changes::round::repeated_option` | an answer's question gives two options the same id |
| `changes::round::too_long` | a part of a line shown in full passes 600 characters, or the lines of the round together pass 1,200, which the owner cannot read in the signer's 20 seconds |
| `changes::round::hidden_character` | a part of a line holds a control, bidirectional, zero-width or other format character |
| `changes::round::unbound` | an answer's typed field or a decision's `decides` names a path the board holding the record does not hold, or one that is not a logical path |

`changes round --unsigned true` writes nothing. It lists the attached
answers and decisions of this board's open changes that no signature covers,
by board, so an asker can build the next round from the list.

## The questions pane

The plans mod for Claude Code keeps the path of each answer it records.
When the answer it records empties its list, it runs `changes.round` once
with every recorded path, at most 20, and its toast says the round waits
for one Touch ID in the effects band. While recorded answers wait for a
round, the pane shows a "Sign answers" button that asks the same round.
When `changes.round` refuses a round of several answers as `too_long`,
`hidden_character`, `unbound`, `repeated_option`, `unread` or
`not_owner_record`, the pane asks again
with half the answers and keeps the rest for the next round. When it
refuses one answer on its own for one of those codes, which asking again
cannot fix, that answer leaves the queue, the toast names it, and the
answers after it are still asked. When
`changes.round` fails otherwise, the answers stay recorded for the next
round, and the toast gives Board's code and the `board changes round`
command that asks again.

`changes.approve` checks the answer it follows as a round checks a line,
and refuses with `changes::approve::too_long` or
`changes::approve::hidden_character` before it asks. Its Touch ID statement
does not show the line: it shows the change, the plan revision, the
chosen option's text and the paths of the records it binds, but no
`clears` entry and no difference id. So `changes.approve` also refuses with
`changes::approve::unshown` an answer whose option sets `clears`, or whose
`refs` names a record the statement does not list among the records it
binds. A signed approval counts only as the owner's approval of that
revision; data-signed, mockups, waivers and UX acceptance count the answer
only once a round covers it.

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
digest and chosen option text. Only an item of this board's root binds
records for the gates: `Observed::bound` maps each covered path to the
paths its item binds, and `gates::typed::binds` reads it.

For each round with a matching item, observe then checks the round as
`changes round` would have built it:

1. A round with no items or more than 20, one whose lines together pass
   1,200 characters, or one kept at a path its items do not give, counts
   for nothing, since `changes round` never asks one.
2. Observe rebuilds every item from the current records, in the board each
   names, and the round counts only when the rebuilt list equals the signed
   one. A line, type or question path that the records do not give means
   an agent wrote the round itself, so the round counts for nothing. A
   record or question that changed since means the round is stale. A signed
   item with no `question_path`, from a round asked before Board wrote it,
   is compared with the rebuilt item's left out, since the `question`
   digest already binds the answer's `question` field. A Board older than
   that field refuses an item that holds it, so a new round counts for
   nothing there until that machine upgrades.
3. It calls `Host::decided`, which checks the owner's signature against the
   allowed signers file.

The paths those rounds name form `Observed::covered`. The predicate
`gates::owner_gave` is true only for a path in that set. A signed
`changes.approve` adds nothing to it. Its statement binds the answer it
followed as a round binds it (`answer_digest`, `question_digest` and
`bound`), so an edit of any of them voids the approval, which counts only
in the checks `gates::kinds::owners_judged` judges. An approval signed
before rounds binds no digest and also approves its revision.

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
revision lapses that approval by adding a path that is not a test, doc
or CHANGELOG path, as before rounds, or by changing its `gates` answer or
its Gate changes section. A change past plan
with no approving answer or decision attached at all, signed or not, has
no approval to carry, so the carried check is missing and the change waits
on the owner as in plan. While `board github push`, `pr-create` or `merge`
runs and the owner's signed-rounds file lists any board, the carried check
judges only approvals the owner signed, so a change with no signed
approval waits on the owner there. In those calls the gate also holds a
`signed-approval` check, whatever checks the change's flow declares
([signed rounds](../signed-rounds/README.md)).

## Differences the owner accepts

A conformance difference that names a `question` stops blocking only when
an attached answer to it that a round the owner signed names chose the
question's `accept` option, the question `blocks` the change, the
difference has an `id`, and the chosen option's `clears` names the
conformance record and that id, which the round binds. So one acceptance
clears only the differences its line shows. A difference whose `accepted`
names an answer needs the same `clears` entry. A conformance record that
gives two differences the same `id` clears none of them: each stays
blocking with `changes::ux::repeated_difference`, and `plans.ask` refuses a
`clears` entry naming such an id with `plans::ask::repeated_difference`.
The record's schema says each id is unique, but JSON Schema cannot check
that, so these two checks enforce it.

## What an approval approves

An answer approves a plan revision only through its chosen option's
`approves`, which must name `<change>/plans/<id>` exactly, with an id of
letters, digits, `-` and `_`, and only when the round that covers the
answer binds that revision. A decision approves or signs off only the
record its `decides` names: a plan revision (or its `.md` text), an
understanding check, or a mockup version, each bound by its round. An
answer signs off data or agrees a mockup through its option's `refs`,
bound the same way. An answer to a `plans/question/v1`, and a decision
with no `decides`, approve, clear and sign off nothing until they are asked
again as a `plans/question/v2`. The detail names the code that says why a difference still blocks
(`changes::ux::question_*` and `changes::ux::acceptance_*`, listed in
plugins/changes/README.md).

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
- `crates/board-plugin-changes/src/round/tests.rs::an_answer_stops_counting_once_the_plan_revision_it_approves_is_edited_in_place`
- `crates/board-plugin-changes/src/round/tests.rs::a_decision_stops_counting_once_the_plan_revision_it_decides_is_edited_in_place`
- `crates/board-plugin-changes/src/round/tests.rs::an_option_naming_a_record_whose_path_holds_a_space_binds_it_and_its_text_binds_nothing`
- `crates/board-plugin-changes/src/round/tests.rs::an_option_naming_a_record_its_board_does_not_hold_is_unbound_and_its_held_twin_builds`
- `crates/board-plugin-changes/src/round/tests.rs::a_decision_deciding_a_record_its_board_does_not_hold_is_unbound_and_refs_alone_build`
- `crates/board-plugin-changes/src/round/tests.rs::an_acceptance_stops_counting_once_the_conformance_record_it_clears_gains_a_difference`
- `crates/board-plugin-changes/src/gates/tests/typed.rs`
- `crates/board-plugin-changes/src/approve/tests.rs::approve_refuses_an_answer_the_owner_cannot_read_whole_and_follows_its_plain_twin`
- `crates/board-plugin-changes/src/round/tests.rs::a_decision_stops_counting_once_the_eval_or_mockup_version_it_names_is_rewritten`
- `crates/board-plugin-changes/src/round/tests.rs::a_record_whose_shown_text_holds_a_hidden_character_is_refused_and_its_twin_builds`
- `crates/board-plugin-changes/src/gates/tests/revision.rs::a_later_phase_with_no_approving_record_waits_on_the_owner_and_one_with_an_answer_does_not`
- `crates/board-plugin-changes/src/gates/tests/design.rs::an_accept_answer_clears_only_a_difference_its_question_names_for_this_change`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_plan_edited_in_place_after_the_owner_signs_a_round_makes_owner_approval_missing`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_signed_approve_stops_approving_once_the_understanding_check_is_rewritten`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_signed_approve_passes_owner_approval_only_and_data_signed_waits_for_a_round`
- `crates/board-plugin-changes/src/approve/tests.rs::approve_refuses_an_option_whose_typed_fields_its_statement_does_not_show_and_asks_its_twin`
- `crates/board-plugin-changes/src/gates/tests/design.rs::a_conformance_record_that_repeats_a_difference_id_clears_nothing_and_its_twin_with_distinct_ids_does`
- `crates/board-plugin-changes/src/gates/kinds/tests.rs::an_owner_signed_decision_counts_only_for_refs_its_signature_binds`
- `crates/board-cli/src/tests/built_in/changes/authoring.rs::a_signed_decision_in_a_mounted_board_adopts_nothing_and_its_twin_in_the_change_adopts_the_draft`
- `crates/board-plugin-changes/src/round/tests.rs::a_typed_path_with_unusual_spaces_shows_them_escaped_and_its_plain_twin_shows_plainly`
- `crates/board-plugin-changes/src/round/tests.rs::typed_paths_that_differ_never_show_the_same_line_and_a_plain_path_shows_as_it_is`
- `crates/board-plugin-changes/src/gates/tests/revision.rs::a_later_phase_waits_on_the_owner_when_an_added_path_lapses_an_uncovered_approval`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_signed_answer_does_not_approve_another_change_once_its_question_is_rewritten`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_hand_written_round_of_twenty_one_items_with_a_false_line_approves_nothing`
- `crates/board-plugin-changes/src/round/tests.rs::with_no_personal_board_no_round_covers_anything`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_labelled_answer_leaves_owner_approval_missing_until_the_owner_signs_a_round_of_it`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::round_refuses_each_bad_list_and_writes_no_effect_and_a_good_list_asks_once`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::unsigned_lists_an_attached_answer_until_a_round_covers_it`
- `crates/board-plugin-changes/src/round/tests.rs::a_round_whose_question_path_differs_from_the_answers_question_covers_nothing_and_its_twin_covers`
- `crates/board-plugin-changes/src/round/tests.rs::a_round_signed_without_question_path_still_covers_its_answer_and_one_signed_with_it_covers_too`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_round_naming_another_question_path_approves_nothing_and_its_twin_with_the_true_path_passes`
- `crates/board-cli/src/tests/built_in/changes/approve.rs::a_round_signed_without_question_path_still_passes_owner_approval`
- `plugins/plans/claude-code/tests/plans.test.tsx`, "a changes.round that
  fails keeps the answers for the next round"
- `plugins/plans/claude-code/tests/plans.test.tsx`, "an answer too long to
  sign on its own leaves the queue"
- `plugins/plans/claude-code/tests/plans.test.tsx`, "a round of several
  answers refused as ... drops the one answer at fault and asks the rest"

## Invariants

- No gate counts an answer or a decision unless an approved round names
  its path with its current content, and, for an answer, its question's current content, and the
  current content of each record it binds: the plan revision it approves
  and that revision's text, and each understanding check, flow draft, eval,
  mockup version and conformance record it names.
- No gate reads an option's text, a question's text or a decision's text
  for a path, a revision or a difference; only the typed fields `approves`,
  `clears`, `refs` and `decides` say what a record approves, clears or
  signs off. The one exception is a waiver: `gates::kinds::answered_waiver`
  matches `<change>#<check>` in the chosen option's text, which a round
  shows whole.
- An item names its board root, path, type, digest, and for an answer its
  `question` digest and path and `chosen` text, its `line`, and its `bound`
  records;
  a round counts only when every one of these, rebuilt from the current
  records, is what the owner signed.
- What an item does not bind stays bound by path only: the change record
  itself, tasks, and any other record type the table above does not list.
  A typed field that names a record the holding board does not hold
  refuses the item.
- A round names at most 20 items, and its lines hold at most 1,200
  characters, no part shown in full over 600 and no hidden character.
- A pending round that the owner never answers covers nothing, and a later
  round may name the same items.
