//! The checks of the `mockups` kind: the UX section lists each mockup, an
//! owner decision or answer agrees it, the plan names its version, and the review
//! holds a record that the built page matches that version.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::kinds::ANSWER_TYPE;
use super::typed::{binds, meant};
use super::{Observed, owner_gave, pattern, signed_decisions};
use crate::plan::answers::Ux;

/// The record type of a critic's comparison of a build with a design.
pub(crate) const CONFORMANCE_TYPE: &str = "changes/conformance/v1";
/// The id of the option of a question about a difference that accepts the
/// difference as built. Only an answer that chose it clears or accepts one.
pub(crate) const ACCEPT: &str = "accept";

mod conformed;
pub(super) use conformed::built_missing;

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

/// The artifact and version a `/artifacts/<id>/versions/<version>` path
/// names, with nothing after the version.
fn version_record(path: &str) -> Option<(&str, &str)> {
    let (artifact, version) = path.split_once("/versions/")?;
    let id = artifact.strip_prefix("/artifacts/")?;
    let plain = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|each| each.is_ascii_alphanumeric() || "-_".contains(each))
    };
    (plain(id) && plain(version)).then_some((artifact, version))
}

/// Whether the mockup the plan names as `mockup` is the artifact at
/// `artifact`: the same path, or a version of it, or a URL whose last path
/// segment is the artifact's id, as `artifacts/artifact/v1` keeps an
/// artifact at `/artifacts/<the last segment of its url>`.
fn is_artifact(mockup: &str, artifact: &str) -> bool {
    if artifact_of(mockup).unwrap_or(mockup) == artifact {
        return true;
    }
    let Some(rest) = (mockup.strip_prefix("https://")).or_else(|| mockup.strip_prefix("http://"))
    else {
        return false;
    };
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    let id = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    path.contains('/') && artifact.strip_prefix("/artifacts/") == Some(id)
}

/// Each agreement of `mockup` by the owner, read only from typed fields: an
/// attached decision the owner signed whose `decides` names a version of
/// it, or an attached answer the owner gave whose chosen option's `refs`
/// names one, each bound by the signature that covers it. The version an
/// agreement names is the one in that path; no text is read.
fn agreements<'a>(observed: &'a Observed, mockup: &str) -> Vec<Agreement<'a>> {
    let agreed = |by: &'a str, path: &str| {
        let (artifact, version) = version_record(path)?;
        (is_artifact(mockup, artifact) && binds(observed, by, path)).then(|| Agreement {
            by,
            versions: vec![version.to_owned()],
        })
    };
    let mut found = Vec::new();
    for (by, body) in signed_decisions(observed) {
        let decides = body.get("decides").and_then(Value::as_str);
        found.extend(decides.and_then(|path| agreed(by, path)));
    }
    for (by, body) in observed.records.of_type(ANSWER_TYPE) {
        if !owner_gave(observed, by) {
            continue;
        }
        let refs = meant(observed, body).refs;
        found.extend(refs.into_iter().filter_map(|path| agreed(by, path)));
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
            "these mockups have neither an attached plans/decision/v1 the owner signed whose \
             decides names a version of them, nor an attached answer from the owner whose chosen \
             option's refs name one: {}",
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
