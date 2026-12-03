//! Which records count as given by the owner, and which checks ask.

use board_ops::signed_rounds::SignedRounds;
use serde_json::{Map, Value};

use super::{DECISION_TYPE, Observed, Status, objects};
use crate::flow::{self, Kind as CheckKind};

/// Whether `each` counts what the owner gave: a waivable check, an
/// understanding sign-off, a mockups check, or a `records` check whose
/// `where` names `owner_signed`.
pub(super) fn owner_check(each: &flow::Check) -> bool {
    let signed = (each.conditions.as_ref()).is_some_and(|rules| rules.owner_signed == Some(true));
    each.waivable == Some(true)
        || signed
        || matches!(
            each.kind.known(),
            Some(CheckKind::Understood | CheckKind::Mockups)
        )
}

/// Whether owner checks count the answer or decision at `path`: an approved
/// round names it with the digest of its current content. A signed
/// `changes.approve` covers no answer, since its statement shows none of the
/// answer's typed fields; owner-approval, and any other check
/// `kinds::owners_judged` judges such as flow-authoring's owner-confirms,
/// counts it on its own as the owner's approval of the plan. `by.person`
/// and `written_by` are claims any writer can make, so no owner check reads
/// them.
// owed: /rules/board/signing-optional-replan-after-signed-rounds - count an unsigned answer only while signing is off, in the rebased signing-optional change
pub(crate) fn owner_gave(observed: &Observed, path: &str) -> bool {
    observed.covered.contains(path)
}

/// The attached decisions the owner signed, by path.
pub(crate) fn signed_decisions(
    observed: &Observed,
) -> impl Iterator<Item = (&str, &Map<String, Value>)> {
    (observed.records.of_type(DECISION_TYPE)).filter(|(path, _)| owner_gave(observed, path))
}

/// The `detail` and remedy `said` of the check `each`, each naming whether
/// the board's signed rounds are on when `each` is a missing owner check and
/// observe read the state, so the reader knows which records count. A check
/// missing only because the plan gives no typed answer is the agent's, and
/// says nothing of the state.
pub(super) fn stated(
    observed: &Observed,
    each: &flow::Check,
    status: Status,
    detail: String,
    said: String,
) -> (String, String) {
    let Some(reading) = observed.signed_rounds.as_ref() else {
        return (detail, said);
    };
    let agents = !super::left_out(observed, each).is_empty();
    if status != Status::Missing || !owner_check(each) || agents {
        return (detail, said);
    }
    if observed.rounds_ask_nothing && super::kinds::answers_count(each) {
        return (detail, only_approve(observed, reading));
    }
    let state = if reading.on { "on" } else { "off" };
    let detail = format!(
        "{detail}; signed rounds are {state} in this board: {}",
        crate::signed_rounds::why(reading)
    );
    let counts = if reading.on {
        "only an answer or a decision that a round the owner signed names counts, or a signed \
         changes.approve for the plan"
    } else {
        "an attached answer whose written_by or by.person is set, or a decision whose by.person \
         is set, also counts without a round"
    };
    let said = format!(
        "{said} Signed rounds are {state} in this board, so {counts}; `board changes \
         signed-rounds` shows why."
    );
    (detail, said)
}

/// The remedy of a missing check that counts the owner's approval of the
/// plan when `changes round` asks nothing for this board's records but the
/// sending effect `reading` was taken in reads it on: only the owner's
/// Touch ID approval through `changes.approve` can count.
fn only_approve(observed: &Observed, reading: &SignedRounds) -> String {
    let sending = reading.sending.as_deref().unwrap_or("github merge");
    format!(
        "Only the owner can provide this. The owner's signed-rounds file lists another board \
         and not this one, so `board changes round` asks the owner nothing for this board's \
         records, while `board {sending}` reads every board on and counts only what the owner \
         signed. Only the owner's Touch ID approval of the current plan counts here: run \
         `board call changes.approve --path {}` and approve the effect it names; `board changes \
         signed-rounds` shows why.",
        observed.path
    )
}

/// What a missing owner check's detail adds when Board could not read the
/// owner's rounds: why, so the reader fixes the board rather than ask again.
pub(crate) fn rounds_unread(observed: &Observed) -> String {
    (observed.covered_unread.as_ref()).map_or_else(String::new, |why| {
        format!("; Board could not read the owner's rounds: {why}")
    })
}

/// The option of `question` whose `id` is `choice`, when the question gives
/// that id to one option only. A question that repeats an option id has no
/// chosen option, so no gate reads one option while the owner's round shows
/// another.
pub(crate) fn option_of<'a>(
    question: &'a Map<String, Value>,
    choice: &str,
) -> Option<&'a Map<String, Value>> {
    if repeated_option(question).is_some() {
        return None;
    }
    objects(question, "options")
        .find(|option| option.get("id").and_then(Value::as_str) == Some(choice))
}

/// The first option id `question` gives to more than one option.
pub(crate) fn repeated_option(question: &Map<String, Value>) -> Option<&str> {
    let ids: Vec<&str> = (objects(question, "options"))
        .filter_map(|option| option.get("id")?.as_str())
        .collect();
    (ids.iter().enumerate())
        .find(|(at, id)| ids[..*at].contains(id))
        .map(|(_, id)| *id)
}
