//! What owner checks count as the owner's: an answer whose `written_by` or
//! `by.person` is set, and a decision whose `by.person` is set and that no
//! hook wrote. Each counts for every record its typed fields name, and for
//! the plan revision record beside a revision's `.md` text it names.
//!
//! What a labelled answer means is read only from the typed fields of the
//! option it chose (`gates::typed::Meant`), so an answer to a
//! `plans/question/v1` counts as the owner's but approves, clears and
//! concerns nothing. [`untyped`] marks such an answer, so that a waiver,
//! which reads the chosen option's text, does not count it.

use board_model::LogicalPath;
use serde_json::{Map, Value};

use crate::change::Referenced;
use crate::gates::kinds::QUESTION_TYPE;
use crate::gates::typed::{Meant, is_answer, is_question};
use crate::gates::{DECISION_TYPE, UNDERSTANDING_TYPE, strings};

/// The types whose records an answer or decision counts for only when one
/// of its typed fields names the record's path; it counts for a ref of any
/// other type with no such field. Nothing compares content: an edit to an
/// approved record after the answer keeps the approval.
const BOUND_TYPES: [&str; 6] = [
    "changes/plan/v1",
    UNDERSTANDING_TYPE,
    "changes/flow/v1",
    "evals/eval/v1",
    "artifacts/version/v1",
    "changes/conformance/v1",
];

/// Whether an answer or decision counts for a record of type `kind` only
/// when one of its typed fields names the record's path.
pub(crate) fn binds_type(kind: &str) -> bool {
    BOUND_TYPES.contains(&kind)
}

/// Each labelled answer and decision of `records` and `accepted`, by path,
/// with the paths its typed fields name, each once ([`named`]).
pub(crate) fn labelled(records: &Referenced, accepted: &Referenced) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for each in [records, accepted] {
        for (path, (kind, body)) in &each.records {
            let counts = if is_answer(kind) {
                answer_counts(body)
            } else {
                kind == DECISION_TYPE && decision_counts(body)
            };
            if counts && !found.iter().any(|(seen, _)| seen == path) {
                found.push((path.clone(), named(records, accepted, kind, body)));
            }
        }
    }
    found
}

/// Every path the typed fields of the answer or decision `body`, of type
/// `kind`, name, each once ([`named_paths`]); an answer's question is
/// read from `records` or `accepted`, by the type Board gives it.
pub(crate) fn named(
    records: &Referenced,
    accepted: &Referenced,
    kind: &str,
    body: &Map<String, Value>,
) -> Vec<String> {
    let question = (body.get("question").and_then(Value::as_str))
        .and_then(|path| records.get(path).or_else(|| accepted.get(path)))
        .filter(|(kind, _)| is_question(kind))
        .map(|(kind, body)| (kind.as_str(), body));
    named_paths(kind, body, question)
}

/// Each labelled answer of `records` and `accepted` that answers a
/// `plans/question/v1` either holds, by path.
pub(crate) fn untyped(records: &Referenced, accepted: &Referenced) -> Vec<String> {
    let held = || (records.records.iter()).chain(accepted.records.iter());
    let older = |path: &str| held().any(|(each, (kind, _))| each == path && kind == QUESTION_TYPE);
    let mut found: Vec<String> = Vec::new();
    for (path, (kind, body)) in held() {
        let question = body.get("question").and_then(Value::as_str);
        if is_answer(kind)
            && answer_counts(body)
            && question.is_some_and(older)
            && !found.contains(path)
        {
            found.push(path.clone());
        }
    }
    found
}

/// Whether owner checks count the answer `body`: a
/// `by.person` or a `written_by` that is a string and not empty. On an
/// answer, `written_by` names the owner's surface that wrote it.
pub(crate) fn answer_counts(body: &Map<String, Value>) -> bool {
    [person(body), body.get("written_by").and_then(Value::as_str)]
        .into_iter()
        .any(|each| each.is_some_and(|text| !text.is_empty()))
}

/// Whether owner checks count the decision `body`: no
/// hook's `written_by`, and a `by.person` that is not empty.
pub(crate) fn decision_counts(body: &Map<String, Value>) -> bool {
    !truthy(body.get("written_by")) && person(body).is_some_and(|person| !person.is_empty())
}

/// The `by.person` of `body`.
fn person(body: &Map<String, Value>) -> Option<&str> {
    (body.get("by").and_then(|by| by.get("person"))).and_then(Value::as_str)
}

/// Whether a value is set as Python reads it: not null, false, zero or
/// empty.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(fields)) => !fields.is_empty(),
    }
}

/// Every path the typed fields of the record `body` of type `kind` name,
/// each once: a decision's `decides` and `refs`; for an answer, the
/// `approves`, each `clears` record and the `refs` of the option it chose
/// in `question`, of the type given, which a `plans/question/v1` has none
/// of. No text is searched for a path, and a path Board cannot parse is
/// left out. A plan revision's `.md` text is no record, so a path naming
/// one names the revision record beside it too, which owner checks read
/// to decide what the owner approved (`revision::approved`).
fn named_paths(
    kind: &str,
    body: &Map<String, Value>,
    question: Option<(&str, &Map<String, Value>)>,
) -> Vec<String> {
    let named: Vec<&str> = if kind == DECISION_TYPE {
        let decides = body.get("decides").and_then(Value::as_str);
        decides.into_iter().chain(strings(body, "refs")).collect()
    } else if is_answer(kind) {
        let choice = body.get("choice").and_then(Value::as_str);
        let meant = question.map_or_else(Meant::default, |(kind, question)| {
            Meant::of(kind, question, choice)
        });
        meant.paths()
    } else {
        Vec::new()
    };
    let mut paths: Vec<String> = Vec::new();
    let beside = |path: &str| revision_beside(path).map(str::to_owned);
    for path in named {
        if !path.starts_with('/') || path.parse::<LogicalPath>().is_err() {
            continue;
        }
        for each in std::iter::once(path.to_owned()).chain(beside(path)) {
            if !paths.contains(&each) {
                paths.push(each);
            }
        }
    }
    paths
}

/// The plan revision record whose `.md` text `path` is: `path` without
/// `.md`, when its parent folder is `plans` and the revision's id is
/// letters, digits, `-` and `_`, as `typed::revision_of` reads one.
fn revision_beside(path: &str) -> Option<&str> {
    let revision = path.strip_suffix(".md")?;
    let (parent, id) = revision.rsplit_once('/')?;
    let plain = |each: char| each.is_ascii_alphanumeric() || "-_".contains(each);
    (parent.ends_with("/plans") && !id.is_empty() && id.chars().all(plain)).then_some(revision)
}

#[cfg(test)]
mod tests;
