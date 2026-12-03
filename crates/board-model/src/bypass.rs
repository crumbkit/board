//! The registry of gates a bypass grant may cover
//! (docs/plugins/built-in/bypass/README.md). A gate refuses an action Board could
//! perform because a policy says no; a refusal because Board cannot act,
//! such as unparseable JSON or a held lock, is no gate and has no bypass.
//!
//! A flow check is a gate under one code, [`FLOW_CHECK`], and its scope
//! names the check: `/changes/<name>#<check id>`. The merge gate,
//! [`MERGE_GATE`], refuses for the land checks it reports missing, so its
//! scope names one of them the same way and takes that check's class. Every
//! other gate is its own code. A gate bound to a plan revision or a head
//! needs that pin after `@` at the end of its scope, such as
//! `/changes/x#owner-approval@<plan revision>`, so a grant covers only what
//! it was shown.

/// The code a flow check that is not met refuses with.
pub const FLOW_CHECK: &str = "changes::gate::unmet";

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
    /// owner's approval of a plan. An answer lets the change go on until merge.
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

    /// Whether a bypass needs the owner's signature, or the owner's
    /// break-glass answer.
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

/// Whether a gate's scope must end with the plan revision or the head it
/// judged, after `@`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// The scope names no pin.
    Unpinned,
    /// The scope ends `@<pin>`: the plan revision or the commit the gate
    /// judged.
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
    Check Owner Unpinned "board-plugin-changes/src/gates/design.rs": ["mockups", "mockup-versions"];
    Check Process Pinned "board-plugin-changes/flows/*.json, gates/kinds.rs": ["head", "suite-run"];
    Check Process Unpinned "board-plugin-changes/flows/*.json, gates/kinds.rs": [
        "tasks", "not-small", "lifecycle-recorded",
    ];
    Check Process Pinned "board-plugin-changes/src/gates/kinds.rs": ["review"];
    Check Process Unpinned "board-plugin-changes/src/gates/kinds.rs, gates/paths.rs": [
        "paths", "ui-paths", "data-paths", "lifecycle-paths", "lifecycle-none-paths",
        "obligations-settled",
    ];
    Check Owner Unpinned "board-plugin-changes/src/gates/design/conformed.rs": ["design-conformance"];
    Check Process Unpinned "board-plugin-changes/src/gates/kinds.rs": [
        "test-sections", "pull-request", "lifecycle-paths-at-land",
        "lifecycle-none-paths-at-land",
    ];
    Check Process Unpinned "board-plugin-changes/src/gates/kinds.rs (planned)": [
        "gates-declared", "gate-sections", "gate-paths", "review-covered",
    ];
    Check Owner Unpinned "board-plugin-changes/src/gates/kinds.rs (planned)": ["loosening-decision"];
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
    Code Process Pinned "board-plugin-github/src/merge.rs": ["github::merge::head"];
    Code Process Unpinned "board-plugin-github/src/ci.rs, send.rs": [
        "github::ci::failed", "github::ci::pending", "github::ci::none",
        "github::push::too_large", "github::tag::target_not_merged",
    ];
    Code Leak Unpinned "board-plugin-github/src/crossing.rs, board-plugin-boundary/src/check.rs": [
        "github::boundary::refused", "boundary::check::failed",
    ];
    Code Process Pinned "board-plugin-review/src/covered.rs": ["review::head::uncovered"];
    Code Process Unpinned "board-ops/src/put.rs, put/remove.rs": [
        "board::put::stale", "board::put::head_moved", "board::put::through_mount",
        "board::put::bulk_reason", "board::ref::dangling", "board::ref::wrong_type",
        "board::output::over_budget", "board::config::board_id_changed",
    ];
    // A removal, an edit of a bypass record and a sync that rewrites
    // history can each erase the record of a bypass, so the owner signs
    // their bypass.
    Code Owner Unpinned "board-ops/src/put/remove.rs, put/kept.rs, board-tree/src/write/sync/guard.rs": [
        "board::rm::referenced", "board::put::written_once", "board::sync::edited",
        "board::sync::rewound",
    ];
    Code Process Unpinned "board-validate": [
        "board::record::invalid", "board::record::unknown_type", "board::record::bad_type",
        "board::schema::differs",
    ];
    Code Owner Unpinned "board-ops/src/effects, board-plugin-autosync": [
        "board::settings::unsigned", "autosync::board::unsigned",
    ];
    Code Leak Unpinned "board-ops/src/put/credential.rs, board-plugin-autosync": [
        "board::put::credential", "board::put::unscanned", "autosync::scan::found",
        "autosync::scan::scanner_missing", "autosync::origin::not_allowed",
    ];
    Code Process Unpinned "plugins/github and plugins/changes Claude Code hooks": [
        "github::send::unrouted", "changes::guard::board_record", "changes::guard::unknown",
    ];
}

/// Why a code and scope name no gate a bypass may cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unbypassable {
    /// Board gives the code when it cannot act, or no gate gives it.
    NotAGate,
    /// The flow check or merge gate's scope names no check id after `#`.
    NoCheck,
    /// The gate judged a plan revision or a head, and the scope names none
    /// after `@`.
    NoPin,
}

/// The class of the gate that refused with `code` for `scope`, or why that
/// refusal has no bypass. An unmet flow check or the merge gate is a gate
/// only when `scope` names a check id after `#`, and takes that check's
/// class; a check id the registry does not list, such as one a board's own
/// flow adds, is class owner, since Board cannot tell who it waits for. A
/// gate bound to a plan revision or a head needs the pin after `@`.
pub fn classify(code: &str, scope: &str) -> Result<Class, Unbypassable> {
    let listed =
        |kind: Kind, name: &str| (GATES.iter()).find(|gate| gate.kind == kind && gate.name == name);
    let (named, pin) = match scope.rsplit_once('@') {
        Some((named, pin)) if !pin.contains(['/', '#']) => (named, !pin.is_empty()),
        _ => (scope, false),
    };
    let (class, needs) = if code == FLOW_CHECK || code == MERGE_GATE {
        let check = (named.split_once('#').map(|(_, check)| check))
            .filter(|check| !check.is_empty())
            .ok_or(Unbypassable::NoCheck)?;
        listed(Kind::Check, check)
            .map_or((Class::Owner, Pin::Unpinned), |gate| (gate.class, gate.pin))
    } else {
        let gate = listed(Kind::Code, code).ok_or(Unbypassable::NotAGate)?;
        (gate.class, gate.pin)
    };
    if needs == Pin::Pinned && !pin {
        return Err(Unbypassable::NoPin);
    }
    Ok(class)
}

/// The class of the gate that refused with `code` for `scope`, or none
/// when [`classify`] finds that refusal has no bypass.
pub fn class(code: &str, scope: &str) -> Option<Class> {
    classify(code, scope).ok()
}

#[cfg(test)]
mod tests;
