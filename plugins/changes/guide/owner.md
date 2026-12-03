# Owner checks

Owner checks (`owner-approval`, `data-signed`, `mockups` and waivers) count
only attached answers and decisions the owner signed. `by` and `written_by`
are claims any writer can make, so no gate reads them.

## Asking for approval

A plan that answers `ux` none and `data` none needs no approval. Otherwise
file the approval question with `board -C <board> changes ask`, whose
approving option passes `owner-approval`, `data-signed` and `mockups`
together, and attach the question and the answer. Record the owner's reply
with `plans answer`, never as a decision. Record an approval he gave in chat
as the plans skill says, then put the decision in a round.

## Signing

`board --personal changes round --records <answer>...` asks him to sign up
to 20 answers and decisions with one Touch ID, and `changes round
--unsigned true` lists those no signature covers yet. A record edited after
its round stops counting, and so does one whose plan revision or other
bound record is edited. Rounds are needed only on a board whose signed
rounds are on, one the owner lists in the signed-rounds file beside the
allowed signers file; `board changes signed-rounds` says which, and prints
the line to add. After adding it, the owner runs `board -C <the board's
canonical root> changes signed-rounds` and checks that `state` is on and
that `why` says the file lists the board by its device and inode. On a
board that is off, a labelled answer or decision counts and the round asks
nothing.

## When an approval lapses

An approval lapses when a later revision changes the plan's `answers` or
its Outcome, Out of scope, UX, Data or Gate changes section; ask again
with `changes ask`. As a reviewer, flag a routine rewrite that alters what the owner
approved.

Owner checks read an option's typed fields, never its words: `approves`
names a plan revision, `clears` a UX difference by conformance record and
`id`, and `refs` an understanding check, flow, eval or mockup version. Only
a waiver still names `/changes/<name>#<check id>` in its option text. The
README's approval and waiver paragraphs under "Flows" give the exact rules.

## Rechecks

Agents record `rechecks`; no signature covers them. After a change lands,
`changes owed` lists the rechecks it still owes, and `changes ready` lists
the changes that wait only on the owner.

## Design conformance

When `changes::ux::not_conformed` lists an element that cannot be built,
file a question that blocks the change, never a substitute element, and
have a clean-context critic write a new `changes/conformance/v1` for the
new head once it is answered. A difference the owner already accepted names
that answer in `accepted`.
