//! What an owner's answer means, read only from the typed fields of the
//! option it chose: the plan revision its `approves` names, the
//! differences its `clears` names by conformance record and id, and the
//! records its `refs` names. A `plans/question/v1` option has none of these
//! fields, so an answer to a v1 question approves, clears and concerns
//! nothing. No owner check searches an option's text, a question's text or
//! a decision's text for a path or an element.

use serde_json::{Map, Value};

use super::kinds::{ANSWER_TYPE, QUESTION_TYPE};
use super::{Observed, objects, option_of, strings};

/// The question type whose options carry typed fields.
pub(crate) const QUESTION_V2: &str = "plans/question/v2";
/// The answer type `plans.answer` writes since questions carry typed
/// fields.
pub(crate) const ANSWER_V2: &str = "plans/answer/v2";
/// Every question type the plans plugin ships.
pub(crate) const QUESTION_TYPES: [&str; 2] = [QUESTION_TYPE, QUESTION_V2];
/// Every answer type the plans plugin ships.
pub(crate) const ANSWER_TYPES: [&str; 2] = [ANSWER_TYPE, ANSWER_V2];

/// Whether `kind` is an answer of either version.
pub(crate) fn is_answer(kind: &str) -> bool {
    ANSWER_TYPES.contains(&kind)
}

/// Whether `kind` is a question of either version.
pub(crate) fn is_question(kind: &str) -> bool {
    QUESTION_TYPES.contains(&kind)
}

/// What the option an answer chose means in its typed fields.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Meant<'a> {
    /// The plan revision it approves.
    pub(crate) approves: Option<&'a str>,
    /// Each difference it accepts, as its conformance record and its id.
    pub(crate) clears: Vec<(&'a str, &'a str)>,
    /// The records it concerns.
    pub(crate) refs: Vec<&'a str>,
}

impl<'a> Meant<'a> {
    /// What the option of `question`, of type `kind`, whose id is `choice`
    /// means: nothing for a v1 question, for an id no single option has,
    /// or for no choice.
    pub(crate) fn of(kind: &str, question: &'a Map<String, Value>, choice: Option<&str>) -> Self {
        let option = choice.and_then(|choice| option_of(question, choice));
        let Some(option) = option.filter(|_| kind == QUESTION_V2) else {
            return Self::default();
        };
        Self {
            approves: option.get("approves").and_then(Value::as_str),
            clears: (objects(option, "clears"))
                .filter_map(|each| {
                    let conformance = each.get("conformance")?.as_str()?;
                    Some((conformance, each.get("difference")?.as_str()?))
                })
                .collect(),
            refs: strings(option, "refs").collect(),
        }
    }

    /// What the option of `question` whose id is `choice` means, reading
    /// the question's version from its own `$type`, as a round reads a
    /// record it fetched whole.
    pub(crate) fn of_body(question: &'a Map<String, Value>, choice: Option<&str>) -> Self {
        let kind = question
            .get("$type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        Self::of(kind, question, choice)
    }

    /// Every path these fields name, each once, in the order named.
    pub(crate) fn paths(&self) -> Vec<&'a str> {
        let mut found: Vec<&str> = Vec::new();
        let named = (self.approves.into_iter())
            .chain(self.clears.iter().map(|(conformance, _)| *conformance))
            .chain(self.refs.iter().copied());
        for path in named {
            if !found.contains(&path) {
                found.push(path);
            }
        }
        found
    }
}

/// What the option `answer` chose means: the question its `question` names
/// is read attached, or at a path a difference names.
pub(crate) fn meant<'a>(observed: &'a Observed, answer: &Map<String, Value>) -> Meant<'a> {
    let Some(question) = answer.get("question").and_then(Value::as_str) else {
        return Meant::default();
    };
    let found = (observed.accepted.get(question)).or_else(|| observed.records.get(question));
    let Some((kind, asked)) = found.filter(|(kind, _)| is_question(kind)) else {
        return Meant::default();
    };
    Meant::of(kind, asked, answer.get("choice").and_then(Value::as_str))
}

/// Whether the answer or decision at `holder` names the record at `path`
/// in one of its typed fields, so the holder counts for that record.
pub(crate) fn binds(observed: &Observed, holder: &str, path: &str) -> bool {
    (observed.bound.get(holder)).is_some_and(|bound| bound.contains(path))
}

/// Whether the answer or decision at `holder` counts for `path`, a ref to a
/// record of type `kind`. A ref of a type that `labelled::binds_type`
/// lists counts only when one of the holder's typed fields names `path`; a
/// ref of any other type counts by path alone.
pub(crate) fn binds_ref(observed: &Observed, holder: &str, kind: &str, path: &str) -> bool {
    !super::labelled::binds_type(kind) || binds(observed, holder, path)
}

/// The id of the revision of the change's plan `path` names exactly: the
/// change's path, `/plans/`, and an id of letters, digits, `-` and `_`,
/// with nothing after it; with `md`, its `.md` text names it too.
pub(crate) fn revision_of(observed: &Observed, path: &str, md: bool) -> Option<String> {
    let prefix = format!("{}/plans/", observed.path);
    let rest = path.strip_prefix(&prefix)?;
    let id = if md {
        rest.strip_suffix(".md").unwrap_or(rest)
    } else {
        rest
    };
    let plain = |each: char| each.is_ascii_alphanumeric() || "-_".contains(each);
    (!id.is_empty() && id.chars().all(plain)).then(|| format!("{prefix}{id}"))
}
