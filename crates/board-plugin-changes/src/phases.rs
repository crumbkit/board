//! The `next`, `attach` and `advance` capabilities: where a change stands,
//! what it cites and moving it on. `moves` holds `pause`, `resume` and
//! `reopen`, and `reflow` moves a change to another flow.

use std::fmt::Write as _;

use board_ops::{Host, PluginError};
use board_plugin::shape::Prose;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::board::{self, get_text};
use crate::change::write;
use crate::change::{
    LastSync, attached, branch_of, kind_of, last_sync, line, plan_at, read, sync_reads, touch,
};
use crate::flow::{Actor, FlowSummary};
use crate::gates::remedy::{fill, values};
use crate::gates::{Check, Observed, gate, not_required};
use crate::records::{
    BUILD, ChangeRecord, DONE, DROPPED, ISSUE_TYPE, Kind, PAUSED, PULL_TYPE, Route, SUITE_TYPE,
    TASK_TYPES, is_final,
};
use crate::stop::{Shown, holds, reached, stop_reached};
use crate::sync::{Ended, Stale, require_merged, sync_if_stale};
use crate::tasks::{at_merge, close_at_merge, refuse_owed, refuse_unmerged};
use crate::wip::{Limit, Move, active_days, admit};
use crate::{PLUGIN, Warning, refusal, to_value};

mod ahead;
mod moves;
mod observe;
mod reflow;
mod target;

pub(crate) use ahead::{Next, NextInput};
use moves::latest_reason;
pub(crate) use moves::{ReopenInput, pause, reopen, resume};
pub(crate) use observe::{
    Known, after_review, allowed, board_root, fixes, lifecycle_doc, observe, observe_in,
    observe_known, reviewed,
};
pub(crate) use reflow::{ReflowInput, Reflowed, reflow};
pub(crate) use target::check_target;

/// One change, by path.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PathInput {
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "The change's logical path, such as /changes/suite-timeout."
    )]
    pub(crate) path: String,
}

/// A change to move on, and why it may go past the WIP limit when that is
/// reached.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AdvanceInput {
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "The change's logical path, such as /changes/suite-timeout."
    )]
    path: String,
    #[schemars(
        with = "Option<Prose>",
        length(min = 1),
        description = "Why the change moves into build although the WIP limit is reached; \
                       recorded on the change."
    )]
    over_limit: Option<String>,
}

/// Add a record, ticket or pull reference, or set the task, route or head
/// commit.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("anyOf" = [
    {"required": ["ref"]}, {"required": ["ticket"]}, {"required": ["pull"]},
    {"required": ["task"]}, {"required": ["route"]}, {"required": ["head"]},
    {"required": ["suite"]},
]))]
pub(crate) struct AttachInput {
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "The change's logical path, such as /changes/suite-timeout."
    )]
    path: String,
    #[serde(rename = "ref")]
    #[schemars(
        rename = "ref",
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "A record the change produced, such as /suites/board-tests/runs/<id>; \
                       the plan the change names keeps it."
    )]
    reference: Option<String>,
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "A ticket the change works on, a jira/issue/v1 or github/issue/v2 record."
    )]
    ticket: Option<String>,
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "A pull request of the change, a github/pull/v2 record, which `board \
                       github ref --ref <owner>/<repo>#<number>` writes."
    )]
    pull: Option<String>,
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "The task the change does, a tasks/task/v2 or tasks/task/v3 record."
    )]
    task: Option<String>,
    #[schemars(description = "The route: owner, ask-first or unowned.")]
    route: Option<Route>,
    #[schemars(
        regex(pattern = "^[0-9a-f]{7,40}$"),
        description = "The commit under test and review. A unique abbreviation of 7 or more \
                       hex digits is stored as the full commit it names in the mount's clone."
    )]
    head: Option<String>,
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "The check suite the change's runs belong to, a runs/suite/v1 record, \
                       such as /suites/board-gates."
    )]
    suite: Option<String>,
}

/// Where the change stands: its flow and phase, route, the gate's checks,
/// what to do now and the last sync.
///
/// `flow` names the flow the change follows and its phases, null for a
/// prototype. Each check says who can make it pass (`actor`), whether it
/// refuses `advance` (`blocks`), and when missing what to do (`remedy`).
/// When every missing check that blocks waits on the owner or a reviewer,
/// `waiting_on` names them and `ask` is a question body built from their
/// remedies, which a session running without the owner records as a
/// plans/question/v1 whose `blocks` names the change. `stop` is where the
/// change's run stops, which `changes.run` set, and whether the change has
/// reached it; it is left out when no run set one. `not_required` lists the
/// checks of the phase whose `when` does not hold, so the gate leaves them
/// out, such as `owner-approval` for a plan that answers `ux` none and
/// `data` none. `amended` lists, oldest first, what each `changes.plan-amend`
/// since the last plan `changes.plan` wrote added to it; it is left out when
/// there is none. `filled` says what Board recorded for the change before
/// it read the gate: the HEAD of the caller's checkout as the head of a
/// change with none, when the checkout is of the change's mount and on a
/// branch other than the one the mount follows, and `unowned` as the route
/// of a change with none; it is left out when Board recorded nothing.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct NextOutput {
    pub(crate) path: String,
    pub(crate) flow: Option<FlowSummary>,
    pub(crate) phase: String,
    pub(crate) route: Option<Route>,
    pub(crate) gate: Vec<Check>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) not_required: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) waiting_on: Vec<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ask: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) stop: Option<Shown>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) amended: Vec<crate::amend::Amended>,
    pub(crate) instruction: String,
    pub(crate) sync: LastSync,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) filled: Vec<String>,
}

/// The change written, and how many records its plans now hold.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct AttachOutput {
    path: String,
    records: usize,
}

/// The phase the change left and the phase it entered, the warning when
/// it went past the WIP limit, and what Board recorded for the change
/// before it read the gate, as `next` says it in `filled`.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Moved {
    path: String,
    from: String,
    to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<Limit>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    filled: Vec<String>,
}

/// What `advance` did: [`Moved`], or for a change already done, which it
/// moves nothing, `outcome` `already_done`, `from` and `to` both done,
/// `merge_commit_url` when the change records its merge, and `line`, which
/// says so; and what Board recorded for the change before it read the
/// gate, as `next` says it in `filled`. When the last sync was before
/// today, `advance` ran the sync first: `synced` lists each change that
/// sync ended, and `warnings` says why it left the day of the last sync as
/// it was, with `changes::sync::gh_failed` or `changes::sync::stale`.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Advanced {
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<Outcome>,
    #[serde(flatten)]
    moved: Moved,
    #[serde(skip_serializing_if = "Option::is_none")]
    merge_commit_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    synced: Option<Vec<Ended>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<Warning>,
}

impl From<Moved> for Advanced {
    /// A move `advance` made.
    fn from(moved: Moved) -> Self {
        Self {
            outcome: None,
            moved,
            merge_commit_url: None,
            line: None,
            synced: None,
            warnings: Vec::new(),
        }
    }
}

/// What a call that moved nothing found.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    /// `advance` found the change done already.
    AlreadyDone,
}

/// What `advance` says of the change at `path`, which is done already: a
/// repeat, as after a retry, writes nothing.
fn already_done(path: String, change: &ChangeRecord) -> Advanced {
    let merged = change.merge_commit_url.clone();
    let commit = (merged.as_deref())
        .and_then(|url| url.rsplit('/').next())
        .map(|sha| sha.get(..8).unwrap_or(sha));
    let line = match commit {
        Some(sha) => format!("already done: {path} is done (merged as {sha})"),
        None => format!("already done: {path} is done"),
    };
    Advanced {
        outcome: Some(Outcome::AlreadyDone),
        moved: Moved {
            path,
            from: DONE.to_owned(),
            to: DONE.to_owned(),
            warning: None,
            filled: Vec::new(),
        },
        merge_commit_url: merged,
        line: Some(line),
        synced: None,
        warnings: Vec::new(),
    }
}

/// What to do in the change's phase: its flow's instruction for it, with
/// the placeholders filled, or a fixed one for a phase outside the flow.
fn instruction(observed: &Observed) -> String {
    let phase = observed.change.phase.as_str();
    match (observed.flow.as_ref()).and_then(|flow| flow.phase(phase)) {
        Some(found) => with_plan_usage(
            observed,
            with_lifecycle_usage(observed, fill(&found.instruction, &values(observed))),
        ),
        None if phase == PAUSED => format!(
            "This change was paused to free its place under the WIP limit on active changes of \
             its kind per repository. Resume it with `board changes resume --path {}` when a \
             place is free and the owner's queue allows.",
            observed.path
        ),
        None => "Nothing is left to do.".to_owned(),
    }
}

/// The typed answers in the example of a plan's input, which only a flow
/// whose checks read them asks for.
const ANSWERS: &str = r#","answers":{"ux":"none","data":"none","lifecycle":"none"}"#;

/// `said` with the fields `board changes plan` takes on stdin and a one-line
/// example, when `said` names `changes plan` or `changes.plan`. The command
/// replaces the plan, so for a change that has one, `said` says to resend
/// every field and the two optional ones. `changes plan-amend` adds to the
/// plan without replacing it, so naming it alone adds nothing.
fn with_plan_usage(observed: &Observed, said: String) -> String {
    if !names_plan(&said) {
        return said;
    }
    let typed = (observed.flow.iter()).any(|flow| flow.answers().next().is_some());
    let (answers, fields, count) = if typed {
        (ANSWERS, ", `paths` and `answers`", "five")
    } else {
        ("", " and `paths`", "four")
    };
    let example = format!(
        r#"{{"path":"{}","text":"<text>","uses":["<use>"],"paths":["{}/<path>"]{answers}}}"#,
        observed.path,
        observed.change.mount.trim_end_matches('/')
    );
    if observed.change.plan.is_none() {
        format!(
            "{said} Pipe `board changes plan` JSON on stdin with the fields `path`, `text`, \
             `uses`{fields}, plus any `considered` and `owed`, such as `{example}`."
        )
    } else {
        format!(
            "{said} `board changes plan` reads JSON on stdin and replaces the plan, so resend all \
             {count} fields with any `considered` and `owed`, such as `{example}`."
        )
    }
}

/// Whether `said` names `changes plan` or `changes.plan`, apart from
/// `changes plan-amend` and `changes.plan-amend`.
fn names_plan(said: &str) -> bool {
    ["changes plan", "changes.plan"].iter().any(|command| {
        (said.match_indices(command)).any(|(at, _)| !said[at + command.len()..].starts_with('-'))
    })
}

/// `said` with the fields `board changes lifecycle` takes on stdin and a
/// one-line example, when `said` names it: a flag leaves stdin unread, and
/// `external` goes only on stdin.
fn with_lifecycle_usage(observed: &Observed, said: String) -> String {
    if !said.contains("changes lifecycle") {
        return said;
    }
    let example = format!(
        r#"{{"path":"{}","text":"<text>","doc":"{}/<file>","external":["<system>"]}}"#,
        observed.path,
        observed.change.mount.trim_end_matches('/')
    );
    format!(
        "{said} Pipe `board changes lifecycle` JSON on stdin with the fields `path`, `text`, \
         `doc` and `external`, such as `{example}`."
    )
}

/// The text of the change's plan, or none when it names none or nothing is there.
pub(crate) fn plan_text(
    host: &dyn Host,
    change: &ChangeRecord,
) -> Result<Option<String>, PluginError> {
    Ok(match plan_file(host, change)? {
        Some(file) => get_text(host, &file)?,
        None => None,
    })
}

/// The Markdown file the change's plan record names as its text, or none
/// when it names no plan Board reads.
pub(crate) fn plan_file(
    host: &dyn Host,
    change: &ChangeRecord,
) -> Result<Option<String>, PluginError> {
    let Some(plan) = &change.plan else {
        return Ok(None);
    };
    Ok(plan_at(host, plan)?.map(|(record, _)| record.text))
}

/// What to do now: the prototype's loop, the advance command once the gate
/// passes, what to do while it waits on the owner or a reviewer, or the
/// phase's instruction.
fn instruction_for(observed: &Observed, checks: &[Check], waiting: bool) -> String {
    let (path, change) = (observed.path.as_str(), &observed.change);
    let phase = change.phase.as_str();
    if observed.kind == Kind::Prototype && phase == BUILD {
        return format!(
            "Iterate with the owner on branch {}, committing and pushing after every round. When \
             the owner has his answer, ask for the verdict in one sentence and record it with \
             `board changes verdict`.",
            branch_of(path)
        );
    }
    let open = !is_final(phase) && phase != PAUSED;
    if open && !checks.iter().any(Check::blocking) {
        return format!("The gate passes: run `board changes advance --path {path}`.");
    }
    let said = instruction(observed);
    if open && waiting {
        return format!(
            "{said} Only the owner or a reviewer can pass the checks left: ask them now with \
             `ask`, or, running without them, record `ask` as a plans/question/v1 with `board \
             put`, its blocks naming {path} and its mount {}, and stop here.",
            change.mount
        );
    }
    match (phase, &change.merge_commit_url, &change.dropped_reason) {
        (DONE, Some(merged), _) => format!("{said} It merged as {merged}."),
        (DROPPED, _, Some(reason)) => format!("{said} It was dropped: {reason}"),
        _ => said,
    }
}

/// `said` with why the change at `path` was last reopened, while it is in
/// build and `reopen` recorded a reason.
fn with_reopened(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
    said: String,
) -> Result<String, PluginError> {
    if change.phase != BUILD {
        return Ok(said);
    }
    Ok(match latest_reason(host, path)? {
        Some(reason) => format!("{said} It was reopened for a fix round: {reason}"),
        None => said,
    })
}

/// Whom the change waits on: the actors of its missing checks that block,
/// when every one is the owner or a reviewer, and the question to ask
/// them, built from those checks' remedies.
fn waiting(observed: &Observed, checks: &[Check]) -> (Vec<Actor>, Option<String>) {
    let blocking: Vec<&Check> = checks.iter().filter(|each| each.blocking()).collect();
    if blocking.is_empty() || blocking.iter().any(|each| each.actor == Actor::Agent) {
        return (Vec::new(), None);
    }
    let mut actors: Vec<Actor> = blocking.iter().map(|each| each.actor).collect();
    actors.sort_by_key(|actor| *actor == Actor::Reviewer);
    actors.dedup();
    let mut ask = format!(
        "The change {} ({}) waits in its {} phase on these checks:",
        observed.path, observed.change.title, observed.change.phase
    );
    for each in blocking {
        let remedy = each.remedy.as_deref().unwrap_or_default();
        let _ = write!(ask, "\n- {}: {} {remedy}", each.check, each.detail);
    }
    (actors, Some(ask))
}

/// The change's flow and phase, route, its gate's checks, whom it waits
/// on, and the next instruction.
pub(crate) fn next_of(host: &dyn Host, path: &str) -> Result<NextOutput, PluginError> {
    let filled = crate::fill::missing(host, path)?;
    let (mut next, observed) = step_of(host, path)?;
    crate::fill::name_task(host, &observed, &mut next.gate)?;
    next.filled = filled;
    Ok(next)
}

/// What `next` says of the change at `path`, and what its gate read.
pub(crate) fn step_of(host: &dyn Host, path: &str) -> Result<(NextOutput, Observed), PluginError> {
    let (change, _) = read(host, path)?;
    let observed = observe(host, path, &change)?;
    let checks = gate(&observed);
    let (waiting_on, ask) = waiting(&observed, &checks);
    let passes = !checks.iter().any(Check::blocking);
    let stop = match (&change.stop, &observed.flow) {
        (Some(stop), Some(flow)) => Some(Shown {
            reached: reached(flow, &change.phase, stop, passes),
            stop: stop.clone(),
        }),
        _ => None,
    };
    let instruction = match &stop {
        Some(shown) if shown.reached => format!(
            "The change has reached the stop of its run, {}: stop here. Running unattended, \
             record it with `board changes stop --path {path} --reason reached --summary \
             '<one line>'` and exit.",
            shown.stop
        ),
        _ => with_reopened(
            host,
            path,
            &change,
            instruction_for(&observed, &checks, ask.is_some()),
        )?,
    };
    let next = NextOutput {
        path: path.to_owned(),
        flow: observed.flow.as_ref().map(FlowSummary::from),
        phase: change.phase.clone(),
        route: change.route,
        instruction,
        gate: checks,
        not_required: not_required(&observed, observed.checks()),
        waiting_on,
        ask,
        stop,
        amended: crate::amend::chain(host, path, change.plan.as_deref())?,
        sync: last_sync(host, sync_reads(path, &change)),
        filled: Vec::new(),
    };
    Ok((next, observed))
}

pub(crate) fn next(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let NextInput { path, through } = PluginError::read_input(PLUGIN, "next", input)?;
    ahead::next(host, &path, through.as_deref())
}

/// Adds `reference` to `listed` once.
fn add(listed: &mut Option<Vec<String>>, reference: &str) {
    let references = listed.get_or_insert_with(Vec::new);
    if !references.iter().any(|each| each == reference) {
        references.push(reference.to_owned());
    }
}

/// The ticket types attach accepts: those Board reads, so never a
/// github/issue/v1, which `github migrate --apply` rewrites as v2.
const ATTACHED_TICKET_TYPES: [&str; 2] = ["jira/issue/v1", ISSUE_TYPE];

pub(crate) fn attach(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let asked: AttachInput = PluginError::read_input(PLUGIN, "attach", input)?;
    let path = asked.path;
    let (mut change, blob) = read(host, &path)?;
    // Counted before the put, from the snapshot the reads above took, so
    // no query runs after the put refreshes the index again.
    let mut records = attached(host, &path)?;
    let mut lines = Vec::new();
    if let Some(reference) = &asked.reference {
        check_target(host, reference, &[])?;
        let (plan_path, mut plan, plan_blob) = current_plan(host, &path, &change)?;
        add(&mut plan.records, reference);
        // `attached` reads only the plans under the change's `plans/`.
        if plan_path.starts_with(&format!("{path}/plans/")) && !records.contains(reference) {
            records.push(reference.clone());
        }
        lines.push(json!({"path": plan_path, "expect": plan_blob, "record": plan}));
    }
    if let Some(ticket) = &asked.ticket {
        check_target(host, ticket, &ATTACHED_TICKET_TYPES)?;
        add(&mut change.tickets, ticket);
    }
    if let Some(pull) = &asked.pull {
        check_target(host, pull, &[PULL_TYPE])?;
        add(&mut change.pulls, pull);
    }
    if let Some(task) = asked.task {
        check_target(host, &task, &TASK_TYPES)?;
        change.task = Some(task);
    }
    if let Some(suite) = asked.suite {
        refuse_v1(&path, &change, "a suite")?;
        check_target(host, &suite, &[SUITE_TYPE])?;
        change.suite = Some(suite);
    }
    change.route = asked.route.or(change.route);
    if let Some(head) = asked.head {
        change.head = Some(crate::fill::full_head(host, &path, &change.mount, head)?);
    }
    let change = touch(host, change);
    lines.push(line(&path, &blob, &change));
    board::put(host, &lines)?;
    Ok(json!({"path": path, "records": records.len()}))
}

/// The plan record the change at `path` names as its plan, its blob, or
/// `changes::attach::no_plan` when it names none that Board reads.
fn current_plan(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
) -> Result<(String, crate::records::PlanRecord, String), PluginError> {
    let found = match &change.plan {
        Some(plan) => plan_at(host, plan)?.map(|(record, blob)| (plan.clone(), record, blob)),
        None => None,
    };
    found.ok_or_else(|| {
        refusal(
            "changes::attach::no_plan",
            format!(
                "the change at {path} names no plan record to keep the reference; write its plan \
                 with `board changes plan --path {path}`, then attach it again"
            ),
            [("path", json!(path))],
        )
    })
}

/// `changes::change::not_migrated` for a v1 change, which holds no `what`.
pub(crate) fn refuse_v1(path: &str, change: &ChangeRecord, what: &str) -> Result<(), PluginError> {
    if !change.v1 {
        return Ok(());
    }
    Err(refusal(
        "changes::change::not_migrated",
        format!(
            "the change at {path} is a {}, which holds no {what}; rewrite it as a {} with `board \
             changes migrate --apply true`, then try again",
            crate::CHANGE_V1,
            crate::CHANGE_TYPE
        ),
        [("path", json!(path))],
    ))
}

/// `changes::phase::final` for a change in `phase`, saying `why`.
pub(crate) fn final_phase(path: &str, phase: &str, why: String) -> PluginError {
    refusal(
        "changes::phase::final",
        why,
        [("path", json!(path)), ("phase", json!(phase))],
    )
}

pub(crate) fn advance(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let AdvanceInput { path, over_limit } = PluginError::read_input(PLUGIN, "advance", input)?;
    // The sync writes before the change is read, so a change it ended reads
    // as ended. Each refusal after it says what it ended, since that stays.
    let stale = sync_if_stale(host);
    let named = |mut error: PluginError| {
        if !stale.ended.is_empty() {
            error.fields.insert("synced".to_owned(), json!(stale.ended));
        }
        if !stale.warnings.is_empty() {
            error
                .fields
                .insert("warnings".to_owned(), json!(stale.warnings));
        }
        error
    };
    let filled = crate::fill::missing(host, &path).map_err(named)?;
    // Each refusal after the fill says what the fill wrote, since that
    // write stays.
    let advanced =
        advance_filled(host, &path, over_limit.as_deref(), &filled).map_err(|mut error| {
            if !filled.is_empty() {
                error.fields.insert("filled".to_owned(), json!(filled));
            }
            named(error)
        })?;
    Ok(to_value(with_sync(advanced, stale)))
}

/// `advanced` with what the sync that ran first did, when one ran.
fn with_sync(advanced: Advanced, stale: Stale) -> Advanced {
    Advanced {
        synced: stale.ran.then_some(stale.ended),
        warnings: stale.warnings,
        ..advanced
    }
}

/// What `advance` does once the fill has run, which `filled` names.
fn advance_filled(
    host: &dyn Host,
    path: &str,
    over_limit: Option<&str>,
    filled: &[String],
) -> Result<Advanced, PluginError> {
    let path = path.to_owned();
    let (mut change, blob) = read(host, &path)?;
    let phase = change.phase.clone();
    if phase == DONE {
        return Ok(already_done(path, &change));
    }
    if is_final(&phase) {
        return Err(final_phase(
            &path,
            &phase,
            format!(
                "the change at {path} is {phase}, which has no next phase; list the open changes \
                 with `board changes open`, or start one with `board changes start`"
            ),
        ));
    }
    if phase == PAUSED {
        return Err(refusal(
            "changes::phase::paused",
            format!(
                "the change at {path} is paused, which has no gate; resume it with `board \
                 changes resume --path {path}`"
            ),
            [("path", json!(path)), ("phase", json!(phase))],
        ));
    }
    let observed = observe(host, &path, &change)?;
    if let (Some(stop), Some(flow)) = (&change.stop, &observed.flow)
        && holds(flow, &phase, stop)
    {
        return Err(stop_reached(&path, &phase, stop));
    }
    let mut missing: Vec<Check> = (gate(&observed).into_iter())
        .filter(Check::blocking)
        .collect();
    crate::fill::name_task(host, &observed, &mut missing)?;
    if let Some(first) = missing.first() {
        let said: Vec<String> = (missing.iter())
            .map(|found| {
                let remedy = found.remedy.as_deref().unwrap_or_default();
                format!("{}: {} ({remedy})", found.check, found.detail)
            })
            .collect();
        let names: Vec<&str> = missing.iter().map(|found| found.check.as_str()).collect();
        let remedies: Vec<&str> = (missing.iter())
            .map(|found| found.remedy.as_deref().unwrap_or_default())
            .collect();
        return Err(refusal(
            first.code,
            format!(
                "the {phase} gate of {path} is unmet: {}; run `board changes next --path \
                 {path}` for the next step",
                said.join("; ")
            ),
            [
                ("path", json!(path)),
                ("phase", json!(phase)),
                ("missing", json!(names)),
                ("remedies", json!(remedies)),
            ],
        ));
    }
    let to = (observed.flow.as_ref())
        .and_then(|flow| flow.after(&phase))
        .map(str::to_owned);
    let Some(to) = to else {
        return Err(final_phase(
            &path,
            &phase,
            format!("the change at {path} has no next phase"),
        ));
    };
    if to == DONE {
        // An open task the plan does not close at merge refuses the move
        // before GitHub is read, as `sync` leaves such a change owed.
        let tasks = at_merge(host, &path, &change)?;
        refuse_owed(&path, &phase, &tasks)?;
        if require_merged(host, &path, &mut change)? {
            // The tasks close before the change is written as done, so a
            // refusal leaves it in its phase and a rerun closes the rest.
            close_at_merge(host, &path, &phase, &tasks.closes, &advance_command(&path))?;
        } else {
            refuse_unmerged(&path, &phase, &tasks)?;
        }
    }
    change.phase.clone_from(&to);
    let mut limit = None;
    if to == BUILD {
        let moving = Move {
            over: over_command("advance", &path),
            reason: over_limit,
            days: active_days(host)?,
        };
        limit = admit(host, &path, &mut change, kind_of(host, &path)?, &moving)?;
    }
    let change = touch(host, change);
    write(host, &path, &blob, &change)?;
    Ok(Advanced::from(Moved {
        path,
        from: phase,
        to,
        warning: limit,
        filled: filled.to_vec(),
    }))
}

/// The command that moves the change at `path` on.
fn advance_command(path: &str) -> String {
    format!("board changes advance --path {path}")
}

/// The command that moves the change at `path` into build past the WIP
/// limit, recording why.
fn over_command(capability: &str, path: &str) -> String {
    format!("board changes {capability} --path {path} --over_limit '<why>'")
}
