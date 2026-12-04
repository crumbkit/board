//! The registry of gates a bypass grant may cover
//! (docs/plugins/built-in/bypass/README.md). A gate refuses an action Board could
//! perform because a policy says no; a refusal because Board cannot act,
//! such as unparseable JSON or a held lock, is no gate and has no bypass.
//!
//! A flow check is a gate under one code, [`FLOW_CHECK`], and its scope
//! names the check: `/changes/<name>#<check id>`. `changes advance` refuses
//! some checks with a code of their own, [`CHECK_CODES`], which is read the
//! same way. The merge gate,
//! [`MERGE_GATE`], refuses for the land checks it reports missing, so its
//! scope names one of them the same way and takes that check's class. Every
//! other gate is its own code. A gate bound to a plan revision, a head or
//! a finding needs that pin after `@` at the end of its scope, such as
//! `/changes/x#owner-approval@<plan revision>` or
//! `/notes/today@<gitleaks fingerprint>`, so a grant covers only what it was
//! shown. A check the registry does not list is pinned too, and its gate
//! prints `@none` when it judged nothing.

/// The code a flow check that is not met refuses with.
pub const FLOW_CHECK: &str = "changes::gate::unmet";

/// The codes `changes advance` refuses a missing flow check with when its
/// kind has a code of its own (crates/board-plugin-changes/src/gates.rs,
/// `code_of`). Each is read as [`FLOW_CHECK`] is: its scope names the check
/// id after `#`, and the grant takes that check's class, since one code can
/// come from checks of different classes, such as the paths check and a
/// board's own check of the paths kind.
pub const CHECK_CODES: [&str; 6] = [
    "changes::ux::not_agreed",
    "changes::ux::no_version",
    "changes::ux::not_conformed",
    "changes::ux::no_neighbours",
    "changes::data::not_signed",
    "changes::paths::outside_plan",
];

/// The code `github merge` refuses with when the change's land checks are
/// not all met.
pub const MERGE_GATE: &str = "github::merge::gate";

/// Who must approve a bypass of a gate. Anyone may bypass a process gate;
/// the owner signs a bypass of any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A process gate, such as a flow check or the WIP limit.
    Process,
    /// A gate that stands for the owner's own choice, such as the
    /// owner's approval of a plan. Only the owner's signature of the grant's
    /// pending effect admits a bypass of it, at any phase; an answer to the
    /// grant's question admits nothing.
    Owner,
    /// A gate on a change to signing. It needs a signature every time.
    Signing,
    /// A gate that keeps a credential or private text from leaving. It
    /// needs a signature every time.
    Leak,
}

impl Class {
    /// The class as a grant records it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Process => "process",
            Self::Owner => "owner",
            Self::Signing => "signing",
            Self::Leak => "leak",
        }
    }

    /// Whether a bypass needs the owner's signature of the grant's pending
    /// effect, which alone admits it; an answer admits nothing.
    pub const fn signed(self) -> bool {
        !matches!(self, Self::Process)
    }
}

/// Whether a gate is a refusal code or a flow check's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Code,
    Check,
}

/// Whether a gate's scope must end with the plan revision, commit, blob,
/// finding or digest it judged, after `@`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// The scope names no pin.
    Unpinned,
    /// The scope ends `@<pin>`: the plan revision, commit, blob, finding or
    /// digest the gate judged.
    Pinned,
}

/// One gate: its code or check id, its class, whether its scope carries a
/// pin, and the file that holds it.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub name: &'static str,
    pub kind: Kind,
    pub class: Class,
    pub pin: Pin,
    pub file: &'static str,
}

/// Declares [`GATES`] from rows of `kind class pin file: names`.
macro_rules! gates {
    ($($kind:ident $class:ident $pin:ident $file:literal: [$($name:literal),+ $(,)?];)+) => {
        /// Every gate, as docs/plugins/built-in/bypass/README.md lists them.
        pub const GATES: [Gate; [$($($name),+),+].len()] = [$($(Gate {
            name: $name,
            kind: Kind::$kind,
            class: Class::$class,
            pin: Pin::$pin,
            file: $file,
        }),+),+];
    };
}

gates! {
    Check Process Unpinned "board-plugin-changes/src/gates.rs, gates/kinds.rs": [
        "plan-sections", "considered", "task", "route", "lifecycle-declared",
        "lifecycle-record",
    ];
    Check Owner Pinned "board-plugin-changes/src/gates/owner.rs, gates/design.rs": [
        "owner-approval", "data-signed",
    ];
    Check Owner Pinned "board-plugin-changes/src/gates/design.rs": ["mockups", "mockup-versions"];
    Check Process Pinned "board-plugin-changes/flows/*.json, gates/kinds.rs": ["head", "suite-run"];
    Check Process Unpinned "board-plugin-changes/flows/*.json, gates/kinds.rs": [
        "tasks", "lifecycle-recorded",
    ];
    // A paths check that catches a false `none` answer, or a small change
    // that is not small, decides whether an owner check applies, so it
    // takes the owner's class: ui-paths and data-paths police ux and data
    // none, which switch owner-approval, mockups and data-signed off;
    // gates-declared and gate-paths police gates none, which switches
    // loosening-decision off; and not-small keeps a UI or data change off
    // the small flow, which has no owner check.
    Check Owner Pinned "board-plugin-changes/flows/*.json, gates/paths.rs": [
        "not-small", "ui-paths", "data-paths", "gates-declared", "gate-paths",
    ];
    Check Process Pinned "board-plugin-changes/src/gates/kinds.rs": ["review"];
    Check Process Unpinned "board-plugin-changes/src/gates/kinds.rs, gates/paths.rs": [
        "paths", "lifecycle-paths", "lifecycle-none-paths", "obligations-settled",
    ];
    Check Owner Pinned "board-plugin-changes/src/gates/design/conformed.rs": ["design-conformance"];
    Check Process Unpinned "board-plugin-changes/src/gates/kinds.rs": [
        "test-sections", "pull-request", "lifecycle-paths-at-land",
        "lifecycle-none-paths-at-land",
    ];
    Check Process Unpinned "board-plugin-changes/src/gates/kinds.rs (planned)": [
        "gate-sections", "review-covered",
    ];
    Check Owner Pinned "board-plugin-changes/src/gates/kinds.rs (planned)": ["loosening-decision"];
    Check Signing Pinned "board-plugin-changes/src/gates/kinds.rs (planned)": [
        "signing-approval", "signing-review",
    ];
    Code Process Unpinned "board-plugin-changes/src/wip.rs, amend.rs, plan.rs, phases.rs": [
        "changes::wip::full", "changes::amend::paths_added", "changes::amend::section_held",
        "changes::plan::too_long", "changes::land::tasks_open",
    ];
    // The merge gate names a land check in its scope and takes its class;
    // this row's class and pin are never read.
    Code Process Unpinned "board-plugin-github/src/merge.rs": ["github::merge::gate"];
    // A merge of a head other than the one the change records, and a tag
    // of a commit that is not on the default branch, which the release
    // workflow ships, each reach code that no land check judged, signing
    // checks included.
    Code Signing Pinned "board-plugin-github/src/merge.rs, tag.rs": [
        "github::merge::head", "github::tag::target_not_merged",
    ];
    Code Process Unpinned "board-plugin-github/src/ci.rs, send.rs": [
        "github::ci::failed", "github::ci::pending", "github::ci::none",
        "github::push::too_large",
    ];
    Code Process Pinned "board-plugin-review/src/covered.rs": ["review::head::uncovered"];
    Code Process Unpinned "board-ops/src/put.rs, put/remove.rs": [
        "board::put::stale", "board::put::head_moved", "board::put::through_mount",
        "board::put::bulk_reason", "board::ref::dangling", "board::ref::wrong_type",
        "board::output::over_budget", "board::config::board_id_changed",
    ];
    // An overwrite of a bypass record and a sync over a local edit can
    // each erase the record of a bypass, so the owner signs their bypass.
    // The overwrite code is pinned to the blob of the record it would
    // replace, and the sync guard to the remote commit it would merge.
    Code Owner Pinned "board-ops/src/put/kept.rs, board-tree/src/write/sync/guard.rs": [
        "board::put::written_once", "board::sync::edited",
    ];
    // A removal of a referenced record and a sync of a rewritten remote
    // each have a named flag that is their bypass: `board rm
    // --leave-dangling` and `board sync --accept-rewrite`, which their
    // refusals print. Neither can make a signed answer appear, and an
    // agent with a shell can already delete a file or reset the store's
    // history, so a signature here would guard nothing a same-user side
    // door does not already pass (decision 20261203T2223Z-b36a). The
    // removal is pinned to the blob of the record it would remove, and
    // the sync to the remote commit it would merge.
    Code Process Pinned "board-ops/src/put/remove.rs, board-tree/src/write/sync/guard.rs": [
        "board::rm::referenced", "board::sync::rewound",
    ];
    Code Process Unpinned "board-validate": [
        "board::record::invalid", "board::record::unknown_type", "board::record::bad_type",
        "board::schema::differs",
    ];
    // Pinned to the digest of the settings the write would sign.
    Code Owner Pinned "board-ops/src/effects, board-plugin-autosync": [
        "board::settings::unsigned", "autosync::board::unsigned",
    ];
    // Each leak gate is pinned to the finding it judged: the gitleaks
    // fingerprint or boundary finding id, or the digest of the content when
    // the gate has no finding. A leak grant's `finding` equals that pin.
    Code Leak Pinned "board-plugin-github/src/crossing.rs, board-plugin-boundary/src/check.rs": [
        "github::boundary::refused", "boundary::check::failed",
    ];
    Code Leak Pinned "board-ops/src/put/credential.rs, board-plugin-autosync": [
        "board::put::credential", "board::put::unscanned", "autosync::scan::found",
        "autosync::scan::scanner_missing", "autosync::origin::not_allowed",
    ];
    // The hook keeps a push, pull request or comment on `board github`,
    // where the boundary check runs, so passing it skips a leak gate.
    Code Leak Pinned "plugins/github Claude Code hook": ["github::send::unrouted"];
    // An edit of a change or mount record, which a board command writes.
    Code Process Unpinned "plugins/changes Claude Code hook": ["changes::guard::board_record"];
    // An edit of the board config, the known-boards file at
    // $XDG_CONFIG_HOME/board/config.json, which names the boards the guard
    // protects and the personal board, and an edit the guard could not
    // check. Neither judged content it could pin, so a signed grant covers
    // its scope for its whole window.
    Code Owner Unpinned "plugins/changes Claude Code hook": [
        "changes::guard::config", "changes::guard::unknown",
    ];
}

/// Why a code and scope name no gate a bypass may cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unbypassable {
    /// Board gives the code when it cannot act, or no gate gives it.
    NotAGate,
    /// The scope of a flow check, a [`CHECK_CODES`] code or the merge gate
    /// names no check id after `#`.
    NoCheck,
    /// The gate judged a plan revision, a commit, a blob, a finding or a
    /// digest, and the scope names none after `@`.
    NoPin,
}

/// The class of the gate that refused with `code` for `scope`, or why that
/// refusal has no bypass. An unmet flow check, a code of
/// [`CHECK_CODES`] or the merge gate is a gate only when `scope` names a check id after `#`, and takes that check's
/// class; a check id the registry does not list, such as one a board's own
/// flow adds, is class owner and pinned, since Board cannot tell who it
/// waits for or what it judged. A gate bound to a plan revision, a head or
/// a finding needs the pin after `@`; [`pin`] says how it is read.
pub fn classify(code: &str, scope: &str) -> Result<Class, Unbypassable> {
    let (class, _) = classified(code, scope)?;
    Ok(class)
}

/// The pin at the end of `scope`, when the gate that refused with `code`
/// is pinned and `scope` names one. A flow check's, a [`CHECK_CODES`]
/// code's or the merge gate's pin is everything after the first `@` that
/// follows the check id, since a change's name and a check id hold no `@`;
/// it may hold `/`, such as a plan revision's path. Any other gate's pin is everything after the last
/// `@`, since its scope's path may hold `@`; a gate whose finding holds
/// `@` pins the finding's digest instead.
pub fn pin<'a>(code: &str, scope: &'a str) -> Option<&'a str> {
    classified(code, scope).ok()?.1
}

/// The class and the pin of the gate that refused with `code` for `scope`.
fn classified<'a>(code: &str, scope: &'a str) -> Result<(Class, Option<&'a str>), Unbypassable> {
    let listed =
        |kind: Kind, name: &str| (GATES.iter()).find(|gate| gate.kind == kind && gate.name == name);
    let (class, needs, pin) =
        if code == FLOW_CHECK || code == MERGE_GATE || CHECK_CODES.contains(&code) {
            let (check, pin) = match scope.split_once('#') {
                Some((_, named)) => match named.split_once('@') {
                    Some((check, pin)) => (check, Some(pin)),
                    None => (named, None),
                },
                None => ("", None),
            };
            if check.is_empty() {
                return Err(Unbypassable::NoCheck);
            }
            let (class, needs) = listed(Kind::Check, check)
                .map_or((Class::Owner, Pin::Pinned), |gate| (gate.class, gate.pin));
            (class, needs, pin)
        } else {
            let gate = listed(Kind::Code, code).ok_or(Unbypassable::NotAGate)?;
            let pin = scope.rsplit_once('@').map(|(_, pin)| pin);
            (gate.class, gate.pin, pin)
        };
    match (needs, pin.filter(|pin| !pin.is_empty())) {
        (Pin::Unpinned, _) => Ok((class, None)),
        (Pin::Pinned, None) => Err(Unbypassable::NoPin),
        (Pin::Pinned, Some(pin)) => Ok((class, Some(pin))),
    }
}

/// The class of the gate that refused with `code` for `scope`, or none
/// when [`classify`] finds that refusal has no bypass.
pub fn class(code: &str, scope: &str) -> Option<Class> {
    classify(code, scope).ok()
}

#[cfg(test)]
mod tests;
