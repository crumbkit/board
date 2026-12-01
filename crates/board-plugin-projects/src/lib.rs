//! The projects plugin built into Board (plugins/projects/README.md): a
//! project is a Markdown record at `/projects/<name>.md` that names its
//! parent, its repositories and the roots of its task trees, and its
//! members are the records under `/projects/<name>/`. `list` lists the
//! projects of this board and of the boards it mounts, and `show` gives
//! one project with everything that belongs to it.

mod list;
mod read;
pub mod records;
mod show;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::Project;

const PLUGIN: &str = "projects";

#[derive(Clone, Copy, Debug)]
pub struct Projects;

impl Plugin for Projects {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let name =
            (Project::TYPE.parse()).expect("Project's TYPE is a record type; a test parses it");
        vec![(name, schema_of::<Project>(SchemaSettings::draft2020_12()))]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        match capability.as_str() {
            "list" => list::list(host, &input),
            "show" => show::show(host, &input),
            other => Err(refusal(
                "projects::call::unknown_capability",
                format!("projects offers no capability {other}; it offers list and show"),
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
    let capability = |name: &str, description: &str, input: Value, output: Value| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": input,
            "outputSchema": output,
            "annotations": read_only.clone(),
            "_meta": {},
        })
    };
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": PLUGIN,
        "version": "0.1.0",
        // SKILL.md's description, the callout an agent sees first.
        "description": "Projects at /projects/<name>.md that name their parent, repositories and \
            root tasks. Use it to list projects or to see one with its tasks, questions and \
            decisions.",
        "metadata": {"area": "planning"},
        "types": [Project::TYPE],
        "capabilities": [
            capability(
                "list",
                "Each project in this board and the boards it mounts, with its board, status, \
                 parent, realm, counts and last activity.",
                schema_of::<list::Input>(settings()),
                schema_of::<list::Output>(settings().for_serialize()),
            ),
            capability(
                "show",
                "One project with its ancestors, children, repositories, task trees, waiting \
                 questions, decisions and other records; a section Board cannot fill is \
                 {unavailable: <code>}.",
                schema_of::<show::Input>(settings()),
                schema_of::<show::Output>(settings().for_serialize()),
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

/// `projects::board::refused`, for Board's refusal of `board <command>`.
fn refused(command: &str, refusal: &board_model::Refusal) -> PluginError {
    PluginError::board_refused(PLUGIN, command, refusal)
}

#[cfg(test)]
mod tests;
