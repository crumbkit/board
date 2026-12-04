//! What `board plugin list` shows of each plugin's starlark code.

use board_model::Code;

use super::Coded;
use super::load::Origin;
use crate::BuiltIn;
use crate::plugins::{PluginEntry, PluginListReport, PluginState};

/// A plugin's starlark code as `plugin list` shows it.
#[derive(Debug)]
pub struct Starlark {
    /// The blob of its source: the board's copy, else the shipped source.
    pub blob: Option<String>,
    /// Why it cannot be read.
    pub problem: Option<Code>,
}

/// Each shipped plugin's starlark code, as a fresh board lists it.
pub(crate) fn shipped_codes(built_in: BuiltIn) -> Vec<Coded> {
    (built_in.0.iter())
        .filter_map(|plugin| plugin.starlark())
        .map(|shipped| Coded {
            name: shipped.plugin.to_owned(),
            origin: Origin::Shipped,
            blob: Some(board_tree::default_blob_id(shipped.source.as_bytes()).to_string()),
            customises: Some(shipped.plugin.to_owned()),
            problem: None,
        })
        .collect()
}

impl PluginListReport {
    /// Adds what `codes` says of each plugin's starlark code: its blob on
    /// the plugin it belongs to, and an entry for each plugin the
    /// board holds that Board does not ship, in name order.
    pub fn coded(&mut self, codes: Vec<Coded>) {
        for coded in codes {
            let problem = (coded.problem.as_ref()).and_then(|refusal| match refusal.code {
                board_model::RefusalCode::Board(code) => Some(code),
                board_model::RefusalCode::Plugin(_) => None,
            });
            let starlark = Starlark {
                blob: coded.blob,
                problem,
            };
            match self
                .plugins
                .iter_mut()
                .find(|plugin| plugin.name == coded.name)
            {
                Some(plugin) => plugin.starlark = Some(starlark),
                None => self.plugins.push(PluginEntry {
                    name: coded.name,
                    shadows: None,
                    enabled: false,
                    state: PluginState::Starlark,
                    schemas: Vec::new(),
                    starlark: Some(starlark),
                }),
            }
        }
        self.plugins.sort_by(|a, b| a.name.cmp(&b.name));
    }
}
