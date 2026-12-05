# Owner checks

Owner checks (`owner-approval`, `data-signed`, `mockups` and waivers) count
an attached answer whose `written_by` or `by.person` is set, and an
attached decision whose `by.person` is set and that no hook wrote.

## Asking for approval

A plan that answers `ux` none and `data` none needs no approval. Otherwise
file the approval question with `board -C <board> changes ask`, whose
approving option passes `owner-approval`, `data-signed` and `mockups`
together, and attach the question and the answer. Record the owner's reply
with `plans answer`, never as a decision. Record an approval he gave in chat
as the plans skill says.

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

Agents record `rechecks`. After a change lands,
`changes owed` lists the rechecks it still owes, and `changes ready` lists
the changes that wait only on the owner.

## Design conformance

When `changes::ux::not_conformed` lists an element that cannot be built,
file a question that blocks the change, never a substitute element, and
have a clean-context critic write a new `changes/conformance/v1` for the
new head once it is answered. A difference the owner already accepted names
that answer in `accepted`.
