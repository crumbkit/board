//! The `signed-approval` check a change's gate holds in a sending effect,
//! `github push`, `pr-create` or `merge`, while the board's signed rounds
//! read on, which in such an effect they do whenever the owner's file lists
//! any board or cannot be trusted. It holds whatever checks the change's
//! flow declares, so a change on a flow with no owner check, such as the
//! shipped `small` flow, one reflowed to it, or one on a stored flow version
//! without owner-approval, cannot merge without the owner's signature.
//!
//! It passes only when the owner signed an approval of the change's current
//! plan revision, through a round that covers his approving answer or
//! decision or with Touch ID through `changes.approve`, or of an earlier
//! revision the plan phase's lapse rules keep (`revision::Standing`).

use std::sync::LazyLock;

use serde_json::json;

use super::carried::signed_only;
use crate::flow;
use crate::gates::{Check, Observed, interpret};

/// The check's id, which `next` and `github merge` name.
pub(crate) const ID: &str = "signed-approval";

/// The check, as the development flow's plan phase declares owner-approval:
/// the owner's signed approval of a revision of the plan.
static CHECK: LazyLock<flow::Check> = LazyLock::new(|| {
    serde_json::from_value(json!({
        "id": ID,
        "kind": "records",
        "actor": "owner",
        "type": "plans/decision/v1",
        "where": {"owner_signed": true, "refs": ["plan", "change"]},
    }))
    .expect("the check is a constant that the gate tests read")
});

/// The check, for observe to learn what it reads.
pub(crate) fn check() -> &'static flow::Check {
    &CHECK
}

/// The `signed-approval` check, judged as the plan phase judges
/// owner-approval, when the gate runs in a sending effect that reads on;
/// none otherwise.
pub(crate) fn checks(observed: &Observed) -> Vec<Check> {
    if !signed_only(observed) {
        return Vec::new();
    }
    interpret(observed, std::slice::from_ref(check()))
}
