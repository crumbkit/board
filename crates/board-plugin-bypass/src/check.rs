//! `check`: whether a grant admits a gate's retried action. A gate that
//! refused with a code for a scope calls it with both; the newest active
//! grant of that exact code and scope admits. It writes nothing, except the
//! pending effect of a valid signed-class grant that has none.
//!
//! A gate that refuses for several reasons at once, such as the merge gate
//! for each land check it finds missing, calls `check` once for each
//! reason's scope and admits only when every call admits.

use board_ops::{Host, PluginError};
use board_plugin::shape::CodeName;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::grant::pending;
use crate::state::{self, How, State, derive};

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
}

/// Whether a grant admits, which one and how; each live grant that waits
/// for the owner, with the effect the owner signs; and each record of the
/// code and scope that can never admit, with why.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckOutput")]
pub(crate) struct Output {
    admitted: bool,
    grant: Option<String>,
    how: Option<How>,
    waiting: Vec<Waiting>,
    ignored: Vec<Ignored>,
}

/// A grant of the code and scope that admits nothing yet, with the effect
/// the owner signs, or why Board could not name or verify it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Waiting {
    grant: String,
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    effect: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

/// A record of the code and scope whose fields are not what `grant`
/// writes, so it never admits.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ignored {
    grant: String,
    why: String,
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
        waiting: Vec::new(),
        ignored: Vec::new(),
    };
    for held in state::grants(host, &condition)? {
        let derived = derive(host, &held, now);
        match derived.state {
            State::Expired => {}
            State::Invalid => output.ignored.push(Ignored {
                grant: held.path,
                why: derived.why.unwrap_or_default(),
            }),
            State::Active => {
                output.admitted = true;
                output.grant = Some(held.path);
                output.how = derived.how;
                break;
            }
            State::Pending | State::Refused => {
                let (effect, why) = match pending(host, &held.path, &held.record) {
                    Ok(effect) => (Some(effect), derived.why),
                    Err(error) => (None, Some(error.message)),
                };
                output.waiting.push(Waiting {
                    grant: held.path,
                    state: derived.state,
                    effect,
                    why,
                });
            }
        }
    }
    Ok(serde_json::to_value(output).expect("the output serializes"))
}
