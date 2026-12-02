//! The `run` check kind: an attached run of the change's check suite on its
//! head that is full, clean and passing.

use serde_json::{Map, Value};

use super::{NO_HEAD, Observed, RUN_TYPE, objects, same_commit};
use crate::flow::Scope;

/// Whether any of a run's `versions` names `head`.
pub(crate) fn ran_on(run: &Map<String, Value>, head: &str) -> bool {
    (run.get("versions")
        .and_then(Value::as_object)
        .into_iter()
        .flatten())
    .any(|(_, version)| same_commit(Some(version), head))
}

/// What a `run` check of `scope` misses: an attached run of the change's
/// suite on its head that is full, clean and passing.
pub(super) fn run_missing(observed: &Observed, scope: Scope) -> Option<String> {
    let Some(suite) = &observed.suite else {
        if !observed.change.v1 {
            return Some("the change names no check suite".to_owned());
        }
        return Some(format!(
            "no contributing doc in {} names a runs/suite/v1 path as its check suite",
            observed.change.mount
        ));
    };
    let Some(head) = &observed.change.head else {
        return Some(NO_HEAD.to_owned());
    };
    let runs = format!("{suite}/runs/");
    let passed = (observed.records.of_type(RUN_TYPE)).any(|(path, body)| {
        path.starts_with(&runs)
            && body.get("scope").and_then(Value::as_str) == Some(scope.as_str())
            && body.get("dirty") == Some(&Value::Bool(false))
            && ran_on(body, head)
            && !objects(body, "results").any(|result| {
                matches!(
                    result.get("outcome").and_then(Value::as_str),
                    Some("fail" | "error")
                )
            })
    });
    (!passed).then(|| format!("no attached run of {suite} on {head} is full, clean and passing"))
}
