//! The projects plugin built into Board (plugins/projects/README.md): a
//! project is a Markdown record at `/projects/<name>.md` that names its
//! parent, its repositories and the roots of its task trees, and its
//! members are the records under `/projects/<name>/`. `list` lists the
//! projects of this board and of the boards it mounts, and `show` gives
//! one project with everything that belongs to it. `new` and `edit` write
//! a project, `check` lists what stands between the board and a record for
//! every project, and `migrate` turns project tasks, folders and pointers
//! into project records.

mod check;
mod edit;
mod frontmatter;
mod list;
mod members;
mod migrate;
mod new;
mod read;
pub mod records;
mod show;
mod write;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::Project;
use records::proposal::Proposal;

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
        let proposal =
            (Proposal::TYPE.parse()).expect("Proposal's TYPE is a record type; a test parses it");
        vec![
            (name, schema_of::<Project>(SchemaSettings::draft2020_12())),
            (
                proposal,
                schema_of::<Proposal>(SchemaSettings::draft2020_12()),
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
            "list" => list::list(host, &input),
            "show" => show::show(host, &input),
            "new" => new::new(host, &input),
            "edit" => edit::edit(host, &input),
            "check" => check::check(host, &input),
            "migrate" => migrate::migrate(host, &input),
            other => Err(refusal(
                "projects::call::unknown_capability",
                format!(
                    "projects offers no capability {other}; it offers list, show, new, edit, \
                     check and migrate"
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
    let writing = |destructive: bool| {
        json!({
            "readOnlyHint": false,
            "destructiveHint": destructive,
            "idempotentHint": false,
            "openWorldHint": false,
        })
    };
    let capability = |name: &str, description: &str, input: Value, output: Value, hints: &Value| {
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
        "description": "Projects at /projects/<name>.md that name their parent, repositories and \
            root tasks. Use it to list, show, add, edit or check projects, or to migrate project \
            tasks and folders into project records.",
        "metadata": {"area": "planning"},
        "types": [Project::TYPE, Proposal::TYPE],
        "capabilities": [
            capability(
                "list",
                "Each project in this board and the boards it mounts, with its board, status and \
                 reason, parent, realm, repositories, counts and last activity.",
                schema_of::<list::Input>(settings()),
                schema_of::<list::Output>(settings().for_serialize()),
                &read_only,
            ),
            capability(
                "show",
                "One project with its ancestors, children, repositories and their mounts, task \
                 trees, waiting questions, decisions, answers, workspaces and other records; a \
                 section Board cannot fill is {unavailable: <code>}.",
                schema_of::<show::Input>(settings()),
                schema_of::<show::Output>(settings().for_serialize()),
                &read_only,
            ),
            capability(
                "new",
                "Write a project at /projects/<name>.md with a one-line README.md in its tasks, \
                 decisions, questions, evals and skills folders, in one commit.",
                schema_of::<new::Input>(settings()),
                schema_of::<new::Output>(settings().for_serialize()),
                &writing(false),
            ),
            capability(
                "edit",
                "Set a project's title, status and reason, parent, repositories or root tasks, \
                 keeping its body as it is.",
                schema_of::<edit::Input>(settings()),
                schema_of::<edit::Output>(settings().for_serialize()),
                &writing(true),
            ),
            capability(
                "check",
                "List folders under /projects/ with no project record, v2 project tasks, listed \
                 tasks that have a parent, tasks two projects list and parent cycles; exits 1 \
                 when it lists any.",
                schema_of::<check::Input>(settings()),
                schema_of::<check::Output>(settings().for_serialize()),
                &read_only,
            ),
            capability(
                "migrate",
                "Propose a project record for each v2 project task and pointer under \
                 /projects/, store the proposal with --out, and apply an edited one with --plan \
                 <path> --yes, one bulk commit per repository.",
                schema_of::<migrate::Input>(settings()),
                schema_of::<migrate::Output>(settings().for_serialize()),
                &writing(true),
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
