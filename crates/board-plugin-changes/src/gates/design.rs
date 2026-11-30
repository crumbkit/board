//! The checks of the `mockups` kind: the UX section lists each mockup, an
//! owner decision or answer agrees it, the plan names its version, and the review
//! holds a record that the built page matches that version.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use super::kinds::{ANSWER_TYPE, QUESTION_TYPE, names_whole, owner_choices};
use super::{
    NO_HEAD, Observed, objects, option_of, owner_gave, pattern, same_commit, signed_decisions,
    strings,
};
use crate::change::{NOT_FOUND, name_in};
use crate::plan::answers::Ux;

/// The record type of a critic's comparison of a build with a design.
pub(crate) const CONFORMANCE_TYPE: &str = "changes/conformance/v1";
/// The id of the option of a question about a difference that accepts the
/// difference as built. Only an answer that chose it clears or accepts one.
pub(crate) const ACCEPT: &str = "accept";

/// How a UX section says it lists no mockups, at its start, without case.
static NO_UI: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^no ui change\b[\s.:,;-]*\w"));
/// A mockup an item of the UX section's Mockups list names: its first URL,
/// or else its first board path in inline code.
static MOCKUP_URL: LazyLock<Regex> = LazyLock::new(|| pattern(r"https?://[^\s)>\]]+"));
static MOCKUP_PATH: LazyLock<Regex> = LazyLock::new(|| pattern(r"`(/[^`\s]+)`"));
static LIST_ITEM: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^\s*(?:[-*+]|\d+[.)])\s+(\S.*)$"));

/// The list items under the `heading` subsection of the UX section, or
/// none when UX holds no such heading.
fn under_ux(found: &BTreeMap<String, String>, heading: &str) -> Vec<String> {
    let named = pattern(&format!(r"(?im)^#{{1,6}}\s+{heading}\s*$"));
    if !named.is_match(found.get("ux").map_or("", String::as_str)) {
        return Vec::new();
    }
    let text = found.get(heading).map_or("", String::as_str);
    (LIST_ITEM.captures_iter(text))
        .filter_map(|captures| Some(captures.get(1)?.as_str().trim().to_owned()))
        .collect()
}

/// The artifact a Mockups item names: its first URL, or else its first
/// board path in inline code.
fn named_in(item: &str) -> Option<String> {
    if let Some(url) = MOCKUP_URL.find(item) {
        return Some(
            url.as_str()
                .trim_end_matches(['.', ',', ';', ':'])
                .to_owned(),
        );
    }
    let path = MOCKUP_PATH.captures(item)?.get(1)?;
    Some(path.as_str().to_owned())
}

pub(crate) fn mockups(found: &BTreeMap<String, String>) -> Vec<String> {
    let mut named = Vec::new();
    for item in under_ux(found, "mockups") {
        if let Some(name) = named_in(&item)
            && !named.contains(&name)
        {
            named.push(name);
        }
    }
    named
}

/// One owner's agreement of a mockup: the record that holds it, and each
/// version it names, none when it names none.
struct Agreement<'a> {
    by: &'a str,
    versions: Vec<String>,
}

/// Each version `text` names anywhere: the last part of a `/versions/<id>`
/// path, or an id holding a digit after the word `version`.
fn versions_in(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for shape in [&*VERSION_PATH, &*VERSION_WORD] {
        for captures in shape.captures_iter(text) {
            if let Some(id) = captures.get(1)
                && !found.iter().any(|each| each == id.as_str())
            {
                found.push(id.as_str().to_owned());
            }
        }
    }
    found
}

/// The version ids that follow `name` in `text`: an id holding a digit
/// after the word `version`, right after the name.
fn versions_after(text: &str, name: &str) -> Vec<String> {
    (text.match_indices(name))
        .filter_map(|(at, _)| {
            let found = AGREED_VERSION.captures(&text[at + name.len()..])?;
            Some(found.get(1)?.as_str().to_owned())
        })
        .collect()
}

static AGREED_VERSION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)^[\s,;:(]*version[ :]+`?([A-Za-z0-9_-]*[0-9][A-Za-z0-9_-]*)`?"));

/// How many mockups `text` names: each distinct URL, and each board path in
/// inline code.
fn named_count(text: &str) -> usize {
    let mut named: BTreeSet<&str> = (MOCKUP_URL.find_iter(text))
        .map(|each| each.as_str().trim_end_matches(['.', ',', ';', ':']))
        .collect();
    named.extend(
        (MOCKUP_PATH.captures_iter(text)).filter_map(|captures| Some(captures.get(1)?.as_str())),
    );
    named.len()
}

/// Each agreement of `mockup` by the owner: an attached decision the owner
/// signed that names it, or its artifact, in its urls, its refs or its
/// words, or an attached answer from the owner whose chosen option names it
/// whole. An agreement that names one mockup names each version its words,
/// urls and refs give anywhere; one that names several names only the
/// versions right after this mockup's own name. Either names the mockup's
/// own version when it is a `/versions/` path the agreement names.
fn agreements<'a>(observed: &'a Observed, mockup: &str) -> Vec<Agreement<'a>> {
    let artifact = artifact_of(mockup);
    let names: Vec<&str> = std::iter::once(mockup).chain(artifact).collect();
    let versions = |text: &str, exact: bool| {
        let mut found = if named_count(text) > 1 {
            (names.iter())
                .flat_map(|name| versions_after(text, name))
                .collect()
        } else {
            versions_in(text)
        };
        if let Some(own) = exact.then(|| version_in(mockup)).flatten()
            && !found.contains(&own)
        {
            found.push(own);
        }
        found
    };
    let mut found = Vec::new();
    for (by, body) in signed_decisions(observed) {
        let listed: BTreeSet<&str> = strings(body, "urls").chain(strings(body, "refs")).collect();
        let words = body
            .get("decision")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if names
            .iter()
            .any(|name| listed.contains(name) || names_whole(words, name))
        {
            let shown: Vec<String> = (listed.iter())
                .filter(|each| each.starts_with("http") || each.starts_with("/artifacts/"))
                .map(|each| format!("`{each}`"))
                .collect();
            let all = format!("{words} {}", shown.join(" "));
            let exact = listed.contains(mockup) || names_whole(words, mockup);
            found.push(Agreement {
                by,
                versions: versions(&all, exact),
            });
        }
    }
    for (by, text) in owner_choices(observed) {
        if names.iter().any(|name| names_whole(text, name)) {
            let versions = versions(text, names_whole(text, mockup));
            found.push(Agreement { by, versions });
        }
    }
    found
}

/// How the owner's agreements stand for each mockup the plan lists: those
/// none agrees, and for a mockup whose version the plan names, the
/// agreements of other versions when none names the plan's or no version,
/// and the agreements that name no version when none names the plan's.
struct Agreed<'a> {
    unagreed: Vec<String>,
    other: Vec<(String, Agreement<'a>, String)>,
    unversioned: Vec<(String, &'a str, String)>,
}

fn agreed<'a>(observed: &'a Observed, found: &BTreeMap<String, String>) -> Agreed<'a> {
    let versions = versioned(found);
    let mut agreed = Agreed {
        unagreed: Vec::new(),
        other: Vec::new(),
        unversioned: Vec::new(),
    };
    for mockup in mockups(found) {
        let all = agreements(observed, &mockup);
        if all.is_empty() {
            agreed.unagreed.push(mockup);
            continue;
        }
        let Some((_, wanted)) = versions.iter().find(|(each, _)| *each == mockup) else {
            continue;
        };
        if all.iter().any(|each| each.versions.contains(wanted)) {
            continue;
        }
        let bare = all
            .iter()
            .find(|each| each.versions.is_empty())
            .map(|each| each.by);
        if let Some(by) = bare {
            (agreed.unversioned).push((mockup, by, wanted.clone()));
        } else if let Some(first) = all.into_iter().next() {
            agreed.other.push((mockup, first, wanted.clone()));
        }
    }
    agreed
}

pub(crate) fn ux_missing(observed: &Observed, found: &BTreeMap<String, String>) -> Option<String> {
    // A plan whose typed answer is mockups lists them, whatever its text says.
    if observed.answers.ux != Some(Ux::Mockups)
        && NO_UI.is_match(found.get("ux").map_or("", String::as_str))
    {
        return None;
    }
    let items = under_ux(found, "mockups");
    if items.is_empty() {
        return Some(if observed.answers.ux == Some(Ux::Mockups) {
            "the plan answers `ux` mockups and its UX section lists none under a ### Mockups \
             heading"
        } else {
            "the UX section neither starts with No UI change and a reason nor lists mockups under \
             a ### Mockups heading"
        }
        .to_owned());
    }
    if let Some(unnamed) = items.iter().find(|item| named_in(item).is_none()) {
        return Some(format!(
            "this item of the Mockups list names no artifact by URL or board path: {unnamed}"
        ));
    }
    let Agreed {
        unagreed, other, ..
    } = agreed(observed, found);
    let mut said = Vec::new();
    if !unagreed.is_empty() {
        said.push(format!(
            "these mockups have neither an attached plans/decision/v1 the owner signed that \
             names them in its urls or refs, nor an attached plans/answer/v1 from the owner whose \
             chosen option, in its attached question, names them: {}",
            unagreed.join(", ")
        ));
    }
    for (mockup, agreement, wanted) in other {
        let version = agreement.versions.join(" or ");
        said.push(format!(
            "the owner agreed {mockup} version {version} in {}, and the plan names version \
             {wanted}; ask the owner to agree version {wanted}",
            agreement.by
        ));
    }
    (!said.is_empty()).then(|| said.join("; "))
}

/// What a passing check of agreed mockups says: for each mockup whose
/// version the plan names that only an agreement naming no version agrees,
/// that the agreement counts for the plan's version.
pub(crate) fn passed(observed: &Observed, found: &BTreeMap<String, String>) -> String {
    let notes: Vec<String> = (agreed(observed, found).unversioned.into_iter())
        .map(|(mockup, by, wanted)| {
            format!(
                "the owner's agreement {by} names no version of {mockup}, so it counts for \
                 version {wanted}, the one the plan names"
            )
        })
        .collect();
    notes.join("; ")
}

/// The artifact a `/artifacts/<id>/versions/<id>` path names a version of,
/// which a decision may name in place of the version.
fn artifact_of(path: &str) -> Option<&str> {
    let (artifact, _) = path.split_once("/versions/")?;
    artifact.starts_with("/artifacts/").then_some(artifact)
}

pub(super) fn neighbours_missing(found: &BTreeMap<String, String>) -> Option<String> {
    if under_ux(found, "mockups").is_empty() || !under_ux(found, "neighbours").is_empty() {
        return None;
    }
    Some(
        "the UX section lists mockups but has no ### Neighbours heading under it with a list: \
         name the open changes and artifacts in the same area, and the components and flows the \
         design reuses"
            .to_owned(),
    )
}

/// The version an item of the Mockups list names: the last part of a
/// `/versions/<id>` path, or the id after the word `version`, which holds a
/// digit so that `version picker` or `version: https://` names none.
static VERSION_PATH: LazyLock<Regex> = LazyLock::new(|| pattern(r"/versions/([A-Za-z0-9_-]+)"));
static VERSION_WORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)\bversion[ :]+`?([A-Za-z0-9_-]*[0-9][A-Za-z0-9_-]*)`?"));

fn version_in(item: &str) -> Option<String> {
    let found = VERSION_PATH
        .captures(item)
        .or_else(|| VERSION_WORD.captures(item))?;
    Some(found.get(1)?.as_str().to_owned())
}

/// Each mockup the plan lists with the version it names.
pub(crate) fn versioned(found: &BTreeMap<String, String>) -> Vec<(String, String)> {
    (under_ux(found, "mockups").iter())
        .filter_map(|item| Some((named_in(item)?, version_in(item)?)))
        .collect()
}

/// An item of the Mockups list that names an artifact and no version of
/// it.
pub(super) fn versions_missing(found: &BTreeMap<String, String>) -> Option<String> {
    let items = under_ux(found, "mockups");
    let bare = items
        .iter()
        .find(|item| named_in(item).is_some() && version_in(item).is_none())?;
    Some(format!(
        "this item of the Mockups list names no version of its artifact: {bare}; add `version \
         <id>` to it, or name a /artifacts/<id>/versions/<id> path"
    ))
}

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

/// Whether the owner has accepted the difference in answering the
/// question it names, so it no longer blocks: an attached plans/answer/v1
/// for it that the owner signed (`gates::owner_gave`) and that chose the
/// question's [`ACCEPT`] option.
fn cleared(observed: &Observed, each: &Map<String, Value>) -> bool {
    let Some(question) = each.get("question").and_then(Value::as_str) else {
        return false;
    };
    (observed.records.of_type(ANSWER_TYPE)).any(|(path, answer)| {
        answer.get("question").and_then(Value::as_str) == Some(question)
            && owner_gave(observed, path)
            && accepts(observed, answer)
    })
}

/// Whether `answer` chose the [`ACCEPT`] option of the question it
/// answers, which Board reads attached or at a path a difference names, and
/// which gives that id to one option only.
fn accepts(observed: &Observed, answer: &Map<String, Value>) -> bool {
    let field = |key| answer.get(key).and_then(Value::as_str);
    let (Some(question), Some(ACCEPT)) = (field("question"), field("choice")) else {
        return false;
    };
    (observed.accepted.get(question))
        .or_else(|| observed.records.get(question))
        .filter(|(kind, _)| kind == QUESTION_TYPE)
        .is_some_and(|(_, asked)| option_of(asked, ACCEPT).is_some())
}

/// Why the answer a difference names as `accepted` does not settle it: the
/// code, and what it means. An acceptance settles a difference when Board
/// reads a `plans/answer/v1` at the path, attached or not, that the owner
/// gave as the question route counts one, under the change's own folder or
/// under the project of the change's repository, `/projects/<repo>/`, to a
/// `plans/question/v1` whose `blocks` names the change.
fn unaccepted(observed: &Observed, path: &str) -> Option<(&'static str, String)> {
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
    if kind != ANSWER_TYPE {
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
        .filter(|(kind, _)| kind == QUESTION_TYPE)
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
    None
}

/// What a difference leaves unsettled: none when the owner answered its
/// question or accepted it, and otherwise how it reads.
fn unsettled(observed: &Observed, each: &Map<String, Value>) -> Option<String> {
    if cleared(observed, each) {
        return None;
    }
    let Some(path) = each.get("accepted").and_then(Value::as_str) else {
        return Some(difference(each));
    };
    let (code, why) = unaccepted(observed, path)?;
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

/// The record that decides a mockup version: the newest at the head, by
/// its `at`, and by its path when two share one.
fn latest<'a>(
    observed: &'a Observed,
    head: &str,
    mockup: &str,
    version: &str,
) -> Option<&'a Map<String, Value>> {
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
        .map(|(_, body)| body)
}

/// Each mockup the plan lists lacks a version, or lacks a newest record at
/// the head that says the build matches it. A difference the owner answered
/// in a plans/answer/v1, or accepted in the answer its `accepted` names,
/// does not count. The detail lists every difference left.
pub(super) fn built_missing(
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
        let Some(record) = latest(observed, head, mockup, version) else {
            unmet.push(format!(
                "no {CONFORMANCE_TYPE} record says the built page matches {mockup} version \
                 {version} at {head}"
            ));
            continue;
        };
        let listed: Vec<String> = (objects(record, "differences"))
            .filter_map(|each| unsettled(observed, each))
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
