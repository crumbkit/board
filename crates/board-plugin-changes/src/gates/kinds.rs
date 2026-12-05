//! The `field`, `records`, `understood`, `considered`, `obligations`,
//! `rule-paths`, `planned-rule-paths`, `flow-valid` and `exists` check
//! kinds.

use serde_json::{Map, Value};
use std::collections::BTreeSet;

use super::remedy::{Values, fill, unfilled};
use super::revision::{self, NONE, Standing, TOUCH_ID, meeting};
use super::typed;
use super::{
    Approval, DECISION_TYPE, NO_HEAD, Observed, UNDERSTANDING_TYPE, objects, option_of, owner_gave,
    reviewed_head, route_missing, same_commit, signed_decisions, strings, task_missing, unset,
};
use board_plugin::shape::Record;

use crate::flow::{self, Field, Flow, Kind, Named, Target, Where, problems};
use crate::records::Subject;
use crate::rules::current;

/// The most paths a detail names (STANDARDS 23); it counts the rest.
const SHOWN: usize = 10;
pub(crate) const ANSWER_TYPE: &str = "plans/answer/v1";
pub(crate) const QUESTION_TYPE: &str = "plans/question/v1";

/// Whether `each` also counts the owner's answer whose chosen option names
/// the change: it counts decisions the owner signed, names no head, and
/// has refs that name only the plan or the change.
pub(crate) fn answers_count(each: &flow::Check) -> bool {
    let Some(rules) = &each.conditions else {
        return false;
    };
    let refs = rules.refs.as_deref().unwrap_or_default();
    each.record_type.as_deref() == Some(DECISION_TYPE)
        && rules.owner_signed == Some(true)
        && rules.at_head.is_none()
        && !refs.is_empty()
        && (refs.iter()).all(|target| matches!(target, Target::Named(_)))
}

/// At most [`SHOWN`] of `paths`, joined, and how many more there are.
pub(super) fn bounded(paths: &[&str]) -> String {
    let shown = paths
        .iter()
        .take(SHOWN)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    match paths.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown}, and {more} more"),
    }
}

/// What a passing check says: for a `rule-paths` or `planned-rule-paths`
/// check, each of its rules that neither the board nor the change's
/// repository holds, named at both places, and otherwise nothing.
pub(super) fn passed(observed: &Observed, each: &flow::Check, values: &Values) -> String {
    let kind = each.kind.known().copied();
    if kind == Some(Kind::Records) {
        return passed_after(observed, each).unwrap_or_default();
    }
    let held = |rule: &String| match kind {
        Some(Kind::RulePaths) => (observed.controlled.get(rule)).is_some_and(Option::is_some),
        _ => observed.held.contains(rule),
    };
    let (found, missing): (Vec<String>, Vec<String>) =
        named_rules(each, values).into_iter().partition(held);
    let missing = crate::rules::either_place(&missing, &observed.change.mount);
    if !matches!(kind, Some(Kind::RulePaths | Kind::PlannedRulePaths)) || missing.is_empty() {
        return String::new();
    }
    let reads = match found.as_slice() {
        [] => "the board names no such paths and the check passes".to_owned(),
        found => format!("the check reads paths only from {}", found.join(" and ")),
    };
    format!("no rule {missing} exists, so {reads}")
}

/// The rules a `rule-paths` check names, with their placeholders
/// filled, each in its `/rules/` form.
pub(crate) fn named_rules(each: &flow::Check, values: &Values) -> Vec<String> {
    (each.rules.iter().flatten())
        .map(|rule| current(&fill(rule, values)))
        .collect()
}

/// Every record the change's `surfaced` lists is in the plan's `uses` or
/// its `considered`. A surfaced path that no longer reaches anything is
/// ignored, because neither field can name it: `changes.plan` refuses a
/// path that reaches nothing.
pub(super) fn considered_missing(observed: &Observed) -> Option<String> {
    let left: Vec<&str> = (observed.change.surfaced.iter().map(String::as_str))
        .filter(|each| {
            !observed.uses.iter().any(|used| used == each)
                && !observed.considered.iter().any(|listed| listed == each)
                && !observed.surfaced_gone.iter().any(|gone| gone == each)
        })
        .collect();
    (!left.is_empty()).then(|| {
        format!(
            "the plan neither uses nor lists in considered these records that start surfaced: {}",
            left.join(", ")
        )
    })
}

/// No obligation applies to the plan's paths, except those in `owed`, each
/// compared in its `/rules/` form and named where it is stored. A headed
/// change whose diff git cannot list fails with git's reason.
pub(super) fn obligations_missing(observed: &Observed) -> Option<String> {
    if let (Some(_), Some(unread)) = (&observed.change.head, &observed.diff_unread) {
        return Some(unread.clone());
    }
    let left: Vec<&str> = (observed.obligations.iter().map(String::as_str))
        .filter(|rule| !observed.owed.iter().any(|owed| *owed == current(rule)))
        .collect();
    let reached = if observed.outside.is_empty() {
        "the plan's paths"
    } else {
        "the plan's paths or to the files the change adds to them"
    };
    (!left.is_empty()).then(|| format!("these obligations apply to {reached}: {}", bounded(&left)))
}

/// The change's diff touches no path the named rules list. A rule the
/// board does not hold lists nothing.
pub(super) fn controlled_missing(observed: &Observed, each: &flow::Check) -> Option<String> {
    if each.rules.is_none() {
        return Some(unset(each, "rules"));
    }
    let named = named_rules(each, &super::remedy::values(observed));
    let held: Vec<&Vec<String>> = (named.iter())
        .filter_map(|rule| observed.controlled.get(rule)?.as_ref())
        .collect();
    if held.is_empty() {
        return None;
    }
    if let Some(unread) = &observed.diff_unread {
        return Some(unread.clone());
    }
    let touched: BTreeSet<&str> = held.into_iter().flatten().map(String::as_str).collect();
    (!touched.is_empty()).then(|| {
        let touched: Vec<&str> = touched.into_iter().collect();
        format!(
            "the change's diff edits files that {} list: {}",
            named.join(" or "),
            bounded(&touched)
        )
    })
}

/// The plan's paths reach none of the named rules, which only a check whose
/// `when` holds asks of them. A board without the rule, or without the
/// rules plugin, finds none.
pub(super) fn planned_controlled_missing(
    observed: &Observed,
    each: &flow::Check,
) -> Option<String> {
    if each.rules.is_none() {
        return Some(unset(each, "rules"));
    }
    if let Some(unread) = &observed.on_planned_unread {
        return Some(unread.clone());
    }
    let named = named_rules(each, &super::remedy::values(observed));
    let reached: Vec<&str> = (named.iter().map(String::as_str))
        .filter(|rule| observed.on_planned.iter().any(|on| on == rule))
        .collect();
    if reached.is_empty() {
        return None;
    }
    let reached = either(
        &reached
            .iter()
            .map(|each| (*each).to_owned())
            .collect::<Vec<_>>(),
    );
    let headings: Vec<String> = (each.when.iter())
        .flat_map(|when| when.section.iter().flatten())
        .map(|(heading, _)| heading.clone())
        .collect();
    Some(if headings.is_empty() {
        format!("the plan's paths reach {reached}")
    } else {
        format!(
            "the plan's paths reach {reached} while its {} section declares nothing",
            either(&headings)
        )
    })
}

pub(super) fn field_missing(observed: &Observed, each: &flow::Check) -> Option<String> {
    let Some(field) = each.field else {
        return Some(unset(each, "field"));
    };
    let change = &observed.change;
    let min = each.min.map_or(1, |min| min as usize);
    match field {
        Field::Task => task_missing(observed),
        Field::Route => route_missing(observed),
        Field::Head => change.head.is_none().then(|| NO_HEAD.to_owned()),
        Field::Plan => {
            (change.plan.is_none()).then(|| "the change names no plan record".to_owned())
        }
        Field::Pulls => pulls_missing(observed, each, min),
        Field::Tickets => {
            let held = change.tickets.as_deref().unwrap_or_default().len();
            if held < min {
                return Some(format!(
                    "the change references {held} tickets, and the flow's check {} needs {min}; \
                     record a ticket with `board jira ref` or `board github ref` and \
                     attach it with `board changes attach --path {} --ticket <path>`",
                    each.id, observed.path
                ));
            }
            let wanted = each.types.as_ref()?;
            let typed = (observed.ticket_types.iter())
                .filter(|found| crate::change::counts_as(found, wanted))
                .count();
            (typed < min).then(|| {
                format!(
                    "the change references {typed} tickets of type {}, and the flow's check {} \
                     needs {min}",
                    either(wanted),
                    each.id
                )
            })
        }
    }
}

fn pulls_missing(observed: &Observed, each: &flow::Check, min: usize) -> Option<String> {
    let pulls = observed.change.pulls();
    if pulls.is_empty() {
        return Some(
            "the change references no github/pull/v2 record; record the pull request with `board \
             github ref` and attach it with --pull"
                .to_owned(),
        );
    }
    if pulls.len() < min {
        return Some(format!(
            "the change references {} pull requests, and the flow's check {} needs {min}; record \
             each with `board github ref` and attach it with --pull",
            pulls.len(),
            each.id
        ));
    }
    let newest = pulls.last().map_or("", String::as_str);
    (each.types.is_some() && !observed.pull_read).then(|| {
        format!(
            "the change's newest pull request {newest} does not read as a github/pull/v2 record; \
             migrate a github/pull/v1 record with `board github migrate --apply`, or record the \
             pull request with `board github ref` and attach it with --pull"
        )
    })
}

/// Whether `each`, one of a record's refs, names `target`: the plan names
/// the change's plan record, its text or the change; the change names the
/// change; a type names an attached record of that type.
fn names(observed: &Observed, target: &Target, each: &str) -> bool {
    match target {
        Target::Named(Named::Plan) => {
            each == observed.path
                || Some(each) == observed.change.plan.as_deref()
                || Some(each) == observed.plan_file.as_deref()
        }
        Target::Named(Named::Change) => each == observed.path,
        Target::Type(kind) => (observed.records.of_type(kind)).any(|(path, _)| path == each),
    }
}

/// Whether the record `body` at `path` meets every condition of `rules`,
/// with the change's `head` when they name one.
pub(super) fn meets(
    observed: &Observed,
    path: &str,
    body: &Map<String, Value>,
    rules: &Where,
    head: Option<&str>,
    answer: bool,
) -> bool {
    if let Some(head) = head
        && !same_commit(reviewed_head(body).as_ref(), head)
        && !accepted_after(observed, body, rules).is_some_and(Result::is_ok)
    {
        return false;
    }
    let values = (rules.values.iter().flatten()).all(|(field, allowed)| {
        (allowed.iter()).any(|value| body.get(field) == Some(&value.json()))
    });
    let severities = rules.no_findings.as_deref().unwrap_or_default();
    let clean = !objects(body, "findings").any(|finding| {
        (finding.get("severity").and_then(Value::as_str))
            .is_some_and(|severity| severities.iter().any(|each| each.as_str() == severity))
    });
    let bound = rules.owner_signed == Some(true);
    let signed = !bound || owner_gave(observed, path);
    let refs = if answer {
        revision::approved(observed, path, body, true, bound).is_some()
    } else {
        // A signed record adopts a ref only when its signature binds it, so
        // one held in a mounted board, whose round binds nothing here, fails.
        let binding = |target: &Target, each: &str| match target {
            Target::Type(kind) if bound => typed::binds_ref(observed, path, kind, each),
            _ => true,
        };
        (rules.refs.iter().flatten()).all(|target| {
            strings(body, "refs").any(|each| names(observed, target, each) && binding(target, each))
        })
    };
    values && clean && signed && refs
}

/// When `rules` name `unchanged_by`, what observe found of the commits
/// after the one the record `body` covers: those commits, or why they do
/// not leave it counting.
fn accepted_after<'a>(
    observed: &'a Observed,
    body: &Map<String, Value>,
    rules: &Where,
) -> Option<&'a Result<Vec<String>, String>> {
    rules.unchanged_by.as_ref()?;
    let reviewed = reviewed_head(body)?;
    observed.after_review.get(reviewed.as_str()?)
}

/// What a passing `records` check whose `where` names `unchanged_by` says
/// when no counted record covers the head itself: the record and the
/// commits after it that left it counting.
fn passed_after(observed: &Observed, each: &flow::Check) -> Option<String> {
    let rules = each.conditions.as_ref()?;
    rules.unchanged_by.as_ref()?;
    let head = observed.change.head.as_deref()?;
    let kind = each.record_type.as_deref()?;
    let records = || observed.records.of_type(kind);
    if records().any(|(path, body)| {
        meets(observed, path, body, rules, Some(head), false)
            && same_commit(reviewed_head(body).as_ref(), head)
    }) {
        return None;
    }
    records()
        .filter(|(path, body)| meets(observed, path, body, rules, Some(head), false))
        .find_map(|(path, body)| {
            let commits = accepted_after(observed, body, rules)?.as_ref().ok()?;
            let shown: Vec<&str> = commits.iter().map(String::as_str).collect();
            Some(format!(
                "{path} covers an earlier commit; the commits after it, {}, edit only record \
                 paths or a Markdown lifecycle doc, cleanly merge main, or are fix commits a \
                 changes/fix/v1 names, so it still counts",
                bounded(&shown)
            ))
        })
}

/// Why each record of the check's type that covers an earlier commit does
/// not count at the head, as `; <path>: <why>` clauses.
fn not_after(observed: &Observed, each: &flow::Check, rules: &Where) -> String {
    let Some(kind) = each.record_type.as_deref() else {
        return String::new();
    };
    (observed.records.of_type(kind))
        .filter_map(|(path, body)| {
            let why = accepted_after(observed, body, rules)?.as_ref().err()?;
            Some(format!("; {path} covers an earlier commit, and {why}"))
        })
        .collect()
}

/// The text of the option `answer` chose, when its `approves` names a
/// revision of the change's plan, which `changes.approve` follows whether
/// or not a signature covers the answer yet.
pub(crate) fn approving_text<'a>(
    observed: &'a Observed,
    answer: &Map<String, Value>,
) -> Option<&'a str> {
    let approves = typed::meant(observed, answer).approves?;
    typed::revision_of(observed, approves, false)?;
    chosen_option(observed, answer)
}

/// The text of the option `answer` chose: the attached question it
/// answers gives one option the `id` that is its `choice`
/// (`gates::option_of`).
pub(super) fn chosen_option<'a>(
    observed: &'a Observed,
    answer: &Map<String, Value>,
) -> Option<&'a str> {
    let field = |key| answer.get(key).and_then(Value::as_str);
    let (Some(question), Some(choice)) = (field("question"), field("choice")) else {
        return None;
    };
    let (_, asked) =
        (observed.records.of_type(QUESTION_TYPE)).find(|(path, _)| *path == question)?;
    option_of(asked, choice).and_then(|option| option.get("text")?.as_str())
}

/// Each attached answer the owner gave whose chosen option's `refs` names
/// `path`, in a record the signature that covers the answer binds.
fn answered_refs<'a>(observed: &'a Observed, path: &'a str) -> impl Iterator<Item = &'a str> {
    (observed.records.of_type(ANSWER_TYPE))
        .filter(|(answer, _)| owner_gave(observed, answer))
        .filter(move |(answer, body)| {
            typed::meant(observed, body).refs.contains(&path)
                && typed::binds(observed, answer, path)
        })
        .map(|(answer, _)| answer)
}

/// Each attached answer from the owner, by path, with the text of the
/// option it chose, leaving out each in `Observed::untyped`.
pub(super) fn owner_choices(observed: &Observed) -> impl Iterator<Item = (&str, &str)> {
    (observed.records.of_type(ANSWER_TYPE))
        .filter(|(path, _)| owner_gave(observed, path) && !observed.untyped.contains(*path))
        .filter_map(|(path, body)| Some((path, chosen_option(observed, body)?)))
}

/// The attached answer from the owner whose chosen option names `named`,
/// a `<change>#<check id>`, whole.
pub(super) fn answered_waiver<'a>(observed: &'a Observed, named: &str) -> Option<&'a str> {
    owner_choices(observed)
        .find(|(_, text)| names_whole(text, named))
        .map(|(path, _)| path)
}

/// What the detail of the waivable check `id` adds when an attached answer
/// from the owner chose an option that names the check and the bare change
/// path, but not `<change>#<id>`.
pub(super) fn unanchored(observed: &Observed, id: &str) -> String {
    let change = &observed.path;
    let named = format!("{change}#{id}");
    owner_choices(observed)
        .find(|(_, text)| {
            text.contains(id) && names_whole(text, change) && !names_whole(text, &named)
        })
        .map_or_else(String::new, |(path, _)| {
            format!(
                "; the owner's answer {path} names {change} but not {named}, so it does not \
                 waive this check"
            )
        })
}

/// `items` joined as a reader says a choice: `a`, `a or b`, `a, b or c`.
fn either(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// At least `min` attached records of the check's type meet its `where`,
/// each from a different actor when it names `distinct`. `interpret`
/// judges a check that counts the owner's answers through
/// [`owners_judged`] and never reaches this for it.
pub(super) fn records_missing(observed: &Observed, each: &flow::Check) -> Option<String> {
    let Some(kind) = &each.record_type else {
        return Some(unset(each, "type"));
    };
    let rules = each.conditions.as_ref().unwrap_or(&NONE);
    let head = match (rules.at_head, &observed.change.head) {
        (None, _) => None,
        (Some(_), None) => return Some(NO_HEAD.to_owned()),
        (Some(_), Some(head)) => Some(head.as_str()),
    };
    let count = counted(meeting(observed, each, rules, head), each);
    let min = each.min.map_or(1, |min| min as usize);
    (count < min)
        .then(|| records_detail(each, kind, rules, head, min) + &not_after(observed, each, rules))
}

/// How many of `passing` count: each, or each different actor when the
/// check names `distinct`.
fn counted<'a>(
    passing: impl Iterator<Item = (&'a str, &'a Map<String, Value>, bool)>,
    each: &flow::Check,
) -> usize {
    match each.distinct {
        None => passing.count(),
        Some(part) => (passing
            .filter_map(|(_, body, _)| body.get("by")?.get(part.part())?.as_str())
            .collect::<BTreeSet<_>>())
        .len(),
    }
}

/// For a check that counts the owner's answers, what its detail says when
/// it passes, or what is missing: at least `min` explicit approvals, each
/// from a different actor when it names `distinct`, with the owner's Touch
/// ID approval counted once, and none whose plan revision the current plan
/// changes in substance or that Board no longer reads. None for any other
/// check.
pub(super) fn owners_judged(
    observed: &Observed,
    each: &flow::Check,
) -> Option<Result<String, String>> {
    if !answers_count(each) {
        return None;
    }
    let rules = each.conditions.as_ref().unwrap_or(&NONE);
    if let Err(refusal) = &observed.revisions {
        return Some(Err(revision::unlisted(observed, refusal)));
    }
    let judged = revision::approvals(observed, each, rules, None);
    let lapsed =
        |path: &str| (judged.iter()).any(|(by, standing)| by == path && !standing.counts());
    let passing = meeting(observed, each, rules, None).filter(|(path, _, _)| !lapsed(path));
    let count = counted(passing, each);
    // The owner's Touch ID approval counts once.
    let signed = matches!(observed.approval, Approval::Signed { .. }) && !lapsed(TOUCH_ID);
    let count = count + usize::from(signed);
    let min = each.min.map_or(1, |min| min as usize);
    if count >= min {
        let counted: Vec<(String, Standing)> = (judged.into_iter())
            .filter(|(_, standing)| standing.counts())
            .collect();
        return Some(Ok(revision::passed(observed, &counted)));
    }
    Some(Err(
        revision::lapsed(observed, &judged).unwrap_or_else(|| revision::unmet(observed))
    ))
}

/// What is missing when too few records meet a `records` check.
fn records_detail(
    each: &flow::Check,
    kind: &str,
    rules: &Where,
    head: Option<&str>,
    min: usize,
) -> String {
    let mut with = Vec::new();
    for (field, allowed) in rules.values.iter().flatten() {
        let words: Vec<String> = (allowed.iter())
            .map(|value| match value.json() {
                Value::String(word) => word,
                other => other.to_string(),
            })
            .collect();
        with.push(format!("a {field} of {}", either(&words)));
    }
    if let Some(severities) = &rules.no_findings {
        let words: Vec<String> = severities
            .iter()
            .map(|each| each.as_str().to_owned())
            .collect();
        with.push(format!("no {} finding", either(&words)));
    }
    let with = if with.is_empty() {
        String::new()
    } else {
        format!(" with {}", with.join(" and "))
    };
    let targets: Vec<String> = (rules.refs.iter().flatten())
        .map(|target| match target {
            Target::Named(Named::Plan) => "the plan or the change".to_owned(),
            Target::Named(Named::Change) => "the change".to_owned(),
            Target::Type(kind) => format!("an attached {kind}"),
        })
        .collect();
    let whose = if targets.is_empty() {
        String::new()
    } else {
        format!(" whose refs name {}", targets.join(" and "))
    };
    let signed = if rules.owner_signed == Some(true) {
        " that a round the owner signed names"
    } else {
        ""
    };
    let distinct = each.distinct.map_or(String::new(), |part| {
        format!(" from different {}s", part.part())
    });
    match (min, head) {
        (1, Some(head)) => format!("no attached {kind}{signed} covers {head}{whose}{with}"),
        (1, None) => format!("no {kind}{signed}{whose}{with} is attached"),
        (_, Some(head)) => format!(
            "fewer than {min} attached {kind} records{distinct}{signed} cover {head}{whose}{with}"
        ),
        (_, None) => {
            format!("fewer than {min} {kind} records{distinct}{signed}{whose}{with} are attached")
        }
    }
}

/// Whether an understanding check at `body` is of this change's
/// `subject`.
fn understands(observed: &Observed, body: &Map<String, Value>, subject: Subject) -> bool {
    body.get("change").and_then(Value::as_str) == Some(observed.path.as_str())
        && body.get("subject").and_then(Value::as_str) == Some(subject_word(subject))
}

fn subject_word(subject: Subject) -> &'static str {
    match subject {
        Subject::Data => "data",
        Subject::Ux => "ux",
    }
}

/// A count as a word, for the small counts a flow sets.
fn count_word(count: usize) -> String {
    match count {
        1 => "one".to_owned(),
        2 => "two".to_owned(),
        3 => "three".to_owned(),
        _ => count.to_string(),
    }
}

/// An attached understanding check of the change's `subject` that the
/// owner signed off in a decision referencing it, and with `rechecks`, that
/// many points on each attached understanding check of it. Rechecks are
/// grouped by point and only the last of each point counts, so a missed
/// recheck passes once a later recheck of its point matches.
pub(super) fn understood_missing(observed: &Observed, each: &flow::Check) -> Option<String> {
    let Some(subject) = each.subject else {
        return Some(unset(each, "subject"));
    };
    // An understanding check Board does not read can be neither signed off
    // nor counted, so it fails the check rather than drop out of it.
    for (path, code) in &observed.records.unreadable {
        if observed
            .records
            .unreadable_types
            .get(path)
            .map(String::as_str)
            == Some(UNDERSTANDING_TYPE)
        {
            return Some(format!(
                "the understanding check at {path} is degraded with {code}, so it cannot be \
                 read; run `board check {path}` and fix it"
            ));
        }
    }
    let understood: Vec<(&str, &Map<String, Value>)> =
        (observed.records.of_type(UNDERSTANDING_TYPE))
            .filter(|(_, body)| understands(observed, body, subject))
            .collect();
    let signed = (signed_decisions(observed)).any(|(decision, body)| {
        let decides = body.get("decides").and_then(Value::as_str);
        decides.is_some_and(|named| {
            understood.iter().any(|(path, _)| *path == named)
                && typed::binds(observed, decision, named)
        })
    });
    let answered =
        || (understood.iter()).any(|(path, _)| answered_refs(observed, path).next().is_some());
    if !signed && !answered() {
        return Some(format!(
            "no attached plans/decision/v1 that a round the owner signed names decides an \
             attached {UNDERSTANDING_TYPE} of this change's {}, nor does such an answer choose \
             an option whose refs name that record{}{}; run the understanding-check skill, then \
             have the owner answer the question `board changes ask` files and sign the answer \
             with `board changes round`",
            subject_word(subject),
            unnamed_records(observed, &understood),
            super::rounds_unread(observed)
        ));
    }
    let wanted = each.rechecks? as usize;
    understood
        .into_iter()
        .find_map(|(path, body)| rechecks_missing(path, body, wanted))
}

/// What the detail of a missing sign-off adds when an attached answer from
/// the owner approves the change's plan but its option's `refs` names none
/// of the understanding checks `understood`: the records it leaves out.
fn unnamed_records(observed: &Observed, understood: &[(&str, &Map<String, Value>)]) -> String {
    let approving = (observed.records.of_type(ANSWER_TYPE))
        .filter(|(answer, _)| owner_gave(observed, answer))
        .find(|(_, body)| approving_text(observed, body).is_some());
    let Some((answer, _)) = approving else {
        return String::new();
    };
    let paths: Vec<&str> = understood.iter().map(|(path, _)| *path).collect();
    if paths.is_empty() {
        return String::new();
    }
    format!(
        "; the owner's answer {answer} approves the plan of {} but its refs do not name {}",
        observed.path,
        bounded(&paths)
    )
}

/// Why the understanding check at `path` fails the `rechecks` check, or
/// none when it holds `wanted` points and the latest recheck of each
/// matched. Of several reasons it gives the first of: a recheck with no
/// point, points whose latest recheck missed, too few points.
fn rechecks_missing(path: &str, body: &Map<String, Value>, wanted: usize) -> Option<String> {
    // Each point once, in the order it first appears, with whether its
    // latest recheck matched. A `matches` that is absent is a miss.
    let mut points: Vec<(&str, bool)> = Vec::new();
    let mut unnamed = false;
    for recheck in objects(body, "rechecks") {
        let matched = recheck.get("matches") == Some(&Value::Bool(true));
        let Some(point) = recheck.get("point").and_then(Value::as_str) else {
            unnamed = true;
            continue;
        };
        match points.iter_mut().find(|(named, _)| *named == point) {
            Some(latest) => latest.1 = matched,
            None => points.push((point, matched)),
        }
    }
    if unnamed {
        return Some(format!(
            "the understanding check at {path} holds a recheck with no point or a point that is not a name; give each of its \
             rechecks a point in the board that holds it, then update the mount"
        ));
    }
    let missed: Vec<&str> = (points.iter())
        .filter(|(_, matched)| !matched)
        .map(|(point, _)| *point)
        .collect();
    if !missed.is_empty() {
        return Some(format!(
            "the understanding check at {path} has points whose latest recheck does not match \
             the plan: {}; settle each mismatch, then ask each point again, worded differently, \
             and add the recheck with the same point",
            missed.join(", ")
        ));
    }
    (points.len() < wanted).then(|| {
        let wanted = count_word(wanted);
        format!(
            "the understanding check at {path} holds rechecks of fewer than {wanted} points; \
             ask {wanted} of its predict or edge questions again, worded differently, and add \
             each to its rechecks with its own point"
        )
    })
}

/// Something is at the path the check names, with its placeholders
/// filled; a placeholder with no value yet leaves the path unknown.
pub(super) fn exists_missing(observed: &Observed, each: &flow::Check) -> Option<String> {
    let Some(template) = &each.path else {
        return Some(unset(each, "path"));
    };
    let values = super::remedy::values(observed);
    let empty = unfilled(template, &values);
    if !empty.is_empty() {
        return Some(format!(
            "the path {template} names {}, which has no value yet, so where the record belongs \
             is not known",
            empty
                .iter()
                .map(|word| format!("{{{word}}}"))
                .collect::<Vec<_>>()
                .join(" and ")
        ));
    }
    let path = fill(template, &values);
    (observed.existing.get(&path) != Some(&true)).then(|| format!("nothing is at {path}"))
}

/// Each attached `changes/flow/v1` reads as a flow and has no problem a
/// drafted flow may not have; at least one is attached.
pub(super) fn flow_valid_missing(observed: &Observed) -> Option<String> {
    for (path, code) in &observed.records.unreadable {
        if observed
            .records
            .unreadable_types
            .get(path)
            .map(String::as_str)
            == Some(Flow::TYPE)
        {
            return Some(format!(
                "the drafted flow at {path} is degraded with {code}, so it cannot be read; run \
                 `board check {path}` and fix it"
            ));
        }
    }
    let mut said = Vec::new();
    let mut drafts = 0;
    for (path, body) in observed.records.of_type(Flow::TYPE) {
        drafts += 1;
        match serde_json::from_value::<Flow>(Value::Object(body.clone())) {
            Err(error) => said.push(format!("{path} does not read as a flow: {error}")),
            Ok(draft) => said.extend(
                (problems(&draft, true).iter()).map(|problem| format!("{path}: {problem}")),
            ),
        }
    }
    if drafts == 0 {
        return Some(format!("no {} draft is attached", Flow::TYPE));
    }
    (!said.is_empty()).then(|| said.join("; "))
}

mod whole;
pub(crate) use whole::names_whole;

#[cfg(test)]
mod tests;
