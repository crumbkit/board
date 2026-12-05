//! What a change's gate reads beyond the change: `observe` fills the
//! gate's input with what the checks of its phase need, by their kinds.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::signed_rounds::SignedRounds;
use board_ops::{Host, PluginError};
use board_plugin::shape::Record;
use serde_json::Value;

use crate::approve::approval;
use crate::board::{self, get_text};
use crate::change::{
    NOT_FOUND, Referenced, attached, current, kind_of, listed, plan_at, pull_of, referenced,
    referenced_in_walk, revisions, whole_record_at,
};
use crate::diff::{Step, accepted, after, edited, mounted, outside};
use crate::flow::{self, Kind as CheckKind, of_change};
use crate::gates::design::CONFORMANCE_TYPE;
use crate::gates::kinds::named_rules;
use crate::gates::remedy::{fill, unfilled, values};
use crate::gates::revision::carried::carried;
use crate::gates::revision::signed;
use crate::gates::{Observed, Read, objects, reads, reviewed_head, same_commit};
use crate::lifecycle::LifecycleRecord;
use crate::records::{ChangeRecord, FixRecord, Kind, PlanRecord};
use crate::repo::check_suite;
use crate::round::{self, Rounds};
use crate::rules::{
    Found, current as current_rule, either_place, held_at, listed_by, names, obligations_in,
    on_plan,
};
use crate::signed_rounds;

use super::plan_file;

/// What the change's gate reads: its flow, and what the checks of its
/// phase need, by their kinds (`gates::reads`).
pub(crate) fn observe(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
) -> Result<Observed, PluginError> {
    let flow = of_change(host, path, change)?;
    observe_in(host, path, change, flow)
}

/// What a caller already read of a change that follows a flow, which
/// [`observe_known`] takes in place of reading it again.
///
/// The change is observed as a build whatever its kind, a prototype
/// included. That is sound only because its one caller, `owed::owing`,
/// judges the change through `interpret`, which never reads the observed
/// kind; `gate` does, so a caller that gates must not pass a `Known`.
pub(crate) struct Known {
    /// The plan record at the change's `plan`, or none when Board reads no
    /// plan record there.
    pub(crate) plan: Option<PlanRecord>,
    /// The board's root, as [`board_root`] gives it, or none when no check
    /// names `{board}`.
    pub(crate) board: Option<String>,
    /// The records attached to the change, when its checks read them.
    pub(crate) cited: Vec<String>,
    /// What Board reads of each of `cited`.
    pub(crate) records: Referenced,
    /// Whether the signed rounds of the board that holds the change are
    /// on, as the caller read it; none to read it here.
    pub(crate) signed_rounds: Option<SignedRounds>,
}

/// The board's root, or none when Board names none. It costs a `refs`
/// call that decides the whole board.
pub(crate) fn board_root(host: &dyn Host) -> Result<Option<String>, PluginError> {
    Ok(board::resolve(host, "/")?
        .map(|report| report.location.board.repository.display().to_string()))
}

/// What the gate of the change's phase in `flow` reads.
pub(crate) fn observe_in(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
    flow: Option<flow::Flow>,
) -> Result<Observed, PluginError> {
    observe_known(host, path, change, flow, None)
}

/// [`observe_in`], with what `known` holds in place of reading it.
pub(crate) fn observe_known(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
    flow: Option<flow::Flow>,
    known: Option<Known>,
) -> Result<Observed, PluginError> {
    let mut wanted = reads(
        (flow.as_ref())
            .and_then(|flow| flow.phase(&change.phase))
            .map_or(&[], |phase| phase.checks.as_slice()),
    );
    // The owner-approval checks of earlier phases that the gate carries. A
    // caller that passes `known` judges through `interpret`, never `gate`.
    if known.is_none() {
        wanted.extend(reads(&carried(flow.as_ref(), &change.phase)));
    }
    // In a sending effect the gate may hold the signed-approval check,
    // whatever the flow declares, so it reads what that check needs.
    if known.is_none() && host.signed_rounds_file().sending.is_some() {
        wanted.extend(reads(std::slice::from_ref(signed::check())));
    }
    // The setting judges the root's identity taken when the host was made,
    // before any record was read, so the check after the gates' reads sees
    // a folder that took the root path's place in between.
    let reading = match known.as_ref().and_then(|known| known.signed_rounds.clone()) {
        Some(reading) => Some(reading),
        None if wanted.contains(&Read::Covered) => Some(signed_rounds::reading(host, path)?),
        None => None,
    };
    let mut found = match known {
        Some(known) => given(host, path, change, flow, &wanted, known)?,
        None => unknown(host, path, change, flow, &wanted)?,
    };
    let mut on_planned = None;
    if wanted.contains(&Read::Suite) {
        found.suite = if change.v1 {
            check_suite(host, &change.mount)?
        } else {
            change.suite.clone()
        };
    }
    if wanted.contains(&Read::Diff) {
        reviewed(host, &mut found)?;
    }
    if wanted.contains(&Read::Pull) {
        let newest = change.pulls().last().map_or("", String::as_str);
        found.pull_read = pull_of(host, newest)?.is_some();
    }
    if wanted.contains(&Read::Obligations) {
        found.obligations = obligations(host, &found, &mut on_planned)?;
    }
    if wanted.contains(&Read::Controlled) {
        let filled = values(&found);
        let named: Vec<String> = (found.checks().iter())
            .flat_map(|each| named_rules(each, &filled))
            .collect();
        for rule in named {
            let listed = listed_by(host, &rule, &found.change.mount, &found.edited)?;
            found.controlled.insert(rule, listed);
        }
    }
    if wanted.contains(&Read::Tickets) {
        let tickets = change.tickets.clone().unwrap_or_default();
        found.ticket_types = (referenced(host, &tickets)?.records.into_iter())
            .map(|(_, (kind, _))| kind)
            .collect();
    }
    if wanted.contains(&Read::Exists) {
        let filled = values(&found);
        let paths: Vec<String> = (found.checks().iter())
            .filter(|each| each.kind.known() == Some(&CheckKind::Exists))
            .filter_map(|each| each.path.as_deref())
            .filter(|template| unfilled(template, &filled).is_empty())
            .map(|template| fill(template, &filled))
            .collect();
        for path in paths {
            let held = board::resolve(host, &path)?.is_some();
            found.existing.insert(path, held);
        }
    }
    if wanted.contains(&Read::Absent) {
        records_held(host, &mut found)?;
    }
    if wanted.contains(&Read::PlannedRules) {
        planned_rules(host, &mut found, &mut on_planned)?;
    }
    if wanted.contains(&Read::Approval) {
        found.revisions = revisions(host, path)
            .map_err(|refusal| format!("{} {}", refusal.code.as_str(), refusal.message));
        found.approval = approval(host, &found)?;
    }
    if wanted.contains(&Read::AfterReview) {
        let checks = found.checks();
        found.after_review = after_review(host, &found, checks)?;
    }
    if wanted.contains(&Read::Accepted) {
        found.accepted = accepted_answers(host, &found.records)?;
    }
    if let Some(reading) = reading.filter(|_| wanted.contains(&Read::Covered)) {
        covered(host, &mut found, reading)?;
    }
    if wanted.contains(&Read::ReviewCovered) {
        found.review_covered = Some(crate::covered::observe(host, &found)?);
    }
    Ok(found)
}

/// Adds to `found` the answers and decisions the owner signed: those an
/// approved round in the personal board names with their current content,
/// or why Board could not read the rounds. On a board whose signed rounds
/// `reading` says are off, the labelled answers and decisions count too
/// (`signed_rounds::apply`). It refuses when the board's root changed since
/// `reading` opened it (`signed_rounds::confirm`). A signed `changes.approve`
/// covers no answer here: its statement shows none of the typed fields of
/// the answer it followed, so it counts only as the owner's approval of the
/// revision it names (`gates::revision::approvals`).
fn covered(
    host: &dyn Host,
    found: &mut Observed,
    reading: SignedRounds,
) -> Result<(), PluginError> {
    let root = match (host.board_root(), &found.board) {
        (None, Some(root)) => round::root_of(std::path::Path::new(root)),
        _ => round::host_root(host)?,
    };
    match Rounds::read(host) {
        Ok(rounds) => {
            let covered = round::signed(host, &root, &found.records, &found.accepted, &rounds);
            found.covered = covered.paths;
            found.bound = covered.bound;
            if !covered.skipped.is_empty() {
                found.covered_unread = Some(covered.skipped.join("; "));
            }
        }
        Err(why) => found.covered_unread = Some(why),
    }
    signed_rounds::confirm(host, &found.path, &reading)?;
    found.rounds_ask_nothing = signed_rounds::rounds_ask_nothing(host, &found.path, &reading)?;
    signed_rounds::apply(found, reading);
    Ok(())
}

/// What Board reads at each path a difference of a conformance record in
/// `records` names as `accepted`, and at each question those answers name.
fn accepted_answers(host: &dyn Host, records: &Referenced) -> Result<Referenced, PluginError> {
    let mut found = referenced_in_walk(host, &accepted_paths(records))?;
    let questions: Vec<String> = (found.records.iter())
        .filter_map(|(_, (_, body))| body.get("question").and_then(Value::as_str))
        .filter(|question| found.get(question).is_none())
        .map(str::to_owned)
        .collect();
    let asked = referenced_in_walk(host, &questions)?;
    found.records.extend(asked.records);
    found.unreadable.extend(asked.unreadable);
    found.unreadable_types.extend(asked.unreadable_types);
    Ok(found)
}

/// Each path a difference of a conformance record in `records` names as
/// `accepted`, once, in order.
fn accepted_paths(records: &Referenced) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for (_, body) in records.of_type(CONFORMANCE_TYPE) {
        for each in objects(body, "differences") {
            if let Some(path) = each.get("accepted").and_then(Value::as_str)
                && !paths.iter().any(|seen| seen == path)
            {
                paths.push(path.to_owned());
            }
        }
    }
    paths
}

/// What the change's gate reads of the change, its attached records, the
/// board's root and, when the checks read the plan, the plan.
fn unknown(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
    flow: Option<flow::Flow>,
    wanted: &BTreeSet<Read>,
) -> Result<Observed, PluginError> {
    let cited = if wanted.contains(&Read::References) {
        attached(host, path)?
    } else {
        Vec::new()
    };
    let records = referenced(host, &cited)?;
    let mut found = Observed::new(path, change.clone(), kind_of(host, path)?, records);
    found.flow = flow;
    found.cited = cited;
    found.board = board_root(host)?;
    if wanted.contains(&Read::Plan) {
        found.plan_file = plan_file(host, change)?;
        found.plan = match &found.plan_file {
            Some(file) => get_text(host, file)?,
            None => None,
        };
        let named = (change.plan.as_deref().map(|plan| plan_at(host, plan))).transpose()?;
        if let Some((record, _)) = named.flatten() {
            found.answers = record.answers.unwrap_or_default();
            found.uses = record.uses;
        }
        (found.considered, found.owed) = listed(host, change)?;
        found.surfaced_gone = surfaced_gone(host, change)?;
    }
    Ok(found)
}

/// [`unknown`], from what `known` holds. The plan's text and the change's
/// surfaced records are read only when a check reads more of the plan than
/// the answers its `when` names.
fn given(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
    flow: Option<flow::Flow>,
    wanted: &BTreeSet<Read>,
    known: Known,
) -> Result<Observed, PluginError> {
    let mut found = Observed::new(path, change.clone(), Kind::Build, known.records);
    found.flow = flow;
    found.cited = known.cited;
    found.board = known.board;
    if !wanted.contains(&Read::Plan) {
        return Ok(found);
    }
    if reads_past_answers(found.checks()) {
        found.plan = match &known.plan {
            Some(record) => get_text(host, &record.text)?,
            None => None,
        };
        found.surfaced_gone = surfaced_gone(host, change)?;
    }
    if let Some(record) = known.plan {
        found.plan_file = Some(record.text);
        found.answers = record.answers.unwrap_or_default();
        found.uses = record.uses;
        found.considered = (record.considered.into_iter().flatten())
            .flat_map(|each| each.records)
            .collect();
        found.owed = (record.owed.into_iter().flatten())
            .map(|each| current_rule(&each.rule))
            .collect();
    }
    Ok(found)
}

/// For each commit that a record a `records` check of `checks` counts
/// covers, other than the change's head: the commits after it to the head
/// when each edits only paths its `unchanged_by` rules list or the
/// change's lifecycle doc when it is a Markdown file, cleanly merges the branch the mount follows, or
/// is a fix commit a counted `changes/fix/v1` names, or else why not.
pub(crate) fn after_review<'a>(
    host: &dyn Host,
    found: &Observed,
    checks: impl IntoIterator<Item = &'a flow::Check>,
) -> Result<BTreeMap<String, Result<Vec<String>, String>>, PluginError> {
    let mut walked = BTreeMap::new();
    let Some(head) = found.change.head.as_deref() else {
        return Ok(walked);
    };
    let filled = values(found);
    let mut rules = Vec::new();
    let mut kinds = Vec::new();
    let mut covered = BTreeSet::new();
    for each in checks {
        let (Some(conditions), Some(kind)) = (&each.conditions, &each.record_type) else {
            continue;
        };
        let Some(unchanged_by) = &conditions.unchanged_by else {
            continue;
        };
        kinds.push(kind.as_str());
        rules.extend(
            unchanged_by
                .iter()
                .map(|rule| current_rule(&fill(rule, &filled))),
        );
        for (_, body) in found.records.of_type(kind) {
            let reviewed = reviewed_head(body);
            if let Some(commit) = reviewed.as_ref().and_then(|value| value.as_str())
                && !same_commit(reviewed.as_ref(), head)
            {
                covered.insert(commit.to_owned());
            }
        }
    }
    if covered.is_empty() {
        return Ok(walked);
    }
    let at = match mounted(host, &found.change.mount)? {
        Ok(at) => at,
        Err(why) => {
            walked.extend(covered.into_iter().map(|commit| (commit, Err(why.clone()))));
            return Ok(walked);
        }
    };
    let doc = lifecycle_doc(host, &found.path)?;
    for commit in covered {
        let (fixed, refused) = fixes(found, &kinds, &commit);
        let fixed: Vec<String> = fixed.into_iter().map(|(_, commit)| commit).collect();
        let walk = match after(host, &at, &commit, head) {
            Ok(steps) => {
                allowed(host, &rules, &found.change.mount, &steps).map(|(allowed, absent)| {
                    accepted(&steps, &allowed, doc.as_deref(), &fixed, &at.mount)
                        .map_err(|why| with_absent(with_refused(why, &refused), &absent))
                })?
            }
            Err(why) => Err(why),
        };
        walked.insert(commit, walk);
    }
    Ok(walked)
}

/// The commits the attached `changes/fix/v1` records name that answer an
/// attached report of one of `kinds` covering `commit`, each with the path
/// of the fix record that names it, and why each other such fix record
/// does not count. A fix record counts when its report has no critical,
/// high or medium finding (decision 4230: a medium one needs a recheck of
/// the fix range), each finding number it gives is one of the report's, and
/// it records no deviation from the plan.
pub(crate) fn fixes(
    found: &Observed,
    kinds: &[&str],
    commit: &str,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut fixed = Vec::new();
    let mut refused = Vec::new();
    for (path, fix) in found.records.of_type(FixRecord::TYPE) {
        let Some(named) = fix.get("report").and_then(Value::as_str) else {
            continue;
        };
        let report = (kinds.iter())
            .flat_map(|kind| found.records.of_type(kind))
            .find_map(|(each, body)| (each == named).then_some(body));
        let Some(report) =
            report.filter(|report| same_commit(reviewed_head(report).as_ref(), commit))
        else {
            continue;
        };
        let count = objects(report, "findings").count();
        let high = objects(report, "findings")
            .filter_map(|finding| finding.get("severity").and_then(Value::as_str))
            .find(|severity| matches!(*severity, "critical" | "high" | "medium"));
        let unknown = (objects(fix, "commits"))
            .flat_map(|each| {
                each.get("findings")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
            })
            .filter_map(Value::as_u64)
            .find(|number| *number > count as u64);
        let why = if let Some(severity) = high {
            Some(format!(
                "{path} answers {named}, which has a {severity} finding"
            ))
        } else if fix.contains_key("deviation") {
            Some(format!("{path} records a deviation from the plan"))
        } else {
            unknown
                .map(|number| format!("{path} names finding {number}, which {named} does not have"))
        };
        match why {
            Some(why) => refused.push(why),
            None => fixed.extend(objects(fix, "commits").filter_map(|each| {
                Some((path.to_owned(), each.get("commit")?.as_str()?.to_owned()))
            })),
        }
    }
    (fixed, refused)
}

/// `why` with the reason each fix record `refused` names does not count.
fn with_refused(why: String, refused: &[String]) -> String {
    if refused.is_empty() {
        return why;
    }
    format!(
        "{why}; {}, so the commits it names need a review of the head",
        refused.join("; ")
    )
}

/// `why` with the rules `absent` names, which the board does not hold, so
/// only clean merges and a Markdown lifecycle doc count.
fn with_absent(why: String, absent: &[String]) -> String {
    if absent.is_empty() {
        return why;
    }
    format!(
        "{why}; no rule {} exists, so only clean merges of main and a Markdown lifecycle doc \
         count; \
         write the rule",
        absent.join(" or ")
    )
}

/// The files of `steps` the `rules` list, and the rules
/// neither the board nor the repository mounted at `mount` holds, each
/// named at every place it may be held.
pub(crate) fn allowed(
    host: &dyn Host,
    rules: &[String],
    mount: &str,
    steps: &[Step],
) -> Result<(BTreeSet<String>, Vec<String>), PluginError> {
    let files: Vec<String> = (steps.iter())
        .flat_map(|step| match step {
            Step::Edit { files, .. } => files.clone(),
            Step::Merge { .. } => Vec::new(),
        })
        .collect();
    let mut allowed = BTreeSet::new();
    let mut absent = Vec::new();
    for rule in rules {
        match listed_by(host, rule, mount, &files)? {
            Some(listed) => allowed.extend(listed),
            None => absent.push(either_place(std::slice::from_ref(rule), mount)),
        }
    }
    Ok((allowed, absent))
}

/// The `doc` of the change's lifecycle record, when it has one Board reads.
pub(crate) fn lifecycle_doc(host: &dyn Host, path: &str) -> Result<Option<String>, PluginError> {
    let record = format!("{path}/lifecycle");
    let found = referenced(host, std::slice::from_ref(&record))?;
    Ok((found.of_type(LifecycleRecord::TYPE))
        .find_map(|(_, body)| body.get("doc")?.as_str().map(str::to_owned)))
}

/// Adds to `found` each path a check's `when.absent` names that holds the
/// record it means.
fn records_held(host: &dyn Host, found: &mut Observed) -> Result<(), PluginError> {
    let filled = values(found);
    let asked: Vec<(String, String)> = (found.checks().iter())
        .filter_map(|each| each.when.as_ref()?.absent.as_ref())
        .filter(|absent| unfilled(&absent.path, &filled).is_empty())
        .map(|absent| (fill(&absent.path, &filled), absent.record_type.clone()))
        .collect();
    for (path, record_type) in asked {
        if board::resolve(host, &path)?.is_none() {
            continue;
        }
        if whole_record_at(host, &path, &record_type)? {
            found.records_held.insert(path);
        }
    }
    Ok(())
}

/// The answer of the one `rules.for-paths` call on the paths of the change's
/// plan, which `answer` holds once a read has asked for it.
fn answered<'a>(
    host: &dyn Host,
    change: &ChangeRecord,
    answer: &'a mut Option<Result<Vec<Found>, PluginError>>,
) -> Result<&'a Result<Vec<Found>, PluginError>, PluginError> {
    let asked = match answer.take() {
        Some(asked) => asked,
        None => on_plan(host, &current(host, change)?.2),
    };
    Ok(answer.insert(asked))
}

/// The obligations on the plan's paths and on each file the diff edits
/// outside them, which the change adds to its paths, so an added file's
/// obligation counts as a planned path's does. The diff is read first.
/// After the call on the plan's paths, the added files go [`BATCH`] to a
/// call, and each obligation is named once.
fn obligations(
    host: &dyn Host,
    found: &Observed,
    answer: &mut Option<Result<Vec<Found>, PluginError>>,
) -> Result<Vec<String>, PluginError> {
    let mut rules = (answered(host, &found.change, answer)?.as_ref())
        .map_err(Clone::clone)?
        .clone();
    for batch in found.outside.chunks(BATCH) {
        let added: Vec<String> = batch.iter().map(|file| glob_literal(file)).collect();
        rules.extend(on_plan(host, &added)?);
    }
    rules.sort_by(|one, other| one.rule.cmp(&other.rule));
    rules.dedup_by(|one, other| one.rule == other.rule);
    Ok((obligations_in(host, &rules)?.into_iter())
        .map(|each| each.rule)
        .collect())
}

/// The change's surfaced paths that no longer reach anything.
fn surfaced_gone(host: &dyn Host, change: &ChangeRecord) -> Result<Vec<String>, PluginError> {
    Ok((referenced(host, &change.surfaced)?.unreadable.into_iter())
        .filter(|(_, code)| code == NOT_FOUND)
        .map(|(path, _)| path)
        .collect())
}

/// Whether `checks` read the plan's text or the change's surfaced records:
/// a `when` on the plan's sections, or a kind that reads the plan, as
/// opposed to a `when` that reads only the plan's typed answers.
fn reads_past_answers(checks: &[flow::Check]) -> bool {
    checks.iter().any(|each| {
        let sections = (each.when.as_ref())
            .is_some_and(|when| when.section.is_some() || when.section_not.is_some());
        sections || reads(&[whenless(each)]).contains(&Read::Plan)
    })
}

/// `each` with no `when`.
fn whenless(each: &flow::Check) -> flow::Check {
    flow::Check {
        when: None,
        ..each.clone()
    }
}

/// The most added files one `rules.for-paths` call names.
const BATCH: usize = 100;

/// `file` as a SQLite GLOB pattern that matches only itself, since
/// `rules.for-paths` reads `*`, `?` and `[` as pattern characters and an
/// added file is a real name, such as `app/[id]/page.tsx`.
pub(crate) fn glob_literal(file: &str) -> String {
    let mut pattern = String::with_capacity(file.len());
    for character in file.chars() {
        match character {
            '[' | '*' | '?' => {
                pattern.push('[');
                pattern.push(character);
                pattern.push(']');
            }
            other => pattern.push(other),
        }
    }
    pattern
}

/// What `planned-rule-paths` checks read: which rules they name the board
/// holds, and the rules on the plan's paths, or why those cannot be read.
fn planned_rules(
    host: &dyn Host,
    found: &mut Observed,
    answer: &mut Option<Result<Vec<Found>, PluginError>>,
) -> Result<(), PluginError> {
    let filled = values(found);
    let named: Vec<String> = (found.checks().iter())
        .filter(|each| each.kind.known() == Some(&CheckKind::PlannedRulePaths))
        .flat_map(|each| named_rules(each, &filled))
        .collect();
    match answered(host, &found.change, answer)? {
        Ok(rules) => found.on_planned = names(rules),
        Err(error) => found.on_planned_unread = Some(error.message.clone()),
    }
    for rule in named {
        let Some(at) = held_at(host, &rule, &found.change.mount)? else {
            continue;
        };
        // The repository's own copy reaches the plan as the rule it stands for.
        if at != rule && found.on_planned.contains(&at) && !found.on_planned.contains(&rule) {
            found.on_planned.push(rule.clone());
        }
        found.held.insert(rule);
    }
    Ok(())
}

/// Adds the paths of the plan the change names and the files the change's diff edits
/// outside them to `found`, or why the diff cannot be read. The gate's `paths`
/// check and the pull request body both read them from here.
pub(crate) fn reviewed(host: &dyn Host, found: &mut Observed) -> Result<(), PluginError> {
    let (_, _, planned) = current(host, &found.change)?;
    found.planned = planned;
    let Some(head) = found.change.head.clone() else {
        found.diff_unread = Some(
            "the change records no head commit, so its diff is not known; attach one with --head"
                .to_owned(),
        );
        return Ok(());
    };
    match edited(host, &found.change.mount, &head)? {
        Ok(files) => {
            if !found.planned.is_empty() {
                found.outside = outside(host, &files, &found.planned)?;
            }
            found.edited = files;
        }
        Err(unread) => found.diff_unread = Some(unread),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
