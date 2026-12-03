//! What a capability does to what is there, which its MCP annotations say.

use serde_json::{Value, json};

/// What a capability does to what is there, as MCP's read-only,
/// destructive and idempotent hints say it.
#[derive(Clone, Copy)]
pub(crate) enum Effect {
    /// It writes nothing.
    Reads,
    /// It only adds, and a repeat adds nothing more.
    AddsOnce,
    /// It may overwrite what is there, and a repeat may change it again.
    /// Each sending action and the pre-push hook run the boundary check,
    /// which rewrites the content's crossing and clears its result when the
    /// check fails.
    OverwritesEachTime,
}

impl Effect {
    /// The MCP annotations it stands for, with `openWorldHint`.
    pub(crate) fn annotations(self, open_world: bool) -> Value {
        let [read_only, destructive, idempotent] = match self {
            Self::Reads => [true, false, true],
            Self::AddsOnce => [false, false, true],
            Self::OverwritesEachTime => [false, true, false],
        };
        json!({
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": idempotent,
            "openWorldHint": open_world,
        })
    }
}
