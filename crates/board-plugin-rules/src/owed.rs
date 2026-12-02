//! `owed`: each obligation that reaches a file of a mounted repository
//! under a path, with the file, line and next step of each owed marker
//! that names it, each file it lists that holds no marker, and each marker
//! that names no obligation listing its file. It exits 0 whatever it
//! finds; `check` is the capability that fails on a finding.

use board_ops::{Host, PluginError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::check::{self, owed};
use crate::index;

/// List the obligations owed under `path`, `/` when left out.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    /// The directory or file whose owed work to list, by its logical path, such as /repos/app; / when left out.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    path: Option<String>,
}

pub(crate) use owed::Owed as Output;

/// The obligations under the path asked, as `check`'s `owed` section gives
/// them, and an empty list of each when the path holds none. It reads the
/// rules of the mounts holding the path as `check` does.
pub(crate) fn owed(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { path } = PluginError::read_input("rules", "owed", input)?;
    let scope = check::scope(host, path.as_deref().unwrap_or("/"))?;
    let mut controls = index::controls(host)?;
    let mut mounted = index::own_at(host, &scope, &controls)?;
    mounted.merge_into(&mut controls);
    let scan = owed::scan(host, &scope, &controls)?;
    let output = scan.owed.unwrap_or_default();
    Ok(serde_json::to_value(output).expect("the owed list holds only strings and numbers"))
}

#[cfg(test)]
mod tests;
