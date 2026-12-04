//! Whether a flow can run: a name other than `repos`, at least one phase,
//! each named once and none `done`, `dropped` or `paused`, every check of a kind Board knows, with
//! the parameters its kind needs, an id unique in the flow that matches
//! the shipped check of a process id it reuses, and `when`
//! patterns that are regular expressions, a stop at one of its phases, and
//! only known placeholders in its text. Each problem has a stable code.
//!
//! `start` and `reflow` refuse a flow with a problem, and the `flow-valid`
//! check reads a drafted flow the same way and also needs a remedy on each
//! check that an owner or a reviewer passes, so an unattended agent knows
//! how to ask.

use std::collections::BTreeSet;
use std::fmt;

use board_model::{BypassClass, BypassKind};
use board_ops::PluginError;
use board_plugin::shape::Open;
use regex::Regex;
use serde_json::json;

use super::{Actor, Check, Flow, Kind};
use crate::gates::remedy::placeholders;
use crate::records::{DONE, DROPPED, PAUSED};
use crate::refusal;

/// The name no flow may take: `/flows/repos/` holds the links that choose
/// a repository's flow, where that flow's versions would go.
const RESERVED_NAME: &str = "repos";

/// One thing wrong with a flow, its stable code, and the phase and check it
/// is in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    pub(crate) code: &'static str,
    pub(crate) phase: Option<String>,
    pub(crate) check: Option<String>,
    pub(crate) what: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(phase) = &self.phase {
            write!(formatter, "phase {phase}, ")?;
        }
        if let Some(check) = &self.check {
            write!(formatter, "check {check}: ")?;
        }
        write!(formatter, "{} ({})", self.what, self.code)
    }
}

/// The `when` patterns of `each` that are not regular expressions, with
/// why, as the gate compiles them.
fn bad_patterns(each: &Check) -> Vec<String> {
    let Some(when) = &each.when else {
        return Vec::new();
    };
    (when.section.iter().chain(when.section_not.iter()))
        .flatten()
        .filter_map(|(heading, text)| {
            let error = Regex::new(&format!("(?i){text}")).err()?;
            Some(format!(
                "its pattern {text} for the {heading} section is not a regular expression \
                 ({error}); correct it"
            ))
        })
        .collect()
}

/// The parameter a check of `kind` must name, or none when it needs none.
fn required(each: &Check, kind: Kind) -> Option<&'static str> {
    let (name, set) = match kind {
        Kind::Sections => ("sections", each.sections.is_some()),
        Kind::Field => ("field", each.field.is_some()),
        Kind::Records => ("type", each.record_type.is_some()),
        Kind::Understood => ("subject", each.subject.is_some()),
        Kind::RulePaths | Kind::PlannedRulePaths => ("rules", each.rules.is_some()),
        Kind::Exists => ("path", each.path.is_some()),
        _ => return None,
    };
    (!set).then_some(name)
}

/// The problems of `flow`, in its order. A `drafted` flow also needs a
/// remedy on each check whose actor is not the agent.
pub(crate) fn problems(flow: &Flow, drafted: bool) -> Vec<Problem> {
    let mut found = Vec::new();
    let whole = |code: &'static str, what: String| Problem {
        code,
        phase: None,
        check: None,
        what,
    };
    if flow.phases.is_empty() {
        found.push(whole(
            "changes::flow::no_phases",
            "the flow has no phases; give it at least one".to_owned(),
        ));
    }
    if flow.name == RESERVED_NAME {
        found.push(whole(
            "changes::flow::reserved_name",
            format!(
                "/flows/{RESERVED_NAME}/ holds the links that choose a repository's flow, so the \
                 versions of a flow named {RESERVED_NAME} would sit among them; name the flow \
                 otherwise"
            ),
        ));
    }
    let names = flow.names();
    let stop = flow.stop.phase();
    if stop != DONE && !names.iter().any(|name| name == stop) {
        found.push(whole(
            "changes::flow::stop_not_a_phase",
            format!(
                "the stop names the phase {stop}, which the flow lacks; name one of {} or done",
                names.join(", ")
            ),
        ));
    }
    let mut ids = BTreeSet::new();
    let mut phases = BTreeSet::new();
    for phase in &flow.phases {
        let at = |code: &'static str, check: Option<&str>, what: String| Problem {
            code,
            phase: Some(phase.name.clone()),
            check: check.map(str::to_owned),
            what,
        };
        if [DONE, DROPPED, PAUSED].contains(&phase.name.as_str()) {
            found.push(at(
                "changes::flow::reserved_phase",
                None,
                format!(
                    "{} is a state every change can reach, so no phase may take its name; \
                     rename the phase",
                    phase.name
                ),
            ));
        }
        if !phases.insert(phase.name.as_str()) {
            found.push(at(
                "changes::flow::duplicate_phase",
                None,
                "another phase of the flow has this name; give each phase its own".to_owned(),
            ));
        }
        found.extend(unknown_placeholders(&phase.instruction).map(|word| {
            at(
                "changes::flow::unknown_placeholder",
                None,
                format!("the instruction names the unknown placeholder {{{word}}}"),
            )
        }));
        for each in &phase.checks {
            found.extend(check_problems(&phase.name, each, drafted, &mut ids));
        }
    }
    found
}

/// The problems of the check `each` in the phase `phase`, whose id joins
/// `ids`, the ids seen so far.
fn check_problems<'a>(
    phase: &str,
    each: &'a Check,
    drafted: bool,
    ids: &mut BTreeSet<&'a str>,
) -> Vec<Problem> {
    let mut found = Vec::new();
    let at = |code: &'static str, check: Option<&str>, what: String| Problem {
        code,
        phase: Some(phase.to_owned()),
        check: check.map(str::to_owned),
        what,
    };
    let id = Some(each.id.as_str());
    if !ids.insert(each.id.as_str()) {
        found.push(at(
            "changes::flow::duplicate_check",
            id,
            "another check of the flow has this id".to_owned(),
        ));
    }
    match &each.kind {
        Open::Other(kind) => found.push(at(
            "changes::flow::unknown_kind",
            id,
            format!("the kind {kind} is not one this Board knows"),
        )),
        Open::Known(kind) => {
            if let Some(parameter) = required(each, *kind) {
                found.push(at(
                    "changes::flow::missing_parameter",
                    id,
                    format!("a check of kind {} needs {parameter}", kind.as_str()),
                ));
            }
        }
    }
    for why in bad_patterns(each) {
        found.push(at("changes::flow::bad_pattern", id, why));
    }
    let absent = each
        .when
        .iter()
        .flat_map(|when| when.absent.iter().map(|absent| &absent.path));
    let unchanged_by =
        (each.conditions.iter()).flat_map(|rules| rules.unchanged_by.iter().flatten());
    let texts = (each.remedy.iter().chain(each.path.iter()))
        .chain(each.rules.iter().flatten())
        .chain(absent)
        .chain(unchanged_by);
    for word in texts.flat_map(|text| unknown_placeholders(text)) {
        found.push(at(
            "changes::flow::unknown_placeholder",
            id,
            format!("it names the unknown placeholder {{{word}}}"),
        ));
    }
    if let Some(why) = reused(each) {
        found.push(at("changes::flow::reused_check", id, why));
    }
    let asks = each.actor.is_some_and(|actor| actor != Actor::Agent);
    if drafted && asks && each.remedy.is_none() {
        found.push(at(
            "changes::flow::no_remedy",
            id,
            "only the owner or a reviewer can pass it, and it has no remedy that tells \
             an unattended agent how to ask"
                .to_owned(),
        ));
    }
    found
}

/// Why `each` may not take its id, when a shipped flow's check has that id,
/// the bypass registry classes it process, and `each` differs from every
/// shipped check of that id in kind or actor, or counts only records the
/// owner signed where the shipped check does not. A bypass grant takes a
/// check's class from its id alone, so such a check, which may wait on the
/// owner, would class process. `when` decides only whether a check applies,
/// not who can pass it, and the stored versions of the shipped flows differ
/// in it, so it is not compared.
fn reused(each: &Check) -> Option<String> {
    let process = (board_model::BYPASS_GATES.iter()).any(|gate| {
        gate.kind == BypassKind::Check
            && gate.name == each.id
            && gate.class == BypassClass::Process
    });
    if !process {
        return None;
    }
    let signed = |check: &Check| {
        (check.conditions.as_ref()).is_some_and(|conditions| conditions.owner_signed == Some(true))
    };
    let shipped: Vec<Check> = (super::SHIPPED.iter())
        .filter_map(|(name, _)| super::shipped(name))
        .flat_map(|flow| flow.phases.into_iter().flat_map(|phase| phase.checks))
        .filter(|check| check.id == each.id)
        .collect();
    let same = |check: &Check| {
        check.kind == each.kind
            && check.actor.unwrap_or(Actor::Agent) == each.actor.unwrap_or(Actor::Agent)
            && (signed(check) || !signed(each))
    };
    if shipped.iter().any(same) {
        return None;
    }
    let what = |check: &Check| {
        format!(
            "of kind {} for the {}{}",
            kind_name(&check.kind),
            actor_name(check.actor.unwrap_or(Actor::Agent)),
            if signed(check) {
                " and counts only records the owner signed"
            } else {
                ""
            }
        )
    };
    let id = &each.id;
    let theirs = shipped.first().map_or_else(
        || format!("the bypass registry lists {id} as a planned check"),
        |check| format!("a shipped flow's check {id} is {}", what(check)),
    );
    Some(format!(
        "{theirs}, which a bypass grant classes process; this check takes its id but is \
         {ours}, so a grant would class it process too; give it its own id, or make it the \
         same as the shipped check",
        ours = what(each)
    ))
}

fn kind_name(kind: &Open<Kind>) -> &str {
    match kind {
        Open::Known(kind) => kind.as_str(),
        Open::Other(kind) => kind,
    }
}

const fn actor_name(actor: Actor) -> &'static str {
    match actor {
        Actor::Agent => "agent",
        Actor::Owner => "owner",
        Actor::Reviewer => "reviewer",
    }
}

/// The placeholders `text` names that Board does not fill.
fn unknown_placeholders(text: &str) -> impl Iterator<Item = String> + '_ {
    placeholders(text).filter(|word| !crate::gates::remedy::PLACEHOLDERS.contains(&word.as_str()))
}

/// `changes::flow::invalid` for the flow `flow`, which `by` chose, when it
/// has a problem.
pub(crate) fn refuse_invalid(flow: &Flow, by: &str) -> Result<(), PluginError> {
    let found = problems(flow, false);
    if found.is_empty() {
        return Ok(());
    }
    let said: Vec<String> = found.iter().map(ToString::to_string).collect();
    let codes: Vec<&str> = found.iter().map(|problem| problem.code).collect();
    Err(refusal(
        "changes::flow::invalid",
        format!(
            "{by} names the flow {}, which cannot run: {}; fix the flow, or name another",
            flow.name,
            said.join("; ")
        ),
        [
            ("flow", json!(flow.name)),
            ("problems", json!(said)),
            ("codes", json!(codes)),
        ],
    ))
}

/// `changes::mount::needs_repository` when `flow` has a check that reads a
/// repository's diff or check suite, which a change on the board itself,
/// `mount`, does not have.
pub(crate) fn refuse_without_repository(flow: &Flow, mount: &str) -> Result<(), PluginError> {
    let needing: Vec<&str> = (flow.phases.iter())
        .flat_map(|phase| &phase.checks)
        .filter(|each| {
            matches!(
                each.kind.known(),
                Some(Kind::Paths | Kind::Run | Kind::RulePaths | Kind::Covered)
            )
        })
        .map(|each| each.id.as_str())
        .collect();
    if needing.is_empty() {
        return Ok(());
    }
    Err(refusal(
        "changes::mount::needs_repository",
        format!(
            "the flow {} has checks that read a repository's diff or check suite ({}), and a \
             change on {mount}, the board itself, has no repository; name the repository's mount, \
             such as /repos/<name>, or a flow without those checks, such as flow-authoring",
            flow.name,
            needing.join(", ")
        ),
        [("flow", json!(flow.name)), ("checks", json!(needing))],
    ))
}
