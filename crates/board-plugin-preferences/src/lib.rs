//! The preferences plugin built into Board (plugins/preferences/README.md):
//! the owner's preferences as Markdown records at `/preferences/<name>.md`
//! in any board. `load` gives the preferences that apply to the calling
//! session, from its board and the personal board; `find` ranks them by
//! subject; `write` adds or replaces one; `migrate` types the untyped files
//! written before the record type.

mod find;
mod load;
mod migrate;
pub mod records;
mod session;
mod store;
mod write;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::PreferenceRecord;

const PLUGIN: &str = "preferences";

/// Where a board keeps its preferences.
pub const PATH: &str = "/preferences";

#[derive(Clone, Copy, Debug)]
pub struct Preferences;

impl Plugin for Preferences {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let name = (PreferenceRecord::TYPE.parse())
            .expect("PreferenceRecord's TYPE is a record type; a test parses it");
        vec![(
            name,
            schema_of::<PreferenceRecord>(SchemaSettings::draft2020_12()),
        )]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        match capability.as_str() {
            "load" => load::load(host, &input),
            "find" => find::find(host, &input),
            "write" => write::write(host, &input),
            "migrate" => migrate::migrate(host, &input),
            other => Err(refusal(
                "preferences::call::unknown_capability",
                format!(
                    "preferences offers no capability {other}; it offers load, find, write and migrate"
                ),
                &[],
            )),
        }
    }
}

/// What the plugin says of itself, which `board plugin list` and an agent
/// read first.
pub const DESCRIPTION: &str = "The owner's preferences as typed records in each board's \
    /preferences, with the conditions under which each applies and the preference each one \
    refines. Use it to load the preferences that apply to a session, to find one on a subject, \
    and to add or replace one when the owner corrects you.";

fn manifest() -> Value {
    let settings = SchemaSettings::draft2020_12;
    let read_only = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    });
    let writes = |destructive: bool| {
        json!({
            "readOnlyHint": false,
            "destructiveHint": destructive,
            "idempotentHint": true,
            "openWorldHint": false,
        })
    };
    let capability = |name: &str, description: &str, input: Value, output: Value, hints| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": input,
            "outputSchema": output,
            "annotations": hints,
            "_meta": {},
        })
    };
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": PLUGIN,
        "version": "0.1.0",
        "description": DESCRIPTION,
        "metadata": {"area": "planning"},
        "types": [PreferenceRecord::TYPE],
        "capabilities": [
            capability(
                "load",
                "The preferences that apply to the calling session, from its board and the personal \
                 board, as the block a session starts with, and what the block left out.",
                schema_of::<load::Input>(settings()),
                schema_of::<load::Output>(settings().for_serialize()),
                read_only.clone(),
            ),
            capability(
                "find",
                "The preferences of the session's board and the personal board that share the most \
                 words with a subject.",
                schema_of::<find::Input>(settings()),
                schema_of::<find::Output>(settings().for_serialize()),
                read_only,
            ),
            capability(
                "write",
                "Add a preference to this board, or replace the one on the same subject. A \
                 refinement must narrow the preference it refines.",
                schema_of::<write::Input>(settings()),
                schema_of::<write::Output>(settings().for_serialize()),
                writes(false),
            ),
            capability(
                "migrate",
                "List each untyped preference file of this board and the record it becomes; with \
                 yes, rewrite them all in one commit.",
                schema_of::<migrate::Input>(settings()),
                schema_of::<migrate::Output>(settings().for_serialize()),
                writes(false),
            ),
        ],
    })
}

/// A refusal of the plugin's own, with `fields`.
fn refusal(code: &str, message: String, fields: &[(&str, &str)]) -> PluginError {
    PluginError {
        code: code.to_owned(),
        message,
        fields: (fields.iter())
            .map(|(name, value)| ((*name).to_owned(), Value::from(*value)))
            .collect::<Map<_, _>>(),
        hint: None,
    }
}

/// `preferences::board::refused`, for Board's refusal of `board <command>`.
fn refused(command: &str, refusal: &board_model::Refusal) -> PluginError {
    PluginError::board_refused(PLUGIN, command, refusal)
}

/// Today's UTC day, such as 2026-11-29.
fn today(host: &dyn Host) -> String {
    board_repos::today(host.settings().now, 0, std::time::Duration::ZERO).to_string()
}

#[cfg(test)]
mod tests;
