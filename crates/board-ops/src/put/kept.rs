//! Why a refusal whose class warns stays a refusal in `Board::warned`,
//! and what a refused `put --as-is` says of that reason.

use super::PutError;
use crate::board::Board;

/// Why a refusal whose class warns stays a refusal, checked in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptRefusal {
    /// The file is under `.board/`, where a schema, a plugin's manifest or
    /// the configuration that does not read would turn off checks or keep
    /// the board shut.
    Own,
    /// The put is strict.
    Strict,
    /// The board's `refuse` list names the refusal's code for the file.
    Listed,
}

impl KeptRefusal {
    /// What a refused `put --as-is` says of this reason.
    pub(super) fn said(self) -> &'static str {
        match self {
            Self::Own => "Board's own folder .board/ takes only checked records",
            Self::Strict => "a strict put stores nothing unchecked",
            Self::Listed => "the board's `refuse` list names board::put::unchecked for this path",
        }
    }
}

impl Board {
    /// Why a refusal with `code` of a write that lands at the physical
    /// `file` stays a refusal, checked in [`KeptRefusal`]'s order; none
    /// when it may warn.
    pub(super) fn kept(&self, code: board_model::Code, file: &str) -> Option<KeptRefusal> {
        if file == ".board" || file.starts_with(".board/") {
            Some(KeptRefusal::Own)
        } else if self.writing.strict {
            Some(KeptRefusal::Strict)
        } else if self.config().refuses(code, file) {
            Some(KeptRefusal::Listed)
        } else {
            None
        }
    }
}

impl PutError {
    /// This refusal, kept for `kept`: a refused `put --as-is` names it.
    pub(super) fn kept_for(self, kept: KeptRefusal) -> Self {
        match self {
            Self::Unchecked { path, json, .. } => Self::Unchecked {
                path,
                json,
                kept: Some(kept),
            },
            error => error,
        }
    }
}
