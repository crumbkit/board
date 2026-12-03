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
the check: `/changes/<name>#<check id>`. A check id the registry does not
list, such as one a board's own flow adds, is a process gate.

| Class | Who approves | Gates |
| --- | --- | --- |
| process | nobody; it counts at once | flow checks plan-sections, considered, task, route, lifecycle-declared, lifecycle-record, head, suite-run, tasks, not-small, lifecycle-recorded, review, paths, ui-paths, data-paths, lifecycle-paths, lifecycle-none-paths, obligations-settled, test-sections, pull-request, lifecycle-paths-at-land, lifecycle-none-paths-at-land, gates-declared, gate-sections, gate-paths, review-covered; `changes::wip::full`, `changes::amend::paths_added`, `changes::amend::section_held`, `changes::plan::too_long`, `changes::land::tasks_open`; `github::merge::gate`, `github::merge::head`, `github::ci::failed`, `github::ci::pending`, `github::ci::none`, `github::push::too_large`, `github::tag::target_not_merged`; `review::head::uncovered`; `board::put::stale`, `board::put::head_moved`, `board::put::through_mount`, `board::put::bulk_reason`, `board::ref::dangling`, `board::ref::wrong_type`, `board::rm::referenced`, `board::output::over_budget`, `board::config::board_id_changed`, `board::sync::edited`, `board::sync::rewound`; `board::record::invalid`, `board::record::unknown_type`, `board::record::bad_type`, `board::schema::differs`; `github::send::unrouted`, `changes::guard::board_record`, `changes::guard::unknown` |
| owner | the owner's answer until merge; a signature or break-glass at merge, the settings write and the board signature | flow checks owner-approval, mockups, mockup-versions, data-signed, design-conformance, loosening-decision; `board::settings::unsigned`, `autosync::board::unsigned` |
| signing | a signature or break-glass every time | flow checks signing-approval, signing-review |
| leak | a signature or break-glass every time | `github::boundary::refused`, `boundary::check::failed`, `board::put::credential`, `board::put::unscanned`, `autosync::scan::found`, `autosync::scan::scanner_missing`, `autosync::origin::not_allowed` |

No gate calls `bypass check` yet; the gates read it in later changes.

## Approval

A process grant is active from its write until `until`. An owner, signing
or leak grant first files a `plans/question/v2` with the options `signed`
and `break-glass`, then writes the grant naming it, then asks Board to
decide the capability `bypass.grant` at the grant's path, showing the
grant. Board writes the pending effect in the personal board, and the
owner approves it with `board answer <effect> approve`, which signs with
Touch ID as every approval does (docs/architecture/writes/effects.md). The
effect's id covers the grant's digest, so the signature binds its code,
scope, class, reason and `until`.

A grant's state is derived each time it is read: expired at `until`;
active when signed, when an answer by a person chose `break-glass`, or for
an owner grant whose question was answered `signed` while the gate is not
one `--at_merge` names; refused when the owner refused its effect; and
pending otherwise. Board cannot tell the owner's answer from another
person's, so `check` writes a `bypass/break-glass/v1` before it admits
through one, and the use stays listed until the effect is signed or
refused. Nothing is edited or reverted.
