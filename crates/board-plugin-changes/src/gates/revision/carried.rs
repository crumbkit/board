//! The owner-approval checks of earlier phases that a later phase's gate
//! carries, so an added path that is not a test, doc or CHANGELOG path, or
//! a changed `gates` answer or Gate changes section, brings the plan back
//! to the owner after plan.

use crate::flow::{self, Kind as CheckKind, Where};
use crate::gates::revision::{self, Standing};
use crate::gates::{Check, Observed, Status, interpret, kinds};

/// The phase's own checks `own`, then each carried check of the change's
/// phase that is missing.
pub(crate) fn after(observed: &Observed, mut own: Vec<Check>) -> Vec<Check> {
    let carried = carried(observed.flow.as_ref(), &observed.change.phase);
    own.extend(
        (interpret(observed, &carried).into_iter()).filter(|each| each.status == Status::Missing),
    );
    own
}

/// The checks of the phases of `flow` before `phase` that count the
/// owner's approval of the plan, such as the development flow's
/// `owner-approval`. A later phase's gate carries them, and each stops the
/// change only when an added path that is not a test, doc or CHANGELOG
/// path, or a changed `gates` answer or Gate changes section, lapsed the
/// approval ([`owners_judged`]).
pub(crate) fn carried(flow: Option<&flow::Flow>, phase: &str) -> Vec<flow::Check> {
    let Some(flow) = flow else {
        return Vec::new();
    };
    let Some(at) = flow.phases.iter().position(|each| each.name == phase) else {
        return Vec::new();
    };
    (flow.phases[..at].iter())
        .flat_map(|each| &each.checks)
        .filter(|each| each.kind.known() == Some(&CheckKind::Records) && kinds::answers_count(each))
        .cloned()
        .collect()
}

/// Whether `each` is a check that [`carried`] carries into the change's
/// phase, rather than one of the phase's own.
fn is_carried(observed: &Observed, each: &flow::Check) -> bool {
    !observed.checks().iter().any(|own| own.id == each.id)
        && (carried(observed.flow.as_ref(), &observed.change.phase).iter())
            .any(|carried| carried.id == each.id)
}

/// What a check that counts the owner's answers says, as
/// `kinds::owners_judged` judges it, or for a carried check: missing when
/// no approving record is attached at all, when no approval counts and at
/// least one approving record lapsed through an added path or a changed
/// `gates` answer or Gate changes section (`Standing::lapsed_after_plan`),
/// or when Board refused to list the plan's revisions. After plan, any
/// other lapse, such as an Outcome rewrite, is not judged.
///
/// An approval counts only when the owner signed it, but the lapse is judged
/// over every approving record, signed or not: a change past plan whose
/// approval no round covers yet keeps its phase, and still waits on the
/// owner once a later revision adds a path that lapses that approval. While
/// `github push`, `pr-create` or `merge` runs and the owner's file lists
/// any board ([`signed_only`]), only approvals the owner signed are judged,
/// so a change advanced on an unsigned approval cannot be sent.
pub(crate) fn owners_judged(
    observed: &Observed,
    each: &flow::Check,
) -> Option<Result<String, String>> {
    if !is_carried(observed, each) {
        return kinds::owners_judged(observed, each);
    }
    // Board cannot tell whether a revision lapsed the approval, so the
    // check fails closed and quotes the refusal.
    if let Err(refusal) = &observed.revisions {
        return Some(Err(revision::unlisted(observed, refusal)));
    }
    let rules = each.conditions.as_ref().unwrap_or(&revision::NONE);
    let judged = revision::approvals(observed, each, rules, None);
    let counts = judged.iter().any(|(_, standing)| standing.counts());
    let every = if signed_only(observed) {
        judged
    } else {
        let unsigned = Where {
            owner_signed: None,
            ..rules.clone()
        };
        revision::approvals(observed, each, &unsigned, None)
    };
    // With no approving record at all, signed or not, nothing can lapse, so
    // the change has no approval to carry: it waits on the owner as in plan.
    if every.is_empty() {
        return Some(Err(revision::unmet(observed)));
    }
    let judged_late: Vec<(String, Standing)> = (every.into_iter())
        .filter(|(_, standing)| standing.lapsed_after_plan())
        .collect();
    Some(match revision::lapsed(observed, &judged_late) {
        Some(lapsed) if !counts => Err(lapsed),
        _ => Ok(String::new()),
    })
}

/// Whether a carried check judges only approvals the owner signed: while
/// the call runs in a sending effect, `github push`, `pr-create` or `merge`,
/// and the board's signed rounds read on, which in such an effect they do
/// whenever the owner's file lists any board or cannot be trusted.
pub(crate) fn signed_only(observed: &Observed) -> bool {
    (observed.signed_rounds.as_ref()).is_some_and(|reading| reading.on && reading.sending.is_some())
}
