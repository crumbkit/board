//! Which records count as given by the owner, and which checks ask.

use serde_json::{Map, Value};

use super::{DECISION_TYPE, Observed, objects};
use crate::flow::{self, Kind as CheckKind};

/// Whether `each` counts what the owner gave: a waivable check, an
/// understanding sign-off, a mockups check, or a `records` check whose
/// `where` names `owner_signed`.
pub(super) fn owner_check(each: &flow::Check) -> bool {
    let signed = (each.conditions.as_ref()).is_some_and(|rules| rules.owner_signed == Some(true));
    each.waivable == Some(true)
        || signed
        || matches!(
            each.kind.known(),
            Some(CheckKind::Understood | CheckKind::Mockups)
        )
}

/// Whether owner checks count the answer or decision at `path` as the
/// owner's: a labelled answer or decision (`labelled`).
pub(crate) fn owner_gave(observed: &Observed, path: &str) -> bool {
    observed.covered.contains(path)
}

/// The attached decisions owner checks count as the owner's, by path.
pub(crate) fn signed_decisions(
    observed: &Observed,
) -> impl Iterator<Item = (&str, &Map<String, Value>)> {
    (observed.records.of_type(DECISION_TYPE)).filter(|(path, _)| owner_gave(observed, path))
}

/// The option of `question` whose `id` is `choice`, when the question gives
/// that id to one option only. A question that repeats an option id has no
/// chosen option.
pub(crate) fn option_of<'a>(
    question: &'a Map<String, Value>,
    choice: &str,
) -> Option<&'a Map<String, Value>> {
    if repeated_option(question).is_some() {
        return None;
    }
    objects(question, "options")
        .find(|option| option.get("id").and_then(Value::as_str) == Some(choice))
}

/// The first option id `question` gives to more than one option.
pub(crate) fn repeated_option(question: &Map<String, Value>) -> Option<&str> {
    let ids: Vec<&str> = (objects(question, "options"))
        .filter_map(|option| option.get("id")?.as_str())
        .collect();
    (ids.iter().enumerate())
        .find(|(at, id)| ids[..*at].contains(id))
        .map(|(_, id)| *id)
}
