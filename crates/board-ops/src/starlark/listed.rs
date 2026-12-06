//! What `board plugin list` shows of each plugin's starlark code.

use board_model::Code;

use super::StarlarkPlugin;
use super::load::Origin;
use crate::BuiltIn;
use crate::plugins::{PluginEntry, PluginListReport, PluginState};

/// A plugin's starlark code as `plugin list` shows it.
#[derive(Debug)]
pub struct Starlark {
    /// The blob of its code manifest: the board's copy's, else the shipped
    /// code's (docs/plugins/starlark.md, Writes).
    pub blob: Option<String>,
    /// Why it cannot be read.
    pub problem: Option<Code>,
}

/// Each shipped plugin's starlark code, as a fresh board lists it.
pub(crate) fn shipped_codes(built_in: BuiltIn) -> Vec<StarlarkPlugin> {
    (built_in.0.iter())
        .filter_map(|plugin| plugin.starlark())
        .map(|shipped| StarlarkPlugin {
            name: shipped.plugin.to_owned(),
            origin: Origin::Shipped,
            blob: super::load::shipped_blob(shipped, &board_tree::default_blob_id)
                .map(|blob| blob.to_string()),
            customises: Some(shipped.plugin.to_owned()),
            problem: None,
        })
        .collect()
}

impl PluginListReport {
    /// Adds what `starlark_plugins` says of each plugin's starlark code:
    /// the blob of its code manifest on the plugin it belongs to, and an
    /// entry for each plugin the board holds that Board does not ship, in
    /// name order.
    pub fn coded(&mut self, starlark_plugins: Vec<StarlarkPlugin>) {
        for coded in starlark_plugins {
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
