//! `board/plugin/v1`, a plugin's record in a board at `/plugins/<name>/plugin`
//! beside its starlark code at `/plugins/<name>/main.star`. Board owns the
//! type and reads it by [`PluginRecord`], so a board holds no schema for it.

use serde::Deserialize;
use serde_json::{Map, Value, json};

/// `board/plugin/v1` as Board reads it: a plugin that customises a built-in
/// one, or one that offers capabilities of its own, and never both.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginRecord {
    #[serde(rename = "$type")]
    pub tag: String,
    /// The id Board gives a record of a type that takes one.
    #[serde(default)]
    pub id: Option<String>,
    /// What the plugin does.
    pub summary: String,
    /// The built-in plugin whose shipped starlark code this board's copy
    /// replaces.
    #[serde(default)]
    pub customises: Option<String>,
    /// The capabilities a board's own plugin offers.
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// The record types its code may write beyond its plugin's own types
    /// and its `/plugins/<name>/data/` folder.
    #[serde(default)]
    pub writes: Vec<String>,
    /// Who wrote it.
    #[serde(default, deserialize_with = "opt_value")]
    pub by: Option<Value>,
}

fn opt_value<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Option::<board_model::StrictValue>::deserialize(d).map(|opt| opt.map(|v| v.0))
}

/// One capability a board's own plugin offers, which the function
/// [`board_plugin_runtime::function_name`] names runs.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capability {
    pub name: String,
    pub description: String,
    /// The JSON Schema its input must pass.
    #[serde(deserialize_with = "board_model::deserialize_json_map")]
    pub input: Map<String, Value>,
    /// The JSON Schema its output must pass.
    #[serde(deserialize_with = "board_model::deserialize_json_map")]
    pub output: Map<String, Value>,
    /// Whether it writes nothing.
    pub read_only: bool,
}

impl PluginRecord {
    /// `value` read as a plugin's record, or why it is not one.
    pub fn read(value: &Value) -> Result<Self, String> {
        let record = Self::deserialize(value).map_err(|error| error.to_string())?;
        if record.tag != board_model::PLUGIN_TYPE {
            return Err(format!(
                "has the type {}, not {}",
                record.tag,
                board_model::PLUGIN_TYPE
            ));
        }
        match (&record.customises, record.capabilities.is_empty()) {
            (Some(_), false) => Err("names both customises and capabilities".to_owned()),
            (None, true) => Err("names neither customises nor capabilities".to_owned()),
            _ => Ok(record),
        }
    }
}

/// The record `board plugin copy` writes for the shipped code of `plugin`.
pub(crate) fn copied(summary: &str, plugin: &str) -> Value {
    json!({
        "$type": board_model::PLUGIN_TYPE,
        "summary": summary,
        "customises": plugin,
    })
}
