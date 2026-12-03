# Bypass

This file holds detail for docs/plugins/built-in.md. The `bypass` plugin
gives every gate one way past it. plugins/bypass/README.md lists its
records, capabilities and codes.

## Gates

A gate is a refusal of an action Board could perform, made because a
policy says no. A refusal because Board cannot act, such as unparseable
JSON, a missing path or a held lock, is no gate and has no bypass.
`board_model::BYPASS_GATES`, in crates/board-model/src/bypass.rs, lists
every gate with its class and the file that holds it, and `bypass grant`
refuses any other code as `bypass::grant::not_a_gate`.

An unmet flow check refuses as `changes::gate::unmet`, so its scope names
the check: `/changes/<name>#<check id>`. `github::merge::gate` refuses for
the land checks it finds missing, so its scope names one of them the same
way and the grant takes that check's class. A check id the registry does
not list, such as one a board's own flow adds, is class owner, since Board
cannot tell whom it waits for. A gate that judged a plan revision or a head
(owner-approval, data-signed, head, suite-run, review, signing-approval,
signing-review, `github::merge::head` and `review::head::uncovered`) needs
that pin at the end of its scope, as `/changes/x#owner-approval@<plan
revision>`, so a grant covers only what it was shown.

| Class | Who approves | Gates |
| --- | --- | --- |
| process | nobody; it counts at once | flow checks plan-sections, considered, task, route, lifecycle-declared, lifecycle-record, head, suite-run, tasks, not-small, lifecycle-recorded, review, paths, ui-paths, data-paths, lifecycle-paths, lifecycle-none-paths, obligations-settled, test-sections, pull-request, lifecycle-paths-at-land, lifecycle-none-paths-at-land, gates-declared, gate-sections, gate-paths, review-covered; `changes::wip::full`, `changes::amend::paths_added`, `changes::amend::section_held`, `changes::plan::too_long`, `changes::land::tasks_open`; `github::merge::head`, `github::ci::failed`, `github::ci::pending`, `github::ci::none`, `github::push::too_large`, `github::tag::target_not_merged`; `review::head::uncovered`; `board::put::stale`, `board::put::head_moved`, `board::put::through_mount`, `board::put::bulk_reason`, `board::ref::dangling`, `board::ref::wrong_type`, `board::output::over_budget`, `board::config::board_id_changed`; `board::record::invalid`, `board::record::unknown_type`, `board::record::bad_type`, `board::schema::differs`; `github::send::unrouted`, `changes::guard::board_record`, `changes::guard::unknown` |
| owner | the owner's signature | flow checks owner-approval, mockups, mockup-versions, data-signed, design-conformance, loosening-decision; `board::settings::unsigned`, `autosync::board::unsigned`; `board::rm::referenced`, `board::put::written_once`, `board::sync::edited`, `board::sync::rewound`, which can erase the record of a bypass |
| signing | the owner's signature | flow checks signing-approval, signing-review |
| leak | the owner's signature | `github::boundary::refused`, `boundary::check::failed`, `board::put::credential`, `board::put::unscanned`, `autosync::scan::found`, `autosync::scan::scanner_missing`, `autosync::origin::not_allowed` |

`github::merge::gate` takes the class of the check its scope names. No gate
calls `bypass check` yet; the gates read it in later changes.

## Approval

A process grant is active from its write until `until`. An owner, signing
or leak grant first files a `plans/question/v2` that names its gate, scope
and `until`, then writes the grant naming it, then asks Board to decide the
capability `bypass.grant` at the grant's path, showing the grant. Board
writes the pending effect in the personal board, and the owner approves it
with `board answer <effect> approve`, which signs with Touch ID as every
approval does (docs/architecture/writes/effects.md). The effect's id covers
the grant's path and digest, so the signature binds its code, scope, class,
reason and `until`, and an edited or copied grant is unsigned.

Only that signature admits a signed class. An answer to the question admits
nothing, because any writer of the board can write one under any person's
name.

A grant's state is derived each time it is read: invalid when its class
differs from the registry's, its `at` is after now, its window is over 24
hours or its reason is short; expired at `until`; active when process or
signed; refused when the owner refused its effect; pending otherwise.
`check` and `list` read only `/bypasses/<id>` in the gate's own board,
never a mounted repository. Board refuses a put that overwrites or removes
a file under `/bypasses/` as `board::put::written_once`; git history keeps
every record.
