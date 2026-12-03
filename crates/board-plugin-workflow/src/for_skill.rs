//! `for-skill`: the workflow that applies to a skill, where it came from,
//! and the block of steps the `board-workflow` mod adds to a session when
//! the skill loads. A copy that does not read warns and the default
//! applies, as a check that is not harmful never refuses.

use std::fmt::Write as _;

use board_ops::{Host, PluginError};
use board_plugin::shape::{Prose, Slug};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::flow::{Copy, FOLDER, Found, copy, shipped};

/// The skill to read the workflow of.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ForSkillInput")]
pub(crate) struct Input {
    /// The skill's name, such as `handoff`.
    #[schemars(with = "Slug")]
    skill: String,
}

/// Why a board's copy was passed over.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Warning {
    /// `workflow::flow::unreadable`.
    code: String,
    #[schemars(with = "Prose")]
    message: String,
}

/// The workflow that applies to the skill.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ForSkillOutput")]
pub(crate) struct Output {
    #[schemars(with = "Slug")]
    skill: String,
    /// Where the workflow came from: the board's own copy, such as
    /// `/flows/skills/handoff`, `shipped` for the default Board ships, or
    /// `none` when no workflow applies.
    source: String,
    /// The `changes/flow/v1` that applies, or null with none. A board
    /// gives the skill its own steps by editing this and writing it with
    /// `board put /flows/skills/<skill>`.
    workflow: Option<Value>,
    /// The steps as the block a session reads, or null when there is
    /// nothing to say.
    #[schemars(with = "Option<Prose>")]
    text: Option<String>,
    /// Set when the board's copy was passed over.
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<Warning>,
}

pub(crate) fn for_skill(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let asked: Input = PluginError::read_input(crate::PLUGIN, "for-skill", input)?;
    let skill = asked.skill;
    let path = format!("{FOLDER}{skill}");
    let (found, source, warning) = match copy(host, &skill, &path)? {
        Copy::Read(found) => (Some(found), path.clone(), None),
        held => {
            let warning = match held {
                Copy::Unreadable(why) => Some(Warning {
                    code: "workflow::flow::unreadable".to_owned(),
                    message: format!(
                        "{path} is not a workflow for the {skill} skill that Board reads, because \
                         {why}, so {}; run `board check {path}` and fix it",
                        if shipped(&skill).is_some() {
                            "the default Board ships applies"
                        } else {
                            "no workflow applies"
                        }
                    ),
                }),
                Copy::Absent | Copy::Read(_) => None,
            };
            match shipped(&skill) {
                Some(found) => (Some(found), "shipped".to_owned(), warning),
                None => (None, "none".to_owned(), warning),
            }
        }
    };
    let text = block(&skill, &source, found.as_ref(), warning.as_ref());
    let output = Output {
        skill,
        source,
        workflow: found.map(|found| found.record),
        text,
        warning,
    };
    Ok(serde_json::to_value(output).expect("the output is plain data"))
}

/// The block a session reads: the warning's line, then the steps with the
/// source they came from, or none when there is neither.
fn block(
    skill: &str,
    source: &str,
    found: Option<&Found>,
    warning: Option<&Warning>,
) -> Option<String> {
    let mut text = String::new();
    if let Some(warning) = warning {
        let _ = writeln!(text, "{}: {}", warning.code, warning.message);
    }
    let Some(found) = found else {
        return (!text.is_empty()).then(|| text.trim_end().to_owned());
    };
    let from = if source == "shipped" {
        "shipped with Board".to_owned()
    } else {
        format!("from {source}")
    };
    let _ = writeln!(
        text,
        "The {skill} skill's workflow, {from}. Follow its phases in order; each names the agent \
         that does it, `builder` for a worker and `lead` for the lead."
    );
    let _ = writeln!(text, "{}\n", found.steps.summary);
    for (at, step) in found.steps.phases.iter().enumerate() {
        let _ = writeln!(
            text,
            "{}. {} ({}): {}",
            at + 1,
            step.name,
            step.agent,
            step.instruction
        );
    }
    let _ = write!(
        text,
        "\n`board workflow for-skill --skill {skill}` prints this workflow. A board gives the skill \
         its own steps by writing the workflow's JSON with `board put /flows/skills/{skill}`."
    );
    Some(text)
}
