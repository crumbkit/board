//! Where a skill's workflow comes from: the board's own copy at
//! `/flows/skills/<name>`, else the default a Board skill ships beside its
//! SKILL.md as `workflow.json`. Only the board's own tree counts; a copy in
//! a mounted repository is ignored, since its committers would otherwise
//! give the owner's agents instructions.

use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::TREE_CODES;
use serde::Deserialize;
use serde_json::{Map, Value};

/// The record type a workflow has.
pub(crate) const FLOW_TYPE: &str = "changes/flow/v1";

/// The folder of a board's own skill workflows.
pub(crate) const FOLDER: &str = "/flows/skills/";

/// The default workflow each Board skill ships, by the skill's name. A test
/// checks that every `workflow.json` beside a SKILL.md under `plugins/` is
/// listed here with its bytes.
pub(crate) const SHIPPED: [(&str, &str); 1] = [(
    "handoff",
    include_str!("../../../plugins/handoff/skills/handoff/workflow.json"),
)];

/// The parts of a `changes/flow/v1` a session reads: what it is for and
/// each phase's name, agent and instruction. Board's own check of the
/// record's schema decides whether a copy reads; this only renders it.
#[derive(Debug, Deserialize)]
pub(crate) struct Steps {
    pub(crate) name: String,
    pub(crate) summary: String,
    pub(crate) phases: Vec<Step>,
}

/// One phase of a workflow.
#[derive(Debug, Deserialize)]
pub(crate) struct Step {
    pub(crate) name: String,
    pub(crate) agent: String,
    pub(crate) instruction: String,
}

/// A workflow as a record and the steps it holds.
#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) record: Value,
    pub(crate) steps: Steps,
}

impl Found {
    /// The workflow `record` holds, or none when it is not one Board reads.
    fn of(record: Value) -> Option<Self> {
        let steps: Steps = serde_json::from_value(record.clone()).ok()?;
        (!steps.phases.is_empty()).then_some(Self { record, steps })
    }
}

/// The default workflow Board ships for `skill`, or none.
pub(crate) fn shipped(skill: &str) -> Option<Found> {
    let (_, text) = SHIPPED.iter().find(|(name, _)| *name == skill)?;
    let record = serde_json::from_str(text)
        .expect("each shipped workflow is a changes/flow/v1; a test parses it");
    Some(Found::of(record).expect("each shipped workflow has phases; a test reads it"))
}

/// What the board's own tree holds at a skill's workflow path.
#[derive(Debug)]
pub(crate) enum Copy {
    /// Nothing is there.
    Absent,
    /// A workflow for the skill.
    Read(Found),
    /// Something that is not a workflow for the skill, and why.
    Unreadable(String),
}

/// The type, check code and body of the record the board's own tree holds
/// at the logical path `path`, or none when nothing is there.
fn entry(host: &dyn Host, path: &str) -> Result<Option<Vec<Value>>, PluginError> {
    let sql = format!(
        "SELECT e.type, e.code, b.body FROM entries AS e LEFT JOIN bodies AS b ON b.blob = e.blob \
         WHERE e.logical = {} AND e.source = 'worktree'",
        literal(path)
    );
    let report = (host.query(&sql, Limit::ALL))
        .map_err(|error| PluginError::board_refused(crate::PLUGIN, "query", &error.refusal()))?;
    Ok(report.rows.into_iter().next())
}

/// Whether the board's own tree holds a record at the logical path `path`,
/// such as `/flows/skills/handoff.json`, which `board put` writes to the
/// file `flows/skills/handoff.json.json` and Board never reads as a
/// workflow.
pub(crate) fn exists(host: &dyn Host, path: &str) -> Result<bool, PluginError> {
    Ok(entry(host, path)?.is_some())
}

/// The board's own copy of `skill`'s workflow, at `path`.
pub(crate) fn copy(host: &dyn Host, skill: &str, path: &str) -> Result<Copy, PluginError> {
    let Some(row) = entry(host, path)? else {
        return Ok(Copy::Absent);
    };
    let text = |at: usize| row.get(at).and_then(Value::as_str);
    if text(0) != Some(FLOW_TYPE) {
        return Ok(Copy::Unreadable(format!("it is not a {FLOW_TYPE}")));
    }
    if let Some(code) = text(1).filter(|code| !TREE_CODES.contains(code)) {
        return Ok(Copy::Unreadable(format!(
            "Board's check refuses it with {code}"
        )));
    }
    let body = text(2).and_then(|body| serde_json::from_str::<Map<String, Value>>(body).ok());
    let Some(found) = body.map(Value::Object).and_then(Found::of) else {
        return Ok(Copy::Unreadable(
            "it does not read as a workflow".to_owned(),
        ));
    };
    if found.steps.name != skill {
        return Ok(Copy::Unreadable(format!(
            "its name is {}, not {skill}",
            found.steps.name
        )));
    }
    Ok(Copy::Read(found))
}
