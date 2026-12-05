//! `artifacts.agree`: move an artifact to `agreed`, naming the decision
//! that accepts it.

use board_ops::{Host, PluginError};
use board_plugin::shape::{Open, Record};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::held::{self, refusal};
use crate::records::{ArtifactRecord, Decision, State};

/// The artifact and the decision that accepts it.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AgreeInput")]
pub(crate) struct Input {
    /// The artifact's record, such as /artifacts/AbCdEf0123456789xyzQ.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    path: String,
    /// The plans/decision/v1 that accepts the artifact.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    decision: String,
}

/// The artifact, now agreed, and the decision that agreed it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AgreeOutput")]
pub(crate) struct Output {
    path: String,
    state: State,
    agreed_by: String,
}

/// Sets the artifact's state to `agreed` and `agreed_by` to the decision,
/// which must hold a plans/decision/v1 record.
pub(crate) fn agree(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { path, decision } = PluginError::read_input("artifacts", "agree", input)?;
    let (mut record, blob) = held::artifact(host, &path)?;
    agreeable(&path, &record)?;
    is_decision(host, &decision)?;
    record.state = Open::Known(State::Agreed);
    record.agreed_by = Some(decision.clone());
    held::put(
        host,
        &[json!({"path": path, "expect": blob, "record": record})],
    )?;
    let output = Output {
        path,
        state: State::Agreed,
        agreed_by: decision,
    };
    Ok(serde_json::to_value(output).expect("the output is plain strings"))
}

/// Refuses to agree a superseded artifact. Any other state, including one
/// this Board does not know, can be agreed.
fn agreeable(path: &str, record: &ArtifactRecord) -> Result<(), PluginError> {
    if record.state != Open::Known(State::Superseded) {
        return Ok(());
    }
    Err(refusal(
        "artifacts::state::settled",
        format!(
            "{path} is superseded, so it cannot be agreed; agree the artifact that replaced it, {}",
            record
                .superseded_by
                .as_deref()
                .unwrap_or("which its record does not name")
        ),
        &[("path", path), ("state", "superseded")],
    ))
}

/// Refuses with `artifacts::agree::no_decision` unless `decision` holds a
/// `plans/decision/v1` record.
fn is_decision(host: &dyn Host, decision: &str) -> Result<(), PluginError> {
    let why = match held::get(host, decision)? {
        None => "holds no record",
        Some((record, _)) if record["$type"] != Decision::TYPE => {
            "is not a plans/decision/v1 record"
        }
        Some(_) => return Ok(()),
    };
    Err(refusal(
        "artifacts::agree::no_decision",
        format!(
            "{decision} {why}; pass the path of the plans/decision/v1 that accepts the artifact"
        ),
        &[("decision", decision)],
    ))
}

#[cfg(test)]
mod tests;
