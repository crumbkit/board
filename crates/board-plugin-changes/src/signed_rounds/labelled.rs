//! What owner checks count without a round on a board whose signed rounds
//! are off: an answer whose `written_by` or `by.person` is set, and a
//! decision whose `by.person` is set and that no hook wrote, as before
//! signed rounds. Each counts for every record its typed fields name, read
//! without a digest.
//!
//! What a labelled answer means is still read only from the typed fields of
//! the option it chose (`gates::typed::Meant`), so an answer to a
//! `plans/question/v1` counts as the owner's but approves, clears and
//! concerns nothing, as on a board that is on. [`untyped`] marks such an
//! answer, so that a waiver, which reads the chosen option's text, does not
//! count it without a round. [`answer_counts`] and [`untyped`] are the one
//! place that decides which labelled answers count; a choice to let older
//! answers count differently on boards that are off changes them and
//! `Meant::of`, and nothing else.

use serde_json::{Map, Value};

use crate::change::Referenced;
use crate::gates::DECISION_TYPE;
use crate::gates::kinds::{ANSWER_TYPE, QUESTION_TYPE};
use crate::gates::typed::is_answer;
use crate::round::named_paths;

/// Each labelled answer and decision of `records` and `accepted`, by path,
/// with the paths its typed fields name, each once.
pub(crate) fn labelled(records: &Referenced, accepted: &Referenced) -> Vec<(String, Vec<String>)> {
    let question = |body: &Map<String, Value>| {
        let path = body.get("question").and_then(Value::as_str)?;
        (records.of_type(QUESTION_TYPE))
            .chain(accepted.of_type(QUESTION_TYPE))
            .find(|(each, _)| *each == path)
            .map(|(_, body)| body)
    };
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for each in [records, accepted] {
        for (path, body) in each.of_type(ANSWER_TYPE) {
            if answer_counts(body) && !found.iter().any(|(seen, _)| seen == path) {
                let named = named_paths(ANSWER_TYPE, body, question(body));
                found.push((path.to_owned(), named));
            }
        }
        for (path, body) in each.of_type(DECISION_TYPE) {
            if decision_counts(body) && !found.iter().any(|(seen, _)| seen == path) {
                found.push((path.to_owned(), named_paths(DECISION_TYPE, body, None)));
            }
        }
    }
    found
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

/// Whether an off board's owner checks count the answer `body`: a
/// `by.person` or a `written_by` that is a string and not empty. On an
/// answer, `written_by` names the owner's surface that wrote it.
pub(crate) fn answer_counts(body: &Map<String, Value>) -> bool {
    [person(body), body.get("written_by").and_then(Value::as_str)]
        .into_iter()
        .any(|each| each.is_some_and(|text| !text.is_empty()))
}

/// Whether an off board's owner checks count the decision `body`: no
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
