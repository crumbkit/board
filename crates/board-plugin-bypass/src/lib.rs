//! The bypass plugin built into Board (plugins/bypass/README.md): one
//! spelling that bypasses any gate. `grant` writes a `bypass/grant/v1` at
//! `/bypasses/<id>` for one gate code and one scope, with a reason and a
//! window; `check` says whether a grant admits a gate's retried action; and
//! `list` shows recent grants. Board sets a grant's class from its registry
//! of gates (`board_model::BYPASS_GATES`). An owner, signing or leak grant
//! asks the owner, through a pending effect the owner signs with Touch ID and a
//! question whose break-glass option admits it unsigned.

mod check;
mod grant;
mod list;
pub mod records;
mod state;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::{BreakGlassRecord, GrantRecord};

const PLUGIN: &str = "bypass";

/// The capability whose effect the owner signs for a grant.
const GRANT: &str = "bypass.grant";

/// Where grants are written.
const FOLDER: &str = "/bypasses/";

#[derive(Clone, Copy, Debug)]
pub struct Bypass;

impl Plugin for Bypass {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let settings = SchemaSettings::draft2020_12;
        let typed = |name: &str| {
            name.parse()
                .expect("each TYPE is a record type; a test parses it")
        };
        vec![
            (
                typed(GrantRecord::TYPE),
                schema_of::<GrantRecord>(settings()),
            ),
            (
                typed(BreakGlassRecord::TYPE),
                schema_of::<BreakGlassRecord>(settings()),
            ),
        ]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        match capability.as_str() {
            "grant" => grant::grant(host, &input),
            "check" => check::check(host, &input),
            "list" => list::list(host, &input),
            other => Err(refusal(
                "bypass::call::unknown_capability",
                format!("bypass offers no capability {other}; it offers grant, check and list"),
                &[],
            )),
        }
    }
}

fn manifest() -> Value {
    let settings = SchemaSettings::draft2020_12;
    let hints = |read_only: bool| {
        json!({
            "readOnlyHint": read_only,
            "destructiveHint": false,
            "idempotentHint": read_only,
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
        // SKILL.md's description, the callout an agent sees first.
        "description": "Bypasses a gate that refused, with a reason that is recorded and shown to \
            the owner. Use it when a gate refuses and fixing the cause or waiting is worse than \
            going on.",
        "metadata": {"area": "planning"},
        "types": [GrantRecord::TYPE, BreakGlassRecord::TYPE],
        "capabilities": [
            capability(
                "grant",
                "Bypass one gate for one scope for a while, with a reason of at least 20 words \
                 and a confirmation that repeats the code and scope. An owner, signing or leak \
                 gate waits for the owner.",
                schema_of::<grant::Input>(settings()),
                schema_of::<grant::Output>(settings().for_serialize()),
                hints(false),
            )
            .as_object()
            .cloned()
            .map(|mut grant| {
                grant.insert("env".to_owned(), json!(grant::SESSION_VARIABLES));
                Value::Object(grant)
            })
            .expect("a capability is an object"),
            capability(
                "check",
                "Whether a grant admits the gate's retried action, for a gate to call.",
                schema_of::<check::Input>(settings()),
                schema_of::<check::Output>(settings().for_serialize()),
                hints(false),
            ),
            capability(
                "list",
                "Each grant written in the last days, newest first, with its state.",
                schema_of::<list::Input>(settings()),
                schema_of::<list::Output>(settings().for_serialize()),
                hints(true),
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

/// `bypass::board::refused`, for Board's refusal of `board <command>`.
fn refused(command: &str, refusal: &board_model::Refusal) -> PluginError {
    PluginError::board_refused(PLUGIN, command, refusal)
}

#[cfg(test)]
mod tests;
