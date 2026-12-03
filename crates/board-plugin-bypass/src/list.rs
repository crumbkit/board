//! `list`: each grant written in the last days, newest first, with its
//! state, read without asking the owner or writing anything.

use std::time::Duration;

use board_model::utc_seconds;
use board_ops::{Host, PluginError, literal};
use board_plugin::shape::whole;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::records::GrantRecord;
use crate::state::{self, How, State, derive};

/// How many days back to list, left out 7.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListInput")]
pub(crate) struct Input {
    /// How many days back to list, from 1 to 366; left out, 7.
    #[serde(default, deserialize_with = "optional_whole")]
    #[schemars(range(min = 1, max = 366))]
    days: Option<u16>,
}

/// Each grant, newest first.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListOutput")]
pub(crate) struct Output {
    grants: Vec<Row>,
}

/// One grant, its fields and its state.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Row {
    path: String,
    #[serde(flatten)]
    record: GrantRecord,
    state: State,
    how: Option<How>,
    /// The break-glass record, once a gate admitted through one.
    break_glass: Option<String>,
}

fn optional_whole<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u16>, D::Error> {
    whole(deserializer).map(Some)
}

pub(crate) fn list(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let input: Input = PluginError::read_input(crate::PLUGIN, "list", input)?;
    let now = host.settings().now;
    let days = u64::from(input.days.unwrap_or(7));
    let since = now - Duration::from_secs(days * 24 * 60 * 60);
    let condition = format!(
        "json_extract(body, '$.at') >= {}",
        literal(&utc_seconds(since))
    );
    let mut grants = Vec::new();
    for held in state::grants(host, &condition)? {
        let derived = derive(host, &held, now, false)?;
        grants.push(Row {
            break_glass: state::break_glass(host, &held.path)?,
            path: held.path,
            record: held.record,
            state: derived.state,
            how: derived.how,
        });
    }
    Ok(serde_json::to_value(Output { grants }).expect("the output serializes"))
}
