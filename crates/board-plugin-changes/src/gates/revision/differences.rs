//! What a later revision of a plan changes of an earlier one: the parts an
//! owner approval covers, the routine parts, and the added paths that are
//! not test, doc or CHANGELOG paths.

use std::collections::BTreeMap;

use serde_json::Value;

use super::listed;
use crate::amend::kind::lapsing;
use crate::gates::{HEADING, Revision, sections};

/// The sections whose text an approval covers, by heading in lower case,
/// with the heading as a reader writes it.
const SUBSTANCE: [(&str, &str); 5] = [
    ("outcome", "Outcome"),
    ("out of scope", "Out of scope"),
    ("ux", "UX"),
    ("data", "Data"),
    (GATE_CHANGES, "Gate changes"),
];
/// The key of the section that says how the change tightens or loosens a
/// gate, which a later phase still judges.
const GATE_CHANGES: &str = "gate changes";
/// The typed answers an approval covers. A plan that leaves `gates` out
/// answers none, so the two compare equal.
const ANSWERS: [&str; 4] = ["ux", "data", "lifecycle", "gates"];
/// The plan record's fields that change routinely.
const ROUTINE: [&str; 5] = ["paths", "owed", "uses", "considered", "lifecycle"];

/// What a revision changes of an earlier one.
pub(super) struct Differences {
    /// The parts an approval covers, each as a detail names it.
    pub(super) substance: Vec<String>,
    /// The routine parts, each as a detail names it.
    pub(super) routine: Vec<String>,
    /// The paths it adds that are not test, doc or CHANGELOG paths.
    pub(super) paths: Vec<String>,
    /// Whether it changes the `gates` answer or the Gate changes section.
    pub(super) gated: bool,
}

/// What `current` changes of `earlier`, with the added paths judged as
/// paths of the repository mounted at `mount`.
pub(super) fn differences(mount: &str, earlier: &Revision, current: &Revision) -> Differences {
    let (was, now) = (
        earlier.text.as_deref().unwrap_or_default(),
        current.text.as_deref().unwrap_or_default(),
    );
    let (was_found, now_found) = (sections(was), sections(now));
    let section = |found: &BTreeMap<String, String>, key: &str| {
        collapsed(found.get(key).map_or("", String::as_str))
    };
    let differs = |key: &str| section(&was_found, key) != section(&now_found, key);
    let mut substance: Vec<String> = (SUBSTANCE.iter())
        .filter(|(key, _)| differs(key))
        .map(|(_, heading)| format!("its {heading} section"))
        .collect();
    let answer = |revision: &Revision, key: &str| {
        (revision.record.get("answers"))
            .and_then(|answers| answers.get(key))
            .cloned()
            .unwrap_or_else(|| match key {
                "gates" => Value::from("none"),
                _ => Value::Null,
            })
    };
    substance.extend(
        (ANSWERS.iter())
            .filter(|key| answer(earlier, key) != answer(current, key))
            .map(|key| format!("its `{key}` answer")),
    );
    let gated = differs(GATE_CHANGES) || answer(earlier, "gates") != answer(current, "gates");
    let field = |revision: &Revision, key: &str| match revision.record.get(key) {
        None | Some(Value::Null) => Value::Array(Vec::new()),
        Some(value) => value.clone(),
    };
    let paths = added_paths(mount, earlier, current);
    if !paths.is_empty() {
        let (which, verb) = if paths.len() == 1 {
            ("path", "is")
        } else {
            ("paths", "are")
        };
        substance.push(format!(
            "its `paths`, adding {}, which {verb} not a test, doc or CHANGELOG {which}",
            listed(&paths)
        ));
    }
    let mut routine: Vec<String> = (ROUTINE.iter())
        .filter(|key| field(earlier, key) != field(current, key))
        .map(|key| format!("its `{key}`"))
        .collect();
    routine.extend(routine_sections(was, now));
    Differences {
        substance,
        routine,
        paths,
        gated,
    }
}

/// The paths `current` lists and `earlier` does not, in `current`'s order,
/// that are not test, doc or CHANGELOG paths of the repository mounted at
/// `mount`.
fn added_paths(mount: &str, earlier: &Revision, current: &Revision) -> Vec<String> {
    let listed = |revision: &Revision| -> Vec<String> {
        (revision.record.get("paths").and_then(Value::as_array))
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    };
    let was = listed(earlier);
    let now = listed(current);
    let added = (now.iter())
        .filter(|path| !was.contains(path))
        .map(String::as_str);
    (lapsing(mount, added).into_iter())
        .map(str::to_owned)
        .collect()
}

/// Each section of `was` or `now`, as `sections` reads them, other than
/// the title and those an approval covers, whose text differs once
/// whitespace is collapsed.
fn routine_sections(was: &str, now: &str) -> Vec<String> {
    let (was_found, now_found) = (sections(was), sections(now));
    let titles = [title(was), title(now)];
    let text = |found: &BTreeMap<String, String>, key: &str| {
        collapsed(found.get(key).map_or("", String::as_str))
    };
    let mut keys: Vec<&String> = now_found.keys().collect();
    keys.extend(was_found.keys().filter(|key| !now_found.contains_key(*key)));
    keys.sort();
    (keys.into_iter())
        .filter(|key| {
            !SUBSTANCE.iter().any(|(each, _)| each == key)
                && !titles.iter().any(|title| title.as_ref() == Some(*key))
                && text(&was_found, key) != text(&now_found, key)
        })
        .map(|key| {
            let mut letters = key.chars();
            let first = letters
                .next()
                .map(|each| each.to_uppercase().collect::<String>());
            format!(
                "its {}{} section",
                first.unwrap_or_default(),
                letters.as_str()
            )
        })
        .collect()
}

/// The plan's title, its first `# ` heading, in lower case as `sections`
/// keys it.
fn title(text: &str) -> Option<String> {
    let line = text.lines().find(|line| line.starts_with("# "))?;
    let heading = HEADING.captures(line)?.get(1)?;
    Some(heading.as_str().to_lowercase())
}

/// `text` with each run of whitespace one space, trimmed.
fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
