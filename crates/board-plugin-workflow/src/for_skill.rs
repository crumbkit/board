//! `for-skill`: the workflow that applies to a skill, where it came from,
//! and the block of steps the `board-workflow` mod adds to a session when
//! the skill loads, with the block's word count, warning lines included. A
//! copy that does not read, or sits at the `.json` path that `board put`
//! never reads back, warns and the default applies, as a check that is not
//! harmful never refuses. A block near or past the mod's cap warns too,
//! before the mod cuts it.

use std::fmt::Write as _;

use board_ops::{Host, PluginError};
use board_plugin::shape::{Prose, Slug};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::flow::{Copy, FOLDER, Found, copy, exists, shipped};

/// The most words the `board-workflow` mod adds to a session, its cut line
/// included; plugins/workflow/claude-code/hooks/block.ts holds the same
/// number as `MAX_WORDS`.
pub(crate) const BLOCK_WORDS: usize = 800;

/// A block holding more words than this, 85% of [`BLOCK_WORDS`], warns
/// that it is near the cap.
pub(crate) const NEAR_WORDS: usize = BLOCK_WORDS * 85 / 100;

/// What to do about a block near or past the cap, which
/// plugins/workflow/README.md spells out too.
const SHORTEN: &str = "Shorten the phases' instructions, or move their detail into the skill \
    and leave each phase a line that points to it";

/// The skill to read the workflow of.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ForSkillInput")]
pub(crate) struct Input {
    /// The skill's name, such as `handoff`.
    #[schemars(with = "Slug")]
    skill: String,
}

/// Why a board's copy was passed over, or that the block is near or past
/// the mod's cap.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Warning {
    /// `workflow::flow::unreadable`, `workflow::block::near_limit` or
    /// `workflow::block::over_limit`.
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
    /// How many words `text` holds, warning lines included, which is what
    /// the mod counts against its cap of 800, or null with no workflow.
    words: Option<usize>,
    /// Each reason the board's copy was passed over, and a block near or
    /// past the mod's cap; left out when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<Warning>,
}

pub(crate) fn for_skill(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let asked: Input = PluginError::read_input(crate::PLUGIN, "for-skill", input)?;
    let skill = asked.skill;
    let path = format!("{FOLDER}{skill}");
    let fallback = if shipped(&skill).is_some() {
        "the default Board ships applies"
    } else {
        "no workflow applies"
    };
    let mut warnings = Vec::new();
    let misplaced = format!("{path}.json");
    if exists(host, &misplaced)? {
        warnings.push(unreadable(format!(
            "{misplaced} is not read, because `board put` takes the logical path, so a workflow for \
             the {skill} skill belongs at {path} (the file flows/skills/{skill}.json); write it \
             with `board put {path}` and remove {misplaced} with `board rm {misplaced}`"
        )));
    }
    let (found, source) = match copy(host, &skill, &path)? {
        Copy::Read(found) => (Some(found), path.clone()),
        held => {
            if let Copy::Unreadable(why) = held {
                warnings.push(unreadable(format!(
                    "{path} is not a workflow for the {skill} skill that Board reads, because \
                     {why}, so {fallback}; run `board check {path}` and fix it"
                )));
            }
            match shipped(&skill) {
                Some(found) => (Some(found), "shipped".to_owned()),
                None => (None, "none".to_owned()),
            }
        }
    };
    let steps = found.as_ref().map(|found| steps(&skill, &source, found));
    let words = (steps.as_deref()).map(|steps| sized(&skill, steps, &mut warnings));
    let text = block(steps.as_deref(), &warnings);
    let output = Output {
        skill,
        source,
        workflow: found.map(|found| found.record),
        text,
        words,
        warnings,
    };
    Ok(serde_json::to_value(output).expect("the output is plain data"))
}

/// A `workflow::flow::unreadable` warning that says `message`.
fn unreadable(message: String) -> Warning {
    Warning {
        code: "workflow::flow::unreadable".to_owned(),
        message,
    }
}

/// How near the block is to the mod's cap.
#[derive(Clone, Copy)]
enum Limit {
    /// Past [`NEAR_WORDS`] and within [`BLOCK_WORDS`].
    Near,
    /// Past [`BLOCK_WORDS`], so the mod cuts the block.
    Over,
}

/// Adds the warning for a block near or past the mod's cap to `warnings`
/// when the block of `steps` needs one, and returns the words of the final
/// block, every warning line included, as the mod counts them. The warning
/// line's own words count, so a block whose steps fit can still be cut
/// once its warnings are added. The count in the message is one word
/// whatever its value, so filling it in leaves the count unchanged.
fn sized(skill: &str, steps: &str, warnings: &mut Vec<Warning>) -> usize {
    let total = |warnings: &[Warning]| count(block(Some(steps), warnings).as_deref());
    let words = total(warnings);
    if words <= NEAR_WORDS {
        return words;
    }
    warnings.push(length(skill, Limit::Near, words));
    let limit = if total(warnings) > BLOCK_WORDS {
        Limit::Over
    } else {
        Limit::Near
    };
    warnings.pop();
    warnings.push(length(skill, limit, 0));
    let words = total(warnings);
    warnings.pop();
    warnings.push(length(skill, limit, words));
    words
}

/// The words in `text`, split on whitespace as the mod splits them.
fn count(text: Option<&str>) -> usize {
    text.map_or(0, |text| text.split_whitespace().count())
}

/// The warning for a block of `words` words, warning lines included, at
/// `limit`.
fn length(skill: &str, limit: Limit, words: usize) -> Warning {
    let (code, said) = match limit {
        Limit::Over => (
            "workflow::block::over_limit",
            format!("past the {BLOCK_WORDS} words the board-workflow mod adds, so the mod cuts it"),
        ),
        Limit::Near => (
            "workflow::block::near_limit",
            format!(
                "past 85% of the {BLOCK_WORDS} words the board-workflow mod adds; past \
                 {BLOCK_WORDS} the mod cuts it"
            ),
        ),
    };
    Warning {
        code: code.to_owned(),
        message: format!(
            "The block for the {skill} skill's workflow holds {words} words, its warning lines \
             included, {said}. {SHORTEN}."
        ),
    }
}

/// The block a session reads: each warning's line, then the steps, or none
/// when there is neither.
fn block(steps: Option<&str>, warnings: &[Warning]) -> Option<String> {
    let mut text = String::new();
    for warning in warnings {
        let _ = writeln!(text, "{}: {}", warning.code, warning.message);
    }
    match steps {
        Some(steps) => text.push_str(steps),
        None => text.truncate(text.trim_end().len()),
    }
    (!text.is_empty()).then_some(text)
}

/// The steps with the source they came from, as a session reads them.
fn steps(skill: &str, source: &str, found: &Found) -> String {
    let mut text = String::new();
    let from = if source == "shipped" {
        "shipped with Board".to_owned()
    } else {
        format!("from {source}")
    };
    let _ = writeln!(
        text,
        "The {skill} skill's workflow, {from}. Do the phase whose agent is your role: `builder` \
         for a worker and `lead` for the lead."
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
    text
}
