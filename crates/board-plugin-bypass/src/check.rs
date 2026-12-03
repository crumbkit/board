//! `check`: whether a grant admits a gate's retried action. A gate that
//! refused with a code for a scope calls it with both; the newest active
//! grant of that exact code and scope admits. When the owner's break-glass
//! answer admits a grant, `check` first writes its `bypass/break-glass/v1`,
//! so a use is never admitted unrecorded.

use board_model::utc_seconds;
use board_ops::{Host, PluginError};
use board_plugin::shape::{CodeName, Tag};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::grant::pending;
use crate::records::BreakGlassRecord;
use crate::refused;
use crate::state::{self, Held, How, State, derive};

/// The gate's code and scope.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckInput")]
pub(crate) struct Input {
    /// The code the gate refuses with.
    #[schemars(with = "CodeName")]
    gate: String,
    /// The scope the gate prints in `bypass_scope`.
    #[schemars(regex(pattern = r"^/\S*$"))]
    scope: String,
    /// Whether the gate is merge, the board settings write or the board
    /// signature, which an owner grant passes only once signed or
    /// break-glass; left out, false.
    #[serde(default)]
    at_merge: bool,
}

/// Whether a grant admits, which one and how; and each live grant that
/// waits for the owner, with the effect the owner signs.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckOutput")]
pub(crate) struct Output {
    admitted: bool,
    grant: Option<String>,
    how: Option<How>,
    break_glass: Option<String>,
    waiting: Vec<Waiting>,
}

/// A grant of the code and scope that admits nothing yet.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Waiting {
    grant: String,
    state: State,
    effect: String,
}

pub(crate) fn check(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let input: Input = PluginError::read_input(crate::PLUGIN, "check", input)?;
    let condition = format!(
        "json_extract(body, '$.gate') = {} AND json_extract(body, '$.scope') = {}",
        board_ops::literal(&input.gate),
        board_ops::literal(&input.scope)
    );
    let now = host.settings().now;
    let mut output = Output {
        admitted: false,
        grant: None,
        how: None,
        break_glass: None,
        waiting: Vec::new(),
    };
    for held in state::grants(host, &condition)? {
        let derived = derive(host, &held, now, input.at_merge)?;
        match derived.state {
            State::Expired => {}
            State::Active => {
                output.break_glass = match &derived.break_glass {
                    Some(answer) => Some(recorded(host, &held, answer)?),
                    None => None,
                };
                output.admitted = true;
                output.grant = Some(held.path);
                output.how = derived.how;
                break;
            }
            State::Pending | State::Refused => output.waiting.push(Waiting {
                effect: pending(host, &held.path, &held.record)?,
                grant: held.path,
                state: derived.state,
            }),
        }
    }
    Ok(serde_json::to_value(output).expect("the output serializes"))
}

/// The break-glass record of `held`, written first when there is none, for
/// the use `answer` approved.
fn recorded(host: &dyn Host, held: &Held, answer: &str) -> Result<String, PluginError> {
    if let Some(path) = state::break_glass(host, &held.path)? {
        return Ok(path);
    }
    let effect = pending(host, &held.path, &held.record)?;
    let record = BreakGlassRecord {
        tag: Tag::default(),
        grant: held.path.clone(),
        answer: answer.to_owned(),
        effect: format!("sha256:{effect}"),
        at: utc_seconds(host.settings().now),
    };
    let path = format!("{}/break-glass", held.path);
    let line = json!({"path": path, "expect": "none", "record": record});
    (host.put(&[line])).map_err(|error| refused("put", &error.refusal()))?;
    Ok(path)
}
