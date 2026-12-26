//! A plugin shipped as a folder, `plugins/<name>/` (docs/plugins/starlark.md,
//! Shipped folders): its `plugin.json`, the schema of each type it lists,
//! and its `main.star` when it offers capabilities, which board-plugins'
//! build script embeds in the binary.

use board_model::{CapabilityName, RecordType, parse_json};
use board_plugin::Manifest;
use board_validate::Schema;
use serde_json::{Map, Value};

use super::load::Shipped;
use super::run::{Offered, run_shipped};
use crate::{Host, Plugin, PluginError};

/// A shipped folder: its manifest's text, each type it lists with its
/// schema's text, and its starlark code when it offers capabilities.
#[derive(Debug)]
pub struct Folder {
    pub manifest: &'static str,
    pub schemas: &'static [(&'static str, &'static str)],
    pub code: Option<&'static Shipped>,
}

impl Plugin for Folder {
    /// The manifest, which the build script read as strict JSON naming
    /// the folder. A manifest Board then refuses is a broken build, which
    /// every test of the built-in plugins finds.
    fn manifest(&self) -> Manifest {
        let value = parse_json(self.manifest.as_bytes()).expect("the build script read it");
        Manifest::built_in(value, Schema::later).expect("board-plugins' tests read every manifest")
    }

    /// Each schema the build script read as strict JSON.
    fn schemas(&self) -> Vec<(RecordType, Value)> {
        (self.schemas.iter())
            .filter_map(|(record_type, schema)| {
                Some((
                    record_type.parse().ok()?,
                    parse_json(schema.as_bytes()).ok()?,
                ))
            })
            .collect()
    }

    /// Runs the capability's function in `main.star`, with its manifest's
    /// timeout, output schema and programs.
    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        let manifest = self.manifest();
        let Some(code) = self.code else {
            return Err(PluginError {
                code: format!("{}::run::no_code", manifest.name),
                message: format!(
                    "{} ships no main.star, so it runs no capability {capability}",
                    manifest.name
                ),
                fields: Map::new(),
                hint: None,
            });
        };
        let found = (manifest.capabilities.iter()).find(|offered| offered.name == *capability);
        let offered = Offered {
            timeout: found.and_then(|offered| offered.timeout),
            output: found.map(|offered| offered.output.document()),
            programs: Some(&manifest.programs),
        };
        run_shipped(host, code, (capability.as_str(), &input), offered)
    }

    fn starlark(&self) -> Option<&'static Shipped> {
        self.code
    }
}

#[cfg(test)]
mod tests;
