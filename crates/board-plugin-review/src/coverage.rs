//! Whether review reports cover the commits a pull request adds.
//!
//! A report covers each commit its range contains, and by patch id each
//! commit whose patch id it lists when every id it lists is in the range,
//! as after a rebase. A chain of reports linked by `follows` whose last
//! report approves the head covers every range in the chain (decision
//! 210e).

use std::collections::HashSet;

use board_ops::PluginError;
use serde_json::{Map, Value, json};

pub(crate) mod git;

/// How many uncovered commits a refusal names.
pub(crate) const SHOWN: usize = 20;
/// The fewest characters a commit name needs before two names that share
/// a prefix count as one commit.
const SHORT_COMMIT: usize = 7;

/// What coverage reads of a report of a range.
#[derive(Clone, Debug)]
pub(crate) struct Report {
    pub(crate) path: String,
    /// Its verdict does not approve or comment, as `changes` or a verdict
    /// this Board does not know.
    pub(crate) changes: bool,
    /// Its verdict approves.
    pub(crate) approves: bool,
    /// It has a critical or high finding, or one with no severity or a
    /// severity this Board does not know.
    pub(crate) blocking: bool,
    pub(crate) range: String,
    pub(crate) patch_ids: Vec<String>,
    /// The report it continues from.
    pub(crate) follows: Option<String>,
}

/// The report at `path` holding the JSON `body`, if it is a report of a
/// range.
pub(crate) fn report(path: String, body: &str) -> Option<Report> {
    match serde_json::from_str(body).ok()? {
        Value::Object(body) => report_of(path, &body),
        _ => None,
    }
}

fn report_of(path: String, body: &Map<String, Value>) -> Option<Report> {
    let range = body.get("range")?.as_str()?.to_owned();
    let verdict = body.get("verdict").and_then(Value::as_str);
    let strings = |key: &str| -> Vec<String> {
        (body
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten())
        .filter_map(|each| each.as_str().map(str::to_owned))
        .collect()
    };
    Some(Report {
        path,
        changes: !matches!(verdict, Some("approve" | "comment")),
        approves: verdict == Some("approve"),
        blocking: (objects(body, "findings")).any(|finding| {
            !matches!(
                finding.get("severity").and_then(Value::as_str),
                Some("medium" | "low")
            )
        }),
        range,
        patch_ids: strings("patch_ids"),
        follows: body
            .get("follows")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// The reports among `reports` that cover at least one of `commits`, and
/// the commits none covers, oldest first. A report covers when `counts`
/// admits it, or when it is in a chain whose last report approves `head`
/// with no blocking finding.
pub(crate) fn cover(
    repository: &git::Repository<'_>,
    commits: &[String],
    head: &str,
    reports: &[Report],
    counts: impl Fn(&Report) -> bool,
) -> Result<(Vec<String>, Vec<String>), PluginError> {
    let patch_ids = repository.patch_ids(commits)?;
    let all: HashSet<&String> = commits.iter().collect();
    let present: HashSet<&String> = patch_ids.values().collect();
    let mut uncovered: HashSet<String> = commits.iter().cloned().collect();
    let chain = chained(reports, head);
    let mut covering = Vec::new();
    for report in (reports.iter()).filter(|each| chain.contains(each.path.as_str()) || counts(each))
    {
        let listed: HashSet<&String> = report.patch_ids.iter().collect();
        let mut reached = repository.within(&report.range);
        if listed.is_subset(&present) {
            let by_id = (uncovered.iter())
                .filter(|commit| patch_ids.get(*commit).is_some_and(|id| listed.contains(id)));
            reached.extend(by_id.cloned().collect::<Vec<_>>());
        }
        if reached.iter().any(|commit| all.contains(commit)) {
            covering.push(report.path.clone());
        }
        uncovered.retain(|commit| !reached.contains(commit));
    }
    let left = (commits.iter())
        .filter(|commit| uncovered.contains(*commit))
        .cloned()
        .collect();
    Ok((covering, left))
}

/// The paths of every report in a chain linked by `follows` whose last
/// report approves `head` with no blocking finding. A link to a report
/// outside `reports` ends the chain.
fn chained<'a>(reports: &'a [Report], head: &str) -> HashSet<&'a str> {
    let mut chained = HashSet::new();
    let lasts = (reports.iter()).filter(|each| {
        each.approves && !each.blocking && same_commit(reviewed(&each.range).as_ref(), head)
    });
    for last in lasts {
        let mut at = Some(last);
        while let Some(report) = at {
            if !chained.insert(report.path.as_str()) {
                break;
            }
            at = (report.follows.as_deref())
                .and_then(|follows| reports.iter().find(|each| each.path == follows));
        }
    }
    chained
}

/// The head commit of `range`, as `reviewed_head` reads a report's.
fn reviewed(range: &str) -> Option<Value> {
    let mut body = Map::new();
    body.insert("range".to_owned(), json!(range));
    reviewed_head(&body)
}

/// Whether `one`, a commit name, and `other` name the same commit: both
/// at least `SHORT_COMMIT` characters long, one a prefix of the other.
fn same_commit(one: Option<&Value>, other: &str) -> bool {
    let Some(one) = one.and_then(Value::as_str) else {
        return false;
    };
    if one.chars().count().min(other.chars().count()) < SHORT_COMMIT {
        return false;
    }
    one.starts_with(other) || other.starts_with(one)
}

/// The objects of the list at `key`.
fn objects<'a>(
    body: &'a Map<String, Value>,
    key: &str,
) -> impl Iterator<Item = &'a Map<String, Value>> {
    (body
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten())
    .filter_map(Value::as_object)
}

/// The head commit a report covers: the right side of its `base..head` range.
fn reviewed_head(report: &Map<String, Value>) -> Option<Value> {
    let covered = report.get("range")?.as_str()?;
    let (_, head) = covered.rsplit_once("..")?;
    Some(Value::from(head.trim_start_matches('.')))
}

#[cfg(test)]
mod tests;
