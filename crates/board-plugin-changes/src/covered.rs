//! Whether review reports cover every commit a change adds, which the land
//! gate's `covered` check and the review plugin's `covered` capability both
//! decide here.
//!
//! A report covers each commit its range contains, and by patch id each
//! commit whose patch id it lists when every id it lists is in the range,
//! as after a rebase. A chain of reports linked by `follows` whose last
//! report approves the head covers every range in the chain (decision
//! 210e). For a change, a commit no report covers still counts when the
//! review gate's `unchanged_by` rule accepts it: it edits only paths a
//! record-paths rule lists or the change's Markdown lifecycle doc, it
//! cleanly merges the branch the mount follows, or a counted
//! `changes/fix/v1` names it on the first-parent chain after the head of
//! the report it answers, before any report at or after that head with a
//! critical, high or medium finding.

use std::collections::{BTreeSet, HashSet};

use board_ops::{Host, PluginError};
use serde_json::{Map, Value, json};

use crate::change::{attached, read, referenced};
use crate::diff::{Mounted, Step, accepted, after, mounted};
use crate::flow::{self, Kind as CheckKind};
use crate::gates::remedy::{fill, values};
use crate::gates::{Observed, REPORT_TYPE, objects, reviewed_head, same_commit};
use crate::phases::{allowed, fixes, lifecycle_doc};
use crate::records::Kind;
use crate::rules::current;

pub mod git;

/// The code every refusal of the land gate's own reading takes, which the
/// gate gives only as a missing check's reason.
const UNREAD: &str = "changes::covered::unread";
/// The codes the land gate's reading of a clone takes.
static CODES: git::Codes = git::Codes {
    failed: UNREAD,
    unknown: UNREAD,
    unrelated: UNREAD,
    mount: UNREAD,
};

/// How many uncovered commits a detail or a refusal names.
pub const SHOWN: usize = 20;
/// The rule whose paths a commit may edit with no report of its own, when
/// no review check of the change's flow names one in `unchanged_by`.
const RECORD_PATHS: &str = "/rules/{repo}/record-paths";

/// What coverage reads of a report of a range.
#[derive(Clone, Debug)]
pub struct Report {
    pub path: String,
    /// Its verdict does not approve or comment, as `changes` or a verdict
    /// this Board does not know.
    pub changes: bool,
    /// Its verdict approves.
    pub approves: bool,
    /// It has a critical or high finding, or one with no severity or a
    /// severity this Board does not know.
    pub blocking: bool,
    pub range: String,
    pub patch_ids: Vec<String>,
    /// The report it continues from.
    pub follows: Option<String>,
}

/// The report at `path` holding the JSON `body`, if it is a report of a
/// range.
pub fn report(path: String, body: &str) -> Option<Report> {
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
pub fn cover(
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

/// A commit no report covers that the review gate's rule accepts, and
/// what accepts it: the fix record that names it, or the rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowed {
    pub commit: String,
    pub by: String,
}

/// What coverage found for a change: the commits from the merge base of
/// its head and the branch its mount follows to the head, the reports that
/// cover at least one, the commits the review gate's rule accepts without
/// a report, the commits left uncovered, and why each fix record that
/// names an uncovered commit does not count.
#[derive(Clone, Debug)]
pub struct Coverage {
    pub head: String,
    pub merge_base: String,
    pub commits: Vec<String>,
    pub reports: Vec<String>,
    pub allowed: Vec<Allowed>,
    pub uncovered: Vec<String>,
    pub open: Vec<String>,
}

impl Coverage {
    /// The range a review of the uncovered commits reads: from the commit
    /// before the first of them to the head.
    #[must_use]
    pub fn range(&self) -> Option<String> {
        let first = self.uncovered.first()?;
        let at = self.commits.iter().position(|each| each == first)?;
        let from = at
            .checked_sub(1)
            .map_or(&self.merge_base, |before| &self.commits[before]);
        Some(format!("{from}..{}", self.head))
    }
}

/// Whether reports cover each commit of the change `found` reads, for its
/// `covered` checks, or why its commits cannot be read.
pub(crate) fn observe(
    host: &dyn Host,
    found: &Observed,
) -> Result<Result<Coverage, String>, PluginError> {
    let rules = rules_of(found, found.flow.as_ref());
    let covered = of_observed(host, found, &rules, (None, None), &CODES)?;
    Ok(covered.map_err(|error| error.message))
}

/// The rules whose paths a commit may edit with no report of its own: those
/// the `unchanged_by` of each review check of `flow` names, filled for
/// `found`, so the land gate and the review gate apply one rule.
fn rules_of(found: &Observed, flow: Option<&flow::Flow>) -> Vec<String> {
    let filled = values(found);
    let mut rules: Vec<String> = (flow.iter())
        .flat_map(|flow| &flow.phases)
        .flat_map(|phase| &phase.checks)
        .filter(|each| each.kind.known() == Some(&CheckKind::Records))
        .filter(|each| each.record_type.as_deref() == Some(REPORT_TYPE))
        .filter_map(|each| each.conditions.as_ref()?.unchanged_by.as_ref())
        .flatten()
        .map(|rule| current(&fill(rule, &filled)))
        .collect();
    rules.dedup();
    if rules.is_empty() {
        rules.push(current(&fill(RECORD_PATHS, &filled)));
    }
    rules
}

/// Whether reports the change at `path` attaches cover each commit from the
/// merge base of `head`, or its head, and `base`, or the branch its mount
/// follows, to that head, as the land gate decides it; or why its commits
/// cannot be read, refusing with `codes`.
pub fn of_change(
    host: &dyn Host,
    path: &str,
    base: Option<&str>,
    head: Option<&str>,
    codes: &'static git::Codes,
) -> Result<Result<Coverage, PluginError>, PluginError> {
    let (change, _) = read(host, path)?;
    let flow = flow::of_change(host, path, &change)?;
    let cited = attached(host, path)?;
    let records = referenced(host, &cited)?;
    let mut found = Observed::new(path, change, Kind::Build, records);
    found.cited = cited;
    let rules = rules_of(&found, flow.as_ref());
    of_observed(host, &found, &rules, (base, head), codes)
}

/// [`of_change`] for the change `found` reads, with the rules `rules`.
/// The base and the head are those given, each the change's when left out.
fn of_observed(
    host: &dyn Host,
    found: &Observed,
    rules: &[String],
    (base, head): (Option<&str>, Option<&str>),
    codes: &'static git::Codes,
) -> Result<Result<Coverage, PluginError>, PluginError> {
    let Some(head) = head.or(found.change.head.as_deref()) else {
        return Ok(Err(unread(
            codes.mount,
            "the change records no head commit; attach one with --head".to_owned(),
        )));
    };
    let at = match mounted(host, &found.change.mount)? {
        Ok(at) => at,
        Err(why) => return Ok(Err(unread(codes.mount, why))),
    };
    let repository = git::at(host, &at.repository, codes);
    let walked = (|| {
        let head = repository.commit(head)?;
        let base = repository.commit(base.unwrap_or(&at.follow))?;
        let merge_base = repository.merge_base(&base, &head)?;
        let commits = repository.commits(&merge_base, &head)?;
        let mut seen = HashSet::new();
        let reports: Vec<Report> = (found.records.of_type(REPORT_TYPE))
            .filter(|(path, _)| seen.insert(*path))
            .filter_map(|(path, body)| report_of(path.to_owned(), body))
            .collect();
        let counted = |report: &Report| !report.changes && !report.blocking;
        let (reports, uncovered) = cover(&repository, &commits, &head, &reports, counted)?;
        Ok((head, merge_base, commits, reports, uncovered))
    })();
    let (head, merge_base, commits, reports, uncovered) = match walked {
        Ok(walked) => walked,
        Err(error) => return Ok(Err(error)),
    };
    let mut coverage = Coverage {
        head,
        merge_base,
        commits,
        reports,
        allowed: Vec::new(),
        uncovered: Vec::new(),
        open: Vec::new(),
    };
    if !uncovered.is_empty() {
        accept(host, found, rules, &at, uncovered, &mut coverage)?;
    }
    Ok(Ok(coverage))
}

/// Sorts each of `uncovered` into `coverage`: allowed when the review
/// gate's rule accepts it, and uncovered otherwise, with why each fix
/// record that answers an attached report does not count.
fn accept(
    host: &dyn Host,
    found: &Observed,
    rules: &[String],
    at: &Mounted,
    uncovered: Vec<String>,
    coverage: &mut Coverage,
) -> Result<(), PluginError> {
    // Only a report that counts on its own takes a fix round, as in the
    // review gate.
    let heads: BTreeSet<String> = (found.records.of_type(REPORT_TYPE))
        .filter(|(path, body)| {
            report_of((*path).to_owned(), body).is_some_and(|each| !each.changes && !each.blocking)
        })
        .filter_map(|(_, body)| Some(reviewed_head(body)?.as_str()?.to_owned()))
        .collect();
    let rechecked: Vec<String> = (found.records.of_type(REPORT_TYPE))
        .filter(|(_, body)| needs_recheck(body))
        .filter_map(|(_, body)| Some(reviewed_head(body)?.as_str()?.to_owned()))
        .collect();
    let mut fixed: Vec<(String, String)> = Vec::new();
    for head in &heads {
        let (counted, mut refused) = fixes(found, &[REPORT_TYPE], head);
        let reach = reach(host, at, head, &coverage.head, &rechecked);
        for (path, named) in counted {
            if reach.iter().any(|each| is(&named, each)) {
                fixed.push((path, named));
            } else if uncovered.iter().any(|each| is(&named, each)) {
                refused.push(format!(
                    "{path} names {named}, which is not after {head} on the first-parent chain \
                     before a report at or after {head} with a critical, high or medium finding"
                ));
            }
        }
        for why in refused {
            if !coverage.open.contains(&why) {
                coverage.open.push(why);
            }
        }
    }
    let commits: Vec<String> = fixed.iter().map(|(_, commit)| commit.clone()).collect();
    let doc = lifecycle_doc(host, &found.path)?;
    for commit in uncovered {
        let Ok(steps) = after(host, at, &format!("{commit}^"), &commit) else {
            coverage.uncovered.push(commit);
            continue;
        };
        let (files, _) = allowed(host, rules, &found.change.mount, &steps)?;
        if accepted(&steps, &files, doc.as_deref(), &commits, &at.mount).is_err() {
            coverage.uncovered.push(commit);
            continue;
        }
        let fix = (fixed.iter())
            .find(|(_, named)| is(named, &commit))
            .map(|(path, _)| path.clone());
        let by = fix.unwrap_or_else(|| match steps.first() {
            Some(Step::Merge { .. }) => format!("a clean merge of {}", at.follow),
            _ => "edits only record paths or the Markdown lifecycle doc".to_owned(),
        });
        coverage.allowed.push(Allowed { commit, by });
    }
    Ok(())
}

/// The commits a fix round of the report at `from` can reach: the
/// first-parent chain after `from` to `head`, oldest first, up to the first
/// commit that a report in `rechecked` reviews. That report found something
/// a fix needs reviewed again, so the round ends there; a report in
/// `rechecked` at `from` itself, such as a second reviewer's of the same
/// head, ends it before it starts. A `from` that is not on the chain, as
/// after a rebase, reaches nothing.
fn reach(
    host: &dyn Host,
    at: &Mounted,
    from: &str,
    head: &str,
    rechecked: &[String],
) -> Vec<String> {
    if rechecked.iter().any(|each| is(each, from)) {
        return Vec::new();
    }
    let steps = after(host, at, from, head).unwrap_or_default();
    let chain = steps.into_iter().map(|step| match step {
        Step::Edit { commit, .. } | Step::Merge { commit, .. } => commit,
    });
    chain
        .take_while(|commit| !rechecked.iter().any(|each| is(each, commit)))
        .collect()
}

/// Whether a report needs its fix range reviewed again: it has a finding
/// that is not low, as decision 4230 asks of a medium one.
fn needs_recheck(body: &Map<String, Value>) -> bool {
    objects(body, "findings")
        .any(|finding| finding.get("severity").and_then(Value::as_str) != Some("low"))
}

/// Whether the commit names `one` and `other`, either abbreviated, are one.
fn is(one: &str, other: &str) -> bool {
    same_commit(Some(&Value::from(one)), other)
}

/// Why a change's commits cannot be read, as a refusal with `code`.
fn unread(code: &str, why: String) -> PluginError {
    PluginError {
        code: code.to_owned(),
        message: why,
        fields: Map::new(),
        hint: None,
    }
}

#[cfg(test)]
mod tests;
