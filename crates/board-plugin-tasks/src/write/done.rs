//! `done`: marks a task done, or defers a repeating one to its next
//! occurrence, and answers a repeat, as after a retry, without writing.

use std::cell::Cell;

use board_ops::{Host, PluginError};
use board_repos::{Date, Through, landed_with, listed};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{DoneInput, Landing, Written, edit_checked, held, json_values, not_open, written};
use crate::repeat::completed;
use crate::{PLUGIN, writer};

/// The task as `done` left it. `outcome` is `already_done` and `line`
/// says so when `done` found the task done already and wrote nothing; both
/// are left out when the call wrote. The other fields are as in `Written`;
/// a repeat's `unsynced` is the code of the sync before its read, which
/// pushes any commits the clone already held. A repeat makes no commit and
/// runs no sync after the edit, so its `commit` and `unpushed` are null.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct Done {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) outcome: Option<Outcome>,
    #[serde(flatten)]
    pub(crate) written: Written,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) line: Option<String>,
}

/// What a `done` that wrote nothing found.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    /// `done` found the task done already.
    AlreadyDone,
}

/// Marks the task done, or defers a repeating one to its next occurrence.
/// A task done already is left as it is, answered from the same read and
/// sync; any other status but open is refused as finished.
pub(crate) fn done(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: DoneInput = PluginError::read_input(PLUGIN, "done", input)?;
    let repo = held(&listed(host, PLUGIN)?, &given.path);
    let landing = Landing {
        finished: true,
        push: given.push != Some(false),
    };
    let repeat = Cell::new(false);
    let change = |record: &Map<String, Value>, day: Date| {
        let status = record.get("status").cloned().unwrap_or(Value::Null);
        repeat.set(status == "done");
        if repeat.get() {
            return Ok(Vec::new());
        }
        if status != "open" {
            return Err(not_open(&given.path, status));
        }
        let mut values = json_values(completed(record, day));
        values.push(("reviewed", Some(day.to_string().into())));
        Ok(values)
    };
    let clones = Through::new(host);
    let writer = writer(host, &clones);
    let edited = edit_checked(writer, &repo, &given.path, (&|_| Ok(()), &change), landing)?;
    let repeated = repeat.get();
    let (commit, unpushed) = if repeated {
        (None, None)
    } else {
        landed_with(writer, &repo, edited.commit, landing.push)?
    };
    let conflicts = writer.conflicts_at(&repo, &[&edited.path]);
    let written = written(
        &repo,
        &edited.path,
        &edited.record,
        (commit, edited.synced, unpushed),
        conflicts,
    );
    let line = repeated.then(|| format!("already done: {} is done", written.path));
    Ok(json!(Done {
        outcome: repeated.then_some(Outcome::AlreadyDone),
        written,
        line,
    }))
}
