//! Whether the build conforms to each mockup version the plan names: the
//! newest conformance record at the head says it matches, or each
//! difference it lists stops blocking because the owner accepted it in
//! answering the question it names, or in the answer its `accepted` names,
//! and the accepting option's `clears` names the difference by the
//! conformance record that lists it and its `id`. A record that gives two
//! differences one `id` clears none of them.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{ACCEPT, CONFORMANCE_TYPE, versioned, versions_missing};
use crate::change::{NOT_FOUND, name_in};
use crate::gates::kinds::{ANSWER_TYPE, QUESTION_TYPE};
use crate::gates::typed::{binds, is_answer, is_question, meant};
use crate::gates::{NO_HEAD, Observed, objects, option_of, owner_gave, same_commit};

/// How one difference reads: the element, how it departs and what each
/// side shows.
fn difference(each: &Map<String, Value>) -> String {
    let text = |key: &str| each.get(key).and_then(Value::as_str).unwrap_or("?");
    let built = (each.get("built").and_then(Value::as_str))
        .map_or_else(String::new, |built| format!(", built {built}"));
    format!(
        "{} is {}, expected {}{built}",
        text("element"),
        text("kind"),
        text("expected")
    )
}

/// Whether the owner has accepted the difference `each` in answering the
/// question it names, so it no longer blocks: an attached plans/answer/v1
/// to that question that the owner signed (`gates::owner_gave`), whose
/// question `blocks` the change, that chose the question's [`ACCEPT`]
/// option, and whose chosen option's `clears` names the difference
/// ([`names_difference`]). `Err` holds the code and reason of the first
/// attached answer to the question that does not clear it, or none when the
/// difference names no question or nothing answers it.
fn cleared(
    observed: &Observed,
    listed: &str,
    each: &Map<String, Value>,
) -> Result<(), Option<(&'static str, String)>> {
    let Some(question) = each.get("question").and_then(Value::as_str) else {
        return Err(None);
    };
    let mut first = None;
    for (path, answer) in observed.records.of_type(ANSWER_TYPE) {
        if answer.get("question").and_then(Value::as_str) != Some(question) {
            continue;
        }
        let why = if !owner_gave(observed, path) {
            Some((
                "changes::ux::question_not_owner",
                format!("no round the owner signed names {path} with its current content"),
            ))
        } else if blocks(observed, question) != Some(observed.path.as_str()) {
            Some((
                "changes::ux::question_unrelated",
                format!(
                    "the question {question} is not a {QUESTION_TYPE} whose blocks names {}",
                    observed.path
                ),
            ))
        } else if !accepts(observed, answer) {
            Some((
                "changes::ux::question_not_accepting",
                format!("{path} did not choose the `{ACCEPT}` option of {question}"),
            ))
        } else if !names_difference(observed, path, answer, listed, each) {
            Some(("changes::ux::question_unnamed", unnamed(listed, each)))
        } else {
            None
        };
        match why {
            None => return Ok(()),
            Some(why) => {
                first.get_or_insert(why);
            }
        }
    }
    Err(first)
}

/// The `blocks` of the question at `question`, read attached or at the path
/// a difference names.
fn blocks<'a>(observed: &'a Observed, question: &str) -> Option<&'a str> {
    asked(observed, question)?.get("blocks")?.as_str()
}

/// The question at `question`, of either version, read attached or at the
/// path a difference names.
fn asked<'a>(observed: &'a Observed, question: &str) -> Option<&'a Map<String, Value>> {
    (observed.accepted.get(question))
        .or_else(|| observed.records.get(question))
        .filter(|(kind, _)| is_question(kind))
        .map(|(_, body)| body)
}

/// Whether the option the answer at `path` chose names the difference
/// `each` in its `clears`, by `listed`, the conformance record that lists
/// it, and its `id`, and the signature that covers the answer binds that
/// record. A difference without an `id` is named by none, and a difference
/// a later record adds is named only by a new answer, so one acceptance
/// settles only the differences the owner read in the option he chose.
fn names_difference(
    observed: &Observed,
    path: &str,
    answer: &Map<String, Value>,
    listed: &str,
    each: &Map<String, Value>,
) -> bool {
    let Some(id) = each.get("id").and_then(Value::as_str) else {
        return false;
    };
    meant(observed, answer).clears.contains(&(listed, id)) && binds(observed, path, listed)
}

/// The code of a difference left blocking because its record repeats an id.
const REPEATED: &str = "changes::ux::repeated_difference";

/// The first difference id `record` gives to more than one difference. The
/// record's schema says each id is unique but cannot check it, so a record
/// that repeats one clears nothing: otherwise one `clears` entry the owner
/// read as one difference would settle every difference with that id.
fn repeated_difference(record: &Map<String, Value>) -> Option<&str> {
    let ids: Vec<&str> = (objects(record, "differences"))
        .filter_map(|each| each.get("id")?.as_str())
        .collect();
    (ids.iter().enumerate())
        .find(|(at, id)| ids[..*at].contains(id))
        .map(|(_, id)| *id)
}

/// Why an acceptance whose `clears` does not name a difference does not
/// settle it.
fn unnamed(listed: &str, each: &Map<String, Value>) -> String {
    match each.get("id").and_then(Value::as_str) {
        Some(id) => format!(
            "the option chosen does not name {listed} and the id {id} in its clears, so the \
             acceptance does not cover it; ask the owner a question whose accept option clears it"
        ),
        None => format!(
            "the difference in {listed} has no id, so no acceptance can name it; have the critic \
             write a new conformance record with an id on each difference"
        ),
    }
}

/// Whether `answer` chose the [`ACCEPT`] option of the question it
/// answers, which Board reads attached or at a path a difference names, and
/// which gives that id to one option only.
fn accepts(observed: &Observed, answer: &Map<String, Value>) -> bool {
    let field = |key| answer.get(key).and_then(Value::as_str);
    let (Some(question), Some(ACCEPT)) = (field("question"), field("choice")) else {
        return false;
    };
    asked(observed, question).is_some_and(|asked| option_of(asked, ACCEPT).is_some())
}

/// Why the answer a difference names as `accepted` does not settle it: the
/// code, and what it means. An acceptance settles a difference when Board
/// reads a `plans/answer/v1` at the path, attached or not, that the owner
/// gave as the question route counts one, under the change's own folder or
/// under the project of the change's repository, `/projects/<repo>/`, to a
/// `plans/question/v1` whose `blocks` names the change.
fn unaccepted(
    observed: &Observed,
    path: &str,
    listed: &str,
    each: &Map<String, Value>,
) -> Option<(&'static str, String)> {
    let found = (observed.accepted.get(path)).or_else(|| observed.records.get(path));
    let Some((kind, body)) = found else {
        let code = (observed.accepted.unreadable.iter())
            .find_map(|(each, code)| (each == path && code != NOT_FOUND).then_some(code));
        let why = code.map_or_else(
            || "nothing is at that path".to_owned(),
            |code| format!("Board does not read the record there ({code})"),
        );
        return Some(("changes::ux::acceptance_dangling", why));
    };
    if !is_answer(kind) {
        return Some((
            "changes::ux::acceptance_not_answer",
            format!("the record there is a {kind}, not a {ANSWER_TYPE}"),
        ));
    }
    if !owner_gave(observed, path) {
        return Some((
            "changes::ux::acceptance_not_owner",
            "no round the owner signed names the answer with its current content, so the owner \
             did not give it; ask the owner to sign it with `board changes round`"
                .to_owned(),
        ));
    }
    let repo = name_in(&observed.change.mount);
    let own = format!("{}/", observed.path);
    let project = format!("/projects/{repo}/");
    if !path.starts_with(&own) && (repo.is_empty() || !path.starts_with(&project)) {
        return Some((
            "changes::ux::acceptance_elsewhere",
            format!("the answer is under neither {own} nor {project}"),
        ));
    }
    let question = body.get("question").and_then(Value::as_str).unwrap_or("?");
    let asked = (observed.accepted.get(question)).or_else(|| observed.records.get(question));
    let blocks = asked
        .filter(|(kind, _)| is_question(kind))
        .and_then(|(_, body)| body.get("blocks").and_then(Value::as_str));
    if blocks != Some(observed.path.as_str()) {
        let unread = (observed.accepted.unreadable.iter())
            .find_map(|(each, code)| (each == question && code != NOT_FOUND).then_some(code))
            .map_or_else(String::new, |code| {
                format!("; Board does not read the record there ({code})")
            });
        return Some((
            "changes::ux::acceptance_unrelated",
            format!(
                "the answer's question {question} is not a {QUESTION_TYPE} whose blocks names \
                 {}{unread}",
                observed.path
            ),
        ));
    }
    if !accepts(observed, body) {
        return Some((
            "changes::ux::acceptance_not_accepting",
            format!(
                "the answer did not choose the `{ACCEPT}` option of its question {question}, so \
                 it does not accept the difference"
            ),
        ));
    }
    if !names_difference(observed, path, body, listed, each) {
        return Some(("changes::ux::acceptance_unnamed", unnamed(listed, each)));
    }
    None
}

/// What a difference leaves unsettled: none when the owner answered its
/// question or accepted it, and otherwise how it reads, with the code and
/// reason an answer to its question does not clear it.
fn unsettled(observed: &Observed, listed: &str, each: &Map<String, Value>) -> Option<String> {
    let why = cleared(observed, listed, each).err()?;
    let Some(path) = each.get("accepted").and_then(Value::as_str) else {
        return Some(match why {
            None => difference(each),
            Some((code, why)) => format!("{} ({code}): {why}", difference(each)),
        });
    };
    let (code, why) = unaccepted(observed, path, listed, each)?;
    let element = each.get("element").and_then(Value::as_str).unwrap_or("?");
    Some(format!(
        "{element} names {path} as accepted ({code}): {why}"
    ))
}

/// A sortable form of a UTC timestamp ending in `Z`: the whole seconds, then
/// the fraction with its trailing zeros dropped, so `10:00:00.5Z` sorts after
/// `10:00:00Z`. A record with no timestamp sorts first.
fn instant(at: Option<&str>) -> (String, String) {
    let at = at.unwrap_or_default().trim_end_matches('Z');
    let (whole, fraction) = at.split_once('.').unwrap_or((at, ""));
    (whole.to_owned(), fraction.trim_end_matches('0').to_owned())
}

/// The record that decides a mockup version, with its path: the newest at
/// the head, by its `at`, and by its path when two share one.
fn latest<'a>(
    observed: &'a Observed,
    head: &str,
    mockup: &str,
    version: &str,
) -> Option<(&'a str, &'a Map<String, Value>)> {
    let text = |body: &'a Map<String, Value>, key: &str| {
        body.get(key).and_then(Value::as_str).map(str::to_owned)
    };
    (observed.records.of_type(CONFORMANCE_TYPE))
        .filter(|(_, body)| {
            same_commit(body.get("head"), head)
                && text(body, "mockup").as_deref() == Some(mockup)
                && text(body, "version").as_deref() == Some(version)
        })
        .max_by_key(|(path, body)| (instant(text(body, "at").as_deref()), *path))
}

/// Each mockup the plan lists lacks a version, or lacks a newest record at
/// the head that says the build matches it. A difference the owner answered
/// in a plans/answer/v1, or accepted in the answer its `accepted` names,
/// does not count. The detail lists every difference left.
pub(crate) fn built_missing(
    observed: &Observed,
    found: &BTreeMap<String, String>,
) -> Option<String> {
    if let Some(bare) = versions_missing(found) {
        return Some(bare);
    }
    let wanted = versioned(found);
    if wanted.is_empty() {
        return Some(
            "the plan lists no mockup that names a version, so there is nothing to compare the \
             build with"
                .to_owned(),
        );
    }
    let Some(head) = observed.change.head.as_deref() else {
        return Some(NO_HEAD.to_owned());
    };
    let mut unmet = Vec::new();
    for (mockup, version) in &wanted {
        let Some((listed, record)) = latest(observed, head, mockup, version) else {
            unmet.push(format!(
                "no {CONFORMANCE_TYPE} record says the built page matches {mockup} version \
                 {version} at {head}"
            ));
            continue;
        };
        let repeated = repeated_difference(record);
        let listed: Vec<String> = (objects(record, "differences"))
            .filter_map(|each| match repeated {
                Some(id) => Some(format!(
                    "{} ({REPEATED}): {listed} gives the id {id} to more \
                     than one difference, so no acceptance clears any difference it lists; have \
                     the critic write a new conformance record whose differences have distinct \
                     ids",
                    difference(each)
                )),
                None => unsettled(observed, listed, each),
            })
            .collect();
        let says_match = record.get("verdict").and_then(Value::as_str) == Some("match");
        if !listed.is_empty() {
            unmet.push(format!(
                "the built page differs from {mockup} version {version}: {}",
                listed.join("; ")
            ));
        } else if !says_match && objects(record, "differences").next().is_none() {
            unmet.push(format!(
                "the newest record says the built page differs from {mockup} version {version} \
                 and lists no element; list each one"
            ));
        }
    }
    (!unmet.is_empty()).then(|| unmet.join("; "))
}
