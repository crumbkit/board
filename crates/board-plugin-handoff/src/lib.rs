//! The handoff plugin built into Board (plugins/handoff/README.md):
//! handoffs, research reports, retros and role state as `handoff/doc/v1`
//! Markdown records beside their subject, each `current` or `superseded`.
//! `write` writes one and supersedes the record it replaces in the same
//! commit, `show` and `list` read them, and `adopt` types a plain file
//! where it lies.

mod adopt;
mod doc;
mod list;
pub mod records;
mod write;

use board_model::{CapabilityName, PluginCode, PluginName, RecordType, Refusal};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::HandoffDoc;

const PLUGIN: &str = "handoff";

/// The variables that name the session a write is by, read as `board put`
/// reads them: `BOARD_SESSION` first, then Claude Code's host session.
const SESSION_VARIABLES: [&str; 2] = ["BOARD_SESSION", "CLAUDE_CODE_HOST_SESSION_ID"];

#[derive(Clone, Copy, Debug)]
pub struct Handoff;

impl Plugin for Handoff {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let name = (HandoffDoc::TYPE.parse())
            .expect("HandoffDoc's TYPE is a record type; a test parses it");
        vec![(
            name,
            schema_of::<HandoffDoc>(SchemaSettings::draft2020_12()),
        )]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        match capability.as_str() {
            "write" => write::write(host, &input),
            "show" => list::show(host, &input),
            "list" => list::list(host, &input),
            "adopt" => adopt::adopt(host, &input),
            other => Err(refusal(
                "handoff::call::unknown_capability",
                format!(
                    "handoff offers no capability {other}; it offers write, show, list and adopt"
                ),
                &[],
            )),
        }
    }
}

fn manifest() -> Value {
    let settings = SchemaSettings::draft2020_12;
    let read_only = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    });
    let writes = |idempotent: bool| {
        json!({
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": idempotent,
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
    let mut write = capability(
        "write",
        "Write a handoff, research report, retro or role state beside its subject as the current \
         record, and mark the record it replaces superseded in the same commit.",
        schema_of::<write::Input>(settings()),
        schema_of::<write::Output>(settings().for_serialize()),
        writes(false),
    );
    write["env"] = json!(SESSION_VARIABLES);
    let mut adopt = capability(
        "adopt",
        "Give existing Markdown files the handoff frontmatter where they lie, keeping each body \
         byte for byte; the newest handoff per subject and role becomes current. --dry-run only \
         prints.",
        schema_of::<adopt::Input>(settings()),
        schema_of::<adopt::Output>(settings().for_serialize()),
        writes(true),
    );
    adopt["env"] = json!(SESSION_VARIABLES);
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": PLUGIN,
        "version": "0.1.0",
        // The handoff-records skill's description, the callout an agent sees first.
        "description": "Typed handoff, research, retro and role-state records, each current or \
            superseded. Use it only where `board plugin list` shows handoff enabled; elsewhere the \
            home handoff skill applies.",
        "metadata": {"area": "planning"},
        "types": [HandoffDoc::TYPE],
        "capabilities": [
            write,
            capability(
                "show",
                "Print the current record of a kind for a subject, and a role when given, with \
                 its body.",
                schema_of::<list::ShowInput>(settings()),
                schema_of::<list::ShowOutput>(settings().for_serialize()),
                read_only.clone(),
            ),
            capability(
                "list",
                "List the current records, by subject, kind and role; --all adds the superseded \
                 ones.",
                schema_of::<list::Input>(settings()),
                schema_of::<list::Output>(settings().for_serialize()),
                read_only,
            ),
            adopt,
        ],
    })
}

/// A refusal of the plugin's own, with `fields`.
fn refusal(code: &str, message: String, fields: &[(&str, Value)]) -> PluginError {
    PluginError {
        code: code.to_owned(),
        message,
        fields: (fields.iter())
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect::<Map<_, _>>(),
        hint: None,
    }
}

/// [`refusal`] with a hint.
fn hinted(code: &str, message: String, fields: &[(&str, Value)], hint: String) -> PluginError {
    let mut refused = refusal(code, message, fields);
    refused.hint = Some(hint);
    refused
}

/// `handoff::board::refused`, for Board's refusal of `board <command>`.
fn refused(command: &str, refusal: &Refusal) -> PluginError {
    PluginError::board_refused(PLUGIN, command, refusal)
}

/// Prints `warning` after the call, and returns its message for the
/// output's `warnings`.
fn warn(host: &dyn Host, code: &str, message: String, fields: &[(&str, Value)]) -> String {
    warned(host, code, message, fields, None)
}

/// [`warn`] with `hint`, the next step Board prints after the warning.
fn warn_hinted(
    host: &dyn Host,
    code: &str,
    message: String,
    fields: &[(&str, Value)],
    hint: String,
) -> String {
    warned(host, code, message, fields, Some(hint))
}

/// The warning [`warn`] and [`warn_hinted`] give.
fn warned(
    host: &dyn Host,
    code: &str,
    message: String,
    fields: &[(&str, Value)],
    hint: Option<String>,
) -> String {
    let plugin: PluginName = PLUGIN.parse().expect("handoff is a plugin name");
    let code = PluginCode::parse(&plugin, code.to_owned()).expect(
        "every code the plugin gives is `handoff::<area>::<reason>`; its tests warn with each",
    );
    let fields = (fields.iter())
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    let mut warning = Refusal::plugin(code, message.clone(), fields);
    warning.hint = hint;
    host.warn(&warning);
    message
}

#[cfg(test)]
mod tests;
