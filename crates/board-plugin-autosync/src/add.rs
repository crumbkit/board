//! `add`: builds a board's record and writes it.

use board_ops::{Host, PluginError};
use board_plugin::shape::{Record, Slug};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::PLUGIN;
use crate::records::{BOARDS, BoardRecord};

/// The board to add.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AddInput")]
pub(crate) struct Input {
    /// The board's name, the last segment of its record's path.
    #[schemars(with = "Slug")]
    pub(crate) name: String,
    /// The board's directory: absolute, or under the home as `~/...`.
    #[schemars(regex(pattern = r"^(/|~/).+"))]
    pub(crate) path: String,
    /// Each URL the board may push to, separated by spaces.
    #[schemars(regex(pattern = r"\S"))]
    pub(crate) origin: String,
    /// The branch to keep in step, `main` when left out.
    #[schemars(regex(pattern = r"^[A-Za-z0-9._/-]+$"))]
    pub(crate) branch: Option<String>,
}

/// The record written.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "AddOutput", deny_unknown_fields)]
pub(crate) struct Output {
    pub(crate) path: String,
}

pub(crate) fn add(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input(PLUGIN, "add", input)?;
    let path = format!("{BOARDS}{}", given.name);
    let origins: Vec<&str> = given.origin.split_whitespace().collect();
    let mut record = json!({"$type": BoardRecord::TYPE, "path": given.path, "origins": origins});
    if let Some(branch) = given.branch {
        record["branch"] = json!(branch);
    }
    let line = json!({"path": path, "record": record});
    (host.put(&[line]))
        .map_err(|error| PluginError::board_refused(PLUGIN, "put --batch", &error.refusal()))?;
    Ok(json!(Output { path }))
}
