//! Why a call failed (docs/plugins.md, Calling a capability).

use std::path::PathBuf;

use board_model::{Fields, PluginName, Refusal};
use board_plugin::CallError;

use crate::plugins::SchemaProblem;
use crate::refresh::{Needed, RefreshFailed};

/// A call that failed: the plugin's or Board's refusal.
#[derive(Debug, thiserror::Error)]
pub enum CallFailed {
    #[error(
        "the {plugin} plugin ships {} {}, and the board does not hold the same schema at {}",
        problem.record_type,
        shipped.as_ref().map_or_else(|| "built into Board".to_owned(), |shipped| format!("at {}", shipped.display())),
        problem.path
    )]
    Schema {
        plugin: PluginName,
        shipped: Option<PathBuf>,
        problem: Box<SchemaProblem>,
        /// The hint of a built-in plugin's call made during a check, which
        /// refuses a stale copy where any other call would replace it.
        hint: Option<String>,
    },
    /// A built-in plugin's schemas were not refreshed, because records in
    /// the board's own tree need the board's older copies.
    #[error(
        "the {} plugin ships {} built into Board, and the board's copy at {} was not replaced, because {} record{} in the board need{} it",
        .0.plugin,
        .0.record_type,
        .0.record_type.schema_path(),
        .0.needed,
        if .0.needed == 1 { "" } else { "s" },
        if .0.needed == 1 { "s" } else { "" }
    )]
    Needed(Box<Needed>),
    /// A built-in plugin's schemas could not be refreshed.
    #[error(transparent)]
    Refresh(Box<RefreshFailed>),
    #[error("{}", crate::checkout::Refused::ProcessPlugin(.plugin).refusal().message)]
    AtCheckout { plugin: PluginName },
    #[error(transparent)]
    Call {
        #[from]
        source: CallError,
    },
}

impl CallFailed {
    /// This failure as Board reports it: Board's code or the
    /// plugin's own, with the end of the plugin's stderr when it ran.
    pub fn refusal(&self) -> Refusal {
        match self {
            Self::Schema {
                plugin,
                problem,
                hint,
                ..
            } => {
                let refusal = Refusal::new(
                    problem.code,
                    self,
                    &Fields {
                        plugin: Some(plugin.clone()),
                        record_type: Some(problem.record_type.clone()),
                        schema: Some(problem.path.clone()),
                        ..Fields::default()
                    },
                );
                match hint {
                    Some(hint) => refusal.with_hint(hint.clone()),
                    None => refusal,
                }
            }
            Self::Needed(needed) => needed.refusal(&self.to_string()),
            Self::Refresh(failed) => failed.refusal(),
            Self::AtCheckout { plugin } => {
                *crate::checkout::Refused::ProcessPlugin(plugin).refusal()
            }
            Self::Call { source } => source.refusal(),
        }
    }
}
