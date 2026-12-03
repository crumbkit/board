//! `list`: each grant that counted, or could have counted, in the last
//! days, with its state, read without asking the owner or writing anything.
//! It selects by `until`, which a grant cannot set more than 24 hours after
//! its `at`, and lists every invalid grant whatever its dates, first, so a
//! backdated or uncommitted record is never hidden. A grant whose approval
//! Board cannot verify is listed as pending with why, so no record can
//! empty the list.

use std::time::Duration;

use board_model::moment;
use board_ops::{Host, PluginError};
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

/// Each invalid grant, then each other grant, newest first.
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
    /// For an invalid grant, why it never admits; for a pending one, why
    /// Board could not verify the owner's approval, when it could not.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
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
    let mut grants = Vec::new();
    for held in state::grants(host, "1")? {
        let derived = derive(host, &held, now);
        let recent = moment(&held.record.until).is_some_and(|until| until >= since);
        if derived.state != State::Invalid && !recent {
            continue;
        }
        grants.push(Row {
            path: held.path,
            record: held.record,
            state: derived.state,
            how: derived.how,
            why: derived.why,
        });
    }
    grants.sort_by_key(|row| row.state != State::Invalid);
    Ok(serde_json::to_value(Output { grants }).expect("the output serializes"))
}
