//! What `board plugin list` shows of each plugin's starlark code.

use board_model::{Code, ObjectId};
use serde_json::json;

use super::StarlarkPlugin;
use super::load::{Origin, refused};
use crate::plugins::{PluginEntry, PluginListReport, PluginState, ResolvedPlugin};

/// A plugin's starlark code as `plugin list` shows it.
#[derive(Debug)]
pub struct Starlark {
    /// The blob of its code manifest: the board's copy's, else the shipped
    /// code's (docs/plugins/starlark.md, Writes).
    pub blob: Option<String>,
    /// Why it cannot be read.
    pub problem: Option<Code>,
}

/// Each resolved plugin's starlark code (built-in, user-global, board-local,
/// or refused folder), with blobs hashed by `blob_id`.
pub(crate) fn resolved_codes(
    resolved: &[ResolvedPlugin],
    blob_id: &dyn Fn(&[u8]) -> ObjectId,
) -> Vec<StarlarkPlugin> {
    let mut out = Vec::new();
    for plugin in resolved {
        let manifest = plugin.manifest();
        let name = manifest.name.to_string();
        if let Some(error) = plugin.refused_error() {
            out.push(StarlarkPlugin {
                name: name.clone(),
                origin: if plugin.is_board_local() {
                    Origin::Board
                } else {
                    Origin::Shipped
                },
                blob: None,
                customises: None,
                problem: Some(Box::new(refused(
                    Code::PluginBadManifest,
                    error,
                    &[("name", json!(name))],
                    None,
                ))),
            });
            continue;
        }
        let Some(blob) = plugin.starlark_blob(blob_id) else {
            continue;
        };
        let origin = if plugin.is_board_local() {
            Origin::Board
        } else {
            Origin::Shipped
        };
        out.push(StarlarkPlugin {
            name: name.clone(),
            origin,
            blob: Some(blob.to_string()),
            customises: (!plugin.is_board_local()).then_some(name),
            problem: None,
        });
    }
    out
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
