//! The workflow plugin built into Board (plugins/workflow/README.md): the
//! steps that go with a skill, keyed by the skill's name. A workflow is a
//! `changes/flow/v1`. A board's own copy at `/flows/skills/<name>`, the
//! file `flows/skills/<name>.json`, replaces the default a Board skill
//! ships beside its SKILL.md, whole.
//! `for-skill` prints the workflow that applies and where it came from;
//! the `board-workflow` mod adds it to a session when the skill loads.

mod flow;
mod for_skill;

use board_model::CapabilityName;
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::schema_of;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

const PLUGIN: &str = "workflow";

/// What the plugin says of itself, which `board plugin list` and an agent
/// read first.
pub const DESCRIPTION: &str = "The steps that go with a skill, keyed by the skill's name: a \
    board's own workflow at /flows/skills/<name>, else the default a Board skill ships. \
    Use it to read the workflow a skill follows, or to give a skill this board's own steps.";

#[derive(Clone, Copy, Debug)]
pub struct Workflow;

impl Plugin for Workflow {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(board_model::RecordType, Value)> {
        Vec::new()
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        match capability.as_str() {
            "for-skill" => for_skill::for_skill(host, &input),
            other => Err(PluginError {
                code: "workflow::call::unknown_capability".to_owned(),
                message: format!("workflow offers no capability {other}; it offers for-skill"),
                fields: Map::new(),
                hint: None,
            }),
        }
    }
}

fn manifest() -> Value {
    let settings = SchemaSettings::draft2020_12;
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": PLUGIN,
        "version": "0.1.0",
        "description": DESCRIPTION,
        "metadata": {"area": "planning"},
        "types": [],
        "capabilities": [{
            "name": "for-skill",
            "description": "The workflow that applies to a skill and its source: the board's own \
                /flows/skills/<name>, the default Board ships, or none, with the block's word count. \
                A copy that does not read, or sits at /flows/skills/<name>.json, warns and the \
                default applies; a block past 85% of the mod's 800 words warns too.",
            "inputSchema": schema_of::<for_skill::Input>(settings()),
            "outputSchema": schema_of::<for_skill::Output>(settings().for_serialize()),
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false,
            },
            "_meta": {},
        }],
    })
}

#[cfg(test)]
mod tests;
