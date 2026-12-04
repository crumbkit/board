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
the check: `/changes/<name>#<check id>`. `changes advance` refuses some
checks with a code of their own: `changes::ux::not_agreed`,
`changes::ux::no_version`, `changes::ux::not_conformed` and
`changes::ux::no_neighbours` for the design checks,
`changes::data::not_signed` for data-signed, and
`changes::paths::outside_plan` for a check of the paths kind.
`board_model::BYPASS_CHECK_CODES` lists them, and each is read as
`changes::gate::unmet` is: its scope names the check, and the grant takes
that check's class. `github::merge::gate` refuses for
the land checks it finds missing, so its scope names one of them the same
way and the grant takes that check's class. A check id the registry does
not list, such as one a board's own flow adds, is class owner, since Board
cannot tell whom it waits for. A board's own flow may reuse the id of a
shipped check that is class process only with that check's kind and actor,
and may count records the owner signed only when the shipped check does;
flow validation refuses any other reuse as `changes::flow::reused_check`,
so a check that waits on the owner never takes a process class from its
id.

A check that decides whether an owner check applies takes the owner's
class. ui-paths and data-paths catch a plan that answers ux or data none
falsely, which would switch owner-approval, mockups and data-signed off;
gates-declared and gate-paths do the same for gates none and
loosening-decision; and not-small keeps a UI or data change off the small
flow, which has no owner check. A merge of a head other than the one the
change records (`github::merge::head`) and a tag of a commit not on the
default branch, which the release workflow ships
(`github::tag::target_not_merged`), are class signing, because each
reaches code no land check judged. `github::send::unrouted` is class leak,
because the hook it names keeps a send on `board github`, where the
boundary check runs. The changes hook refuses an edit of the board config,
the known-boards file at `$XDG_CONFIG_HOME/board/config.json` or
`~/.config/board/config.json`, as `changes::guard::config`, which is class
owner because that file names the boards the guard protects and the
personal board. It refuses an edit of a change or mount record as
`changes::guard::board_record`, which is class process.

## Pins

A gate that judged a plan revision, a head, a blob or a finding needs that pin at
the end of its scope, after `@`, so a grant covers only what it was shown:

- owner-approval, data-signed, mockups, mockup-versions, design-conformance,
  loosening-decision, the paths checks above, head, suite-run, review,
  signing-approval, signing-review, and any check the registry does not
  list, which the gate prints as `@none` when it judged nothing: the plan
  revision or head it judged, such as `/changes/x#owner-approval@<plan
  revision>`;
- `github::merge::head`, `github::tag::target_not_merged` and
  `review::head::uncovered`: the commit;
- every leak gate: the gitleaks fingerprint or boundary finding id, or the
  digest of the content when the gate has no finding, and a leak grant's
  `finding` equals that pin;
- `board::settings::unsigned` and `autosync::board::unsigned`: the digest
  of the settings written;
- `board::rm::referenced` and `board::put::written_once`: the blob of the
  record the write would remove or replace, the blob the store holds before
  the write and never the new content; an `rm -r` or a batch put pins each
  record's blob, so it needs one grant for each record it refuses;
- `board::sync::edited` and `board::sync::rewound`: the remote commit the
  sync would merge.

`changes::guard::config` and `changes::guard::unknown` judge no content
they could pin: the guard decides from the path of an edit alone, though a
Write call carries the whole new content. Their scope is the file's path
alone, so a signed grant for either covers every edit of that path until
its `until`. The changes hook's `changes::guard::config` and
`changes::guard::board_record` refusals print the absolute real path the
hook judged, which `bypass grant` takes as a scope. A path that holds a
space has no grant, since a scope holds no whitespace, and such an edit
stays refused. A `changes::guard::unknown` refusal prints the file as the
tool call gave it, since the hook may have failed to resolve it, so a
relative or `~` path there has no grant either.

A flow check's or the merge gate's pin is everything after the first `@`
that follows the check id, so it may hold `/`, as a plan revision's path
does. Any other gate's pin is everything after the last `@`, since its
path may hold `@`; a gate whose finding holds `@` pins the finding's
digest.

| Class | Who approves | Gates |
| --- | --- | --- |
| process | nobody; it counts at once | flow checks plan-sections, considered, task, route, lifecycle-declared, lifecycle-record, head, suite-run, tasks, lifecycle-recorded, review, paths, lifecycle-paths, lifecycle-none-paths, obligations-settled, test-sections, pull-request, lifecycle-paths-at-land, lifecycle-none-paths-at-land, gate-sections, review-covered; `changes::wip::full`, `changes::amend::paths_added`, `changes::amend::section_held`, `changes::plan::too_long`, `changes::land::tasks_open`; `github::ci::failed`, `github::ci::pending`, `github::ci::none`, `github::push::too_large`; `review::head::uncovered`; `board::put::stale`, `board::put::head_moved`, `board::put::through_mount`, `board::put::bulk_reason`, `board::ref::dangling`, `board::ref::wrong_type`, `board::output::over_budget`, `board::config::board_id_changed`; `board::record::invalid`, `board::record::unknown_type`, `board::record::bad_type`, `board::schema::differs`; `board::rm::referenced` and `board::sync::rewound`, whose bypass is a named flag; `changes::guard::board_record` |
| owner | the owner's signature | flow checks owner-approval, mockups, mockup-versions, data-signed, design-conformance, loosening-decision, not-small, ui-paths, data-paths, gates-declared, gate-paths, and any check the registry does not list; `board::settings::unsigned`, `autosync::board::unsigned`; `board::put::written_once` and `board::sync::edited`, which can erase the record of a bypass; `changes::guard::config`; `changes::guard::unknown` |
| signing | the owner's signature | flow checks signing-approval, signing-review; `github::merge::head`, `github::tag::target_not_merged` |
| leak | the owner's signature | `github::boundary::refused`, `boundary::check::failed`, `board::put::credential`, `board::put::unscanned`, `autosync::scan::found`, `autosync::scan::scanner_missing`, `autosync::origin::not_allowed`, `github::send::unrouted` |

`board::rm::referenced` and `board::sync::rewound` each have a named flag
that is their bypass, and their refusals print it: `board rm
--leave-dangling` removes a record that others name, and `board sync
--accept-rewrite` merges a remote branch that was rewritten. Both are
class process, and neither asks for a signature. A rewrite or a removal
can lose records, but it cannot make a signed answer appear, so the
guarantee that Touch ID acts are the owner's holds. An agent with a shell
can already delete a file or reset the store's git history, so a
signature on these two would guard nothing that a same-user workaround
does not already pass (decision
/projects/board/decisions/20261203T2223Z-b36a). A grant for either still
classes process, and its pin is the blob or the remote commit above.

`github::merge::gate` takes the class of the check its scope names. No gate
calls `bypass check` yet; the gates read it in later changes.

## Wiring a gate

A gate calls `bypass check` with the code and the exact scope it prints,
pin included. A gate that refuses for several reasons at once calls
`check` once for each reason's scope and admits only when every call
admits. Today `changes advance` refuses with the code of its first missing
check only; the PR that wires it prints each missing check's own code and
scope. `changes::plan::no_answers` is not in the registry yet, so it has no
bypass and stays refused; the PR that wires the plan gates adds it. The merge gate calls it once for each land check it reports
missing, so a process grant for `#pull-request` never admits a merge that
also misses owner-approval. The github change that wires the merge gate
tests a merge with two missing checks and a grant for only one of them.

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

A grant's state is derived each time it is read: invalid when the board's
git history does not hold it as the working tree does, its class differs
from the registry's, its `by` names anything but a session, a signed class
names no session or question or a process class names one, its change is
not the one its scope names, a leak grant's finding is not its pin, its
`at` is after now, its window is over 24 hours or its reason is short;
expired at `until`; active when process or signed; refused when the owner
refused its effect; pending otherwise, and pending with why when Board
cannot verify the owner's approval. `check` and `list` read only
`/bypasses/<id>` in the gate's own board, never a mounted repository, and
`check` writes a pending effect only for a valid grant. Board refuses a
put that overwrites or removes a file under `/bypasses/` as
`board::put::written_once`; git history keeps every record.

A grant's `by` is the session the host's `CLAUDE_CODE_HOST_SESSION_ID`
names, which `BOARD_SESSION` must equal when both are set. When only
`BOARD_SESSION` names it, the grant records `claimed: true`, since nothing
checked it.
