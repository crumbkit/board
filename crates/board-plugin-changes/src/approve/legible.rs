//! What `changes.approve` checks before it asks the owner: that the owner
//! can read the answer the approval follows whole, and that the Touch ID
//! statement shows every typed field of the option it chose.

use board_ops::PluginError;
use serde_json::{Value, json};

use super::Binding;
use crate::gates::Observed;
use crate::gates::typed::{ANSWER_V2, is_question, meant};
use crate::refusal;
use crate::round::{Unbuilt, line_of};

/// `Ok` when the owner can read the attached answer at `answer` whole, as a
/// round shows it (`round::line_of`): its chosen option, its typed fields
/// and its words. The Touch ID statement names that answer and its chosen
/// option, so an answer too long to read, or one holding a character that
/// shows nothing or reorders the text, is refused with
/// `changes::approve::too_long` or `changes::approve::hidden_character`.
pub(super) fn legible(observed: &Observed, answer: &str) -> Result<(), PluginError> {
    let Some((_, body)) = observed.records.get(answer) else {
        return Ok(());
    };
    let question = (body.get("question").and_then(Value::as_str))
        .and_then(|question| observed.records.get(question))
        .filter(|(kind, _)| is_question(kind))
        .map(|(_, asked)| asked);
    match line_of(ANSWER_V2, body, question) {
        Err(Unbuilt::TooLong { part, chars, most }) => Err(refusal(
            "changes::approve::too_long",
            format!(
                "the {part} of {answer} holds {chars} characters, more than the {most} the owner \
                 reads whole before Touch ID; ask a shorter question and approve its answer"
            ),
            [
                ("path", json!(answer)),
                ("chars", json!(chars)),
                ("most", json!(most)),
            ],
        )),
        Err(Unbuilt::Hidden { part, character }) => Err(refusal(
            "changes::approve::hidden_character",
            format!(
                "the {part} of {answer} holds {character}, a character that shows nothing or \
                 reorders the text around it; ask the question again without it"
            ),
            [("path", json!(answer)), ("character", json!(character))],
        )),
        _ => Ok(()),
    }
}

/// `Ok` when the Touch ID statement shows every typed field of the option
/// the answer at `answer` chose, beyond the revision it approves: the
/// statement lists the records it binds by path ([`Binding`]) but no
/// difference id, so an option that sets `clears`, or whose `refs` names a
/// record the statement does not list among them, is refused with
/// `changes::approve::unshown`. A signed approval counts only as the
/// owner's approval of the plan revision it names (owner-approval, and any
/// check that counts that approval, such as flow-authoring's
/// owner-confirms; `gates::kinds::owners_judged`), so this keeps the
/// statement from naming more than the owner reads; a round signs those
/// fields with each line in full.
pub(super) fn unshown(
    observed: &Observed,
    answer: &str,
    binding: Option<&Binding>,
) -> Result<(), PluginError> {
    let Some((_, body)) = observed.records.get(answer) else {
        return Ok(());
    };
    let meant = meant(observed, body);
    let listed = |path: &str| {
        binding.is_some_and(|binding| binding.bound.iter().any(|each| each.path == path))
    };
    let field = if meant.clears.is_empty() {
        meant.refs.iter().find(|path| !listed(path)).map(|_| "refs")
    } else {
        Some("clears")
    };
    let Some(field) = field else {
        return Ok(());
    };
    Err(refusal(
        "changes::approve::unshown",
        format!(
            "the option {answer} chose sets {field}, which the Touch ID statement of \
             changes.approve does not show the owner; ask the owner to sign the answer in a round \
             with `board changes round --records {answer}`, or approve the plan through an answer \
             whose option sets only approves"
        ),
        [("path", json!(answer)), ("field", json!(field))],
    ))
}
