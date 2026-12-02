//! The files each rule's `applies_to` reaches, read from the references the
//! index keeps for it, and through `refs` for a rule it keeps none for.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use board_model::{Board, LogicalPath, ObjectId, Source};
use board_ops::{Absent, Host, PluginError, RefsError, kept_reached, literal};
use serde_json::Value;

use crate::index;
use crate::logical;

/// For each of `controls`, the display path of each entry its `applies_to`
/// reaches, every link replaced by its target. One query of the index
/// answers each control whose references the index keeps, one `refs` call
/// answers the rest, and no controls ask nothing.
pub(crate) fn referenced(
    host: &dyn Host,
    controls: &[&str],
) -> Result<BTreeMap<String, BTreeSet<LogicalPath>>, PluginError> {
    if controls.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut found = kept(host, controls)?;
    let missing: Vec<&str> = (controls.iter())
        .filter(|control| !found.contains_key(**control))
        .copied()
        .collect();
    found.extend(through_refs(host, &missing)?);
    Ok(found)
}

/// The files each of `controls` reaches, read from the `resolutions` row
/// the index keeps for the entry that holds it, decoded as `refs` decodes
/// it. A control is left out when the index keeps no row for it, when two
/// entries share its path, when this run decided it afresh, or when its row
/// does not decode, so that `refs` answers it.
fn kept(
    host: &dyn Host,
    controls: &[&str],
) -> Result<BTreeMap<String, BTreeSet<LogicalPath>>, PluginError> {
    let listed: Vec<String> = controls.iter().map(|control| literal(control)).collect();
    // A row of `fresh` was decided this run and kept nowhere, so a row of
    // `resolutions` under the same path would be out of date.
    let sql = format!(
        "SELECT h.logical, h.source, o.repository, s.reached FROM held h \
         JOIN temp.reached k ON k.source = h.source \
         JOIN resolutions s ON s.key = k.key AND s.path = h.path \
         JOIN sources o ON o.source = h.source \
         WHERE h.logical IN ({}) \
         AND NOT EXISTS (SELECT 1 FROM fresh f WHERE f.logical = h.logical)",
        listed.join(", ")
    );
    let mut rows: BTreeMap<String, Vec<Option<BTreeSet<LogicalPath>>>> = BTreeMap::new();
    for row in index::rows(host, &sql)?.rows {
        let [Value::String(control), source, repository, reached] = &row[..] else {
            continue;
        };
        (rows.entry(control.clone()).or_default()).push(decoded(source, repository, reached));
    }
    Ok((rows.into_iter())
        .filter_map(|(control, mut each)| match (each.pop(), each.is_empty()) {
            (Some(Some(reached)), true) => Some((control, reached)),
            _ => None,
        })
        .collect())
}

/// The files a `resolutions` row's `reached` names, for the source and
/// repository the row was decided in, or `None` when it does not decode.
fn decoded(source: &Value, repository: &Value, reached: &Value) -> Option<BTreeSet<LogicalPath>> {
    let own = Board {
        repository: PathBuf::from(repository.as_str()?),
        source: match source.as_str()? {
            "worktree" => Source::WorkingTree,
            commit => Source::Commit(ObjectId::from_hex(commit)?),
        },
    };
    let reached = kept_reached(reached.as_str()?, &own)?;
    Some(
        (reached.into_iter())
            .filter(|reached| reached.pointer.starts_with("/applies_to/"))
            .filter_map(|reached| {
                let location = reached.location?;
                Some(location.display_path().unwrap_or(reached.target))
            })
            .collect(),
    )
}

/// The files each of `controls` reaches, answered by one `refs` call.
fn through_refs(
    host: &dyn Host,
    controls: &[&str],
) -> Result<BTreeMap<String, BTreeSet<LogicalPath>>, PluginError> {
    if controls.is_empty() {
        return Ok(BTreeMap::new());
    }
    let paths = (controls.iter())
        .map(|control| logical(control))
        .collect::<Result<Vec<LogicalPath>, PluginError>>()?;
    let refused = |error: &RefsError| PluginError::board_refused("rules", "refs", &error.refusal());
    let answers = host
        .refs(&paths, Absent::Refuse, &[])
        .map_err(|e| refused(&e))?;
    let mut found = BTreeMap::new();
    for (control, answer) in controls.iter().zip(answers) {
        let report = answer.map_err(|e| refused(&e))?;
        let reached = (report.from.iter())
            .filter(|outgoing| outgoing.pointer.starts_with("/applies_to/"))
            .filter_map(|outgoing| {
                let location = outgoing.location.as_ref()?;
                Some(
                    location
                        .display_path()
                        .unwrap_or_else(|| outgoing.target.clone()),
                )
            })
            .collect();
        found.insert((*control).to_owned(), reached);
    }
    Ok(found)
}
