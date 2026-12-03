//! The registry of gates a bypass grant may cover
//! (docs/plugins/built-in/bypass/README.md). A gate refuses an action Board could
//! perform because a policy says no; a refusal because Board cannot act,
//! such as unparseable JSON or a held lock, is no gate and has no bypass.
//!
//! A flow check is a gate under one code, [`FLOW_CHECK`], and its scope
//! names the check: `/changes/<name>#<check id>`. Every other gate is its
//! own code.

/// The code a flow check that is not met refuses with.
pub const FLOW_CHECK: &str = "changes::gate::unmet";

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

/// One gate: its code or check id, its class, and the file that holds it.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub name: &'static str,
    pub kind: Kind,
    pub class: Class,
    pub file: &'static str,
}

/// Declares [`GATES`] from rows of `kind class file: names`.
macro_rules! gates {
    ($($kind:ident $class:ident $file:literal: [$($name:literal),+ $(,)?];)+) => {
        /// Every gate, as docs/plugins/built-in/bypass/README.md lists them.
        pub const GATES: [Gate; [$($($name),+),+].len()] = [$($(Gate {
            name: $name,
            kind: Kind::$kind,
            class: Class::$class,
            file: $file,
        }),+),+];
    };
}

gates! {
    Check Process "board-plugin-changes/src/gates.rs, gates/kinds.rs": [
        "plan-sections", "considered", "task", "route", "lifecycle-declared",
        "lifecycle-record",
    ];
    Check Owner "board-plugin-changes/src/gates/owner.rs, gates/design.rs": [
        "owner-approval", "mockups", "mockup-versions", "data-signed",
    ];
    Check Process "board-plugin-changes/flows/*.json, gates/kinds.rs": [
        "head", "suite-run", "tasks", "not-small", "lifecycle-recorded",
    ];
    Check Process "board-plugin-changes/src/gates/kinds.rs, gates/paths.rs": [
        "review", "paths", "ui-paths", "data-paths", "lifecycle-paths",
        "lifecycle-none-paths", "obligations-settled",
    ];
    Check Owner "board-plugin-changes/src/gates/design/conformed.rs": ["design-conformance"];
    Check Process "board-plugin-changes/src/gates/kinds.rs": [
        "test-sections", "pull-request", "lifecycle-paths-at-land",
        "lifecycle-none-paths-at-land",
    ];
    Check Process "board-plugin-changes/src/gates/kinds.rs (planned)": [
        "gates-declared", "gate-sections", "gate-paths", "review-covered",
    ];
    Check Owner "board-plugin-changes/src/gates/kinds.rs (planned)": ["loosening-decision"];
    Check Signing "board-plugin-changes/src/gates/kinds.rs (planned)": [
        "signing-approval", "signing-review",
    ];
    Code Process "board-plugin-changes/src/wip.rs, amend.rs, plan.rs, phases.rs": [
        "changes::wip::full", "changes::amend::paths_added", "changes::amend::section_held",
        "changes::plan::too_long", "changes::land::tasks_open",
    ];
    Code Process "board-plugin-github/src/merge.rs, ci.rs, send.rs": [
        "github::merge::gate", "github::merge::head", "github::ci::failed",
        "github::ci::pending", "github::ci::none", "github::push::too_large",
        "github::tag::target_not_merged",
    ];
    Code Leak "board-plugin-github/src/crossing.rs, board-plugin-boundary/src/check.rs": [
        "github::boundary::refused", "boundary::check::failed",
    ];
    Code Process "board-plugin-review/src/covered.rs": ["review::head::uncovered"];
    Code Process "board-ops/src/put.rs, put/remove.rs, board-tree/src/write/sync/guard.rs": [
        "board::put::stale", "board::put::head_moved", "board::put::through_mount",
        "board::put::bulk_reason", "board::ref::dangling", "board::ref::wrong_type",
        "board::rm::referenced", "board::output::over_budget",
        "board::config::board_id_changed", "board::sync::edited", "board::sync::rewound",
    ];
    Code Process "board-validate": [
        "board::record::invalid", "board::record::unknown_type", "board::record::bad_type",
        "board::schema::differs",
    ];
    Code Owner "board-ops/src/effects, board-plugin-autosync": [
        "board::settings::unsigned", "autosync::board::unsigned",
    ];
    Code Leak "board-ops/src/put/credential.rs, board-plugin-autosync": [
        "board::put::credential", "board::put::unscanned", "autosync::scan::found",
        "autosync::scan::scanner_missing", "autosync::origin::not_allowed",
    ];
    Code Process "plugins/github and plugins/changes Claude Code hooks": [
        "github::send::unrouted", "changes::guard::board_record", "changes::guard::unknown",
    ];
}

/// The class of the gate that refused with `code`, for a bypass of
/// `scope`, or none when that refusal is no gate. An unmet flow check is a
/// gate only when `scope` names its check id after `#`; a check id the
/// registry does not list, such as one a board's own flow adds, is a
/// process gate.
pub fn class(code: &str, scope: &str) -> Option<Class> {
    let listed = |kind: Kind, name: &str| {
        (GATES.iter())
            .find(|gate| gate.kind == kind && gate.name == name)
            .map(|gate| gate.class)
    };
    if code != FLOW_CHECK {
        return listed(Kind::Code, code);
    }
    let check = scope.split_once('#').map(|(_, check)| check)?;
    (!check.is_empty()).then(|| listed(Kind::Check, check).unwrap_or(Class::Process))
}

#[cfg(test)]
mod tests;
