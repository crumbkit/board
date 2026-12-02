//! What to do when a check is missing: the flow's `remedy` for it, or else
//! its kind's own, with the placeholders filled.
//!
//! A flow's instructions and remedies may name `{change}`, `{name}`,
//! `{mount}`, `{repo}`, `{plan}`, `{head}`, `{suite}`, `{draft}` and
//! `{board}`. A placeholder with no value, such as `{head}` before a head
//! is recorded, is left out: the text loses it, an inline code span left
//! empty goes with it, runs of spaces become one, and no space is left
//! before punctuation. Any other text in braces stays as it is.

use std::sync::LazyLock;

use board_plugin::shape::Record;
use regex::Regex;

use super::kinds::answers_count;
use super::{Observed, pattern};
use crate::change::name_in;
use crate::flow::{self, Actor, Field, Kind};

/// A placeholder: a lowercase word in braces.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\{([a-z]+)\}"));
/// What leaving a placeholder out can leave behind: an empty code span, a
/// run of spaces, or a space before punctuation.
static EMPTY_CODE: LazyLock<Regex> = LazyLock::new(|| pattern(r"``"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| pattern(r" {2,}"));
static BEFORE_PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| pattern(r" ([.,;:)])"));

/// Each placeholder and its value, none when it has none.
pub(crate) type Values = [(&'static str, Option<String>); 9];
/// The placeholders Board fills, in the order `values` gives them.
pub(crate) const PLACEHOLDERS: [&str; 9] = [
    "change", "name", "mount", "repo", "plan", "head", "suite", "draft", "board",
];

/// The words `text` names in braces as placeholders, known or not.
pub(crate) fn placeholders(text: &str) -> impl Iterator<Item = String> + '_ {
    (PLACEHOLDER.captures_iter(text)).map(|captures| captures[1].to_owned())
}

/// The known placeholders `text` names that have no value in `values`.
pub(crate) fn unfilled(text: &str, values: &Values) -> Vec<String> {
    (placeholders(text))
        .filter(|word| {
            values
                .iter()
                .any(|(name, value)| name == word && value.is_none())
        })
        .collect()
}

/// The placeholders' values for the change `observed` reads.
///
/// `{draft}` is the name of the first attached `changes/flow/v1`, a flow
/// the change drafts, and `{board}` the board's root.
pub(crate) fn values(observed: &Observed) -> Values {
    let change = &observed.change;
    let draft = (observed.records.of_type(flow::Flow::TYPE))
        .find_map(|(_, body)| Some(body.get("name")?.as_str()?.to_owned()));
    let [change_, name, mount, repo, plan, head, suite, draft_, board] = PLACEHOLDERS;
    [
        (change_, Some(observed.path.clone())),
        (name, Some(name_in(&observed.path).to_owned())),
        (mount, Some(change.mount.clone())),
        (
            repo,
            Some(name_in(&change.mount).to_owned()).filter(|repo| !repo.is_empty()),
        ),
        (plan, change.plan.clone()),
        (head, change.head.clone()),
        (suite, observed.suite.clone()),
        (draft_, draft),
        (board, observed.board.clone()),
    ]
}

/// `text` with each placeholder replaced by its value, and each with no
/// value left out cleanly.
pub(crate) fn fill(text: &str, values: &Values) -> String {
    let mut left_out = false;
    let filled = PLACEHOLDER.replace_all(text, |captures: &regex::Captures<'_>| {
        let word = &captures[1];
        match values.iter().find(|(name, _)| *name == word) {
            Some((_, Some(value))) => value.clone(),
            Some((_, None)) => {
                left_out = true;
                String::new()
            }
            None => captures[0].to_owned(),
        }
    });
    if !left_out {
        return filled.into_owned();
    }
    let tidied = EMPTY_CODE.replace_all(&filled, "");
    let tidied = SPACES.replace_all(&tidied, " ");
    BEFORE_PUNCTUATION
        .replace_all(&tidied, "$1")
        .trim()
        .to_owned()
}

/// What to do when `each` is missing: the flow's remedy, or else its kind's.
pub(crate) fn of(each: &flow::Check, values: &Values) -> String {
    let text = each.remedy.clone().unwrap_or_else(|| default(each));
    let mut said = fill(&text, values);
    if each.waivable == Some(true) {
        let waiver = format!(
            " The owner may waive this check with a plans/decision/v1 whose refs name \
             {{change}}#{id}, or with a plans/answer/v1 whose chosen option, in its attached \
             question, names {{change}}#{id}; attach the decision, or the answer and its \
             question, with `board changes attach --path {{change}} --ref <path>`, and ask the \
             owner to sign it with `board --personal changes round --records <path>`.",
            id = each.id
        );
        said.push_str(&fill(&waiver, values));
    }
    said
}

/// What to attach a record with.
/// What to do about a check that reads an answer the plan does not give.
pub(super) const ANSWER: &str = "Write the plan again with `board changes plan --path {change}` \
    and `answers` on stdin: `ux` is none or mockups, `data` is none or stored, and `lifecycle` is \
    none or record.";

const ATTACH: &str = "attach it with `board changes attach --path {change} --ref <path>`";

/// A kind's own remedy for `each`.
fn default(each: &flow::Check) -> String {
    let Some(kind) = each.kind.known() else {
        return "Update Board, or ask the owner whether to take the check out of the flow."
            .to_owned();
    };
    let ask = match each.actor {
        Some(Actor::Owner) => "Only the owner can provide this: ask the owner, then ",
        Some(Actor::Reviewer) => {
            "Only a reviewer can provide this: start one with `board review run`, then "
        }
        Some(Actor::Agent) | None => "",
    };
    let said = match kind {
        Kind::Sections => {
            "Write text under each heading the detail names and write the plan again with `board \
             changes plan --path {change}`."
                .to_owned()
        }
        Kind::Field => field(each.field),
        Kind::Records if answers_count(each) => "Ask the owner with the question `board \
             changes ask` files, which blocks {change} and whose `approve` option names its \
             current plan revision {plan}; only an answer choosing that option approves the \
             plan. Then attach the question and the owner's answer, each with `board changes attach --path \
             {change} --ref <path>`, and ask the owner to sign the answer with `board --personal \
             changes round --records <path>`. A plans/decision/v1 whose refs name {change} and \
             whose `decides` is the plan revision it approves, such as {plan}, also counts once \
             a round the owner signed names it. The owner's Touch ID approval of changes.approve \
             for the current plan also counts: run `board call changes.approve --path {change}` \
             and approve the effect it names."
            .to_owned(),
        Kind::Records => format!("{ask}write the record the detail describes and {ATTACH}."),
        Kind::Run => "Once CI has passed on {head}, record its check runs as a run of {suite} with \
             `board github ci --change {change}`, which also attaches the run. Or run {suite} on \
             {head} yourself, write the run with `board put`, and attach it with `board changes \
             attach --path {change} --ref <run>`. When the change names no suite, name one with \
             `board changes attach --path {change} --suite /suites/<name>`."
            .to_owned(),
        Kind::Paths => {
            "Write the plan again with its paths with `board changes plan --path {change}`, or \
             make the change's diff readable as the detail says."
                .to_owned()
        }
        Kind::Tasks => {
            "Finish each open task and close it with `board tasks done`, or drop it with \
             `board tasks drop`. When the change does a task's work, list the task's board path \
             under a `## Closes at merge` heading in the plan instead, and Board closes it when \
             the pull request merges. Each task listed there must be attached with `board \
             changes attach --path {change} --ref <task>`, or removed from the section."
                .to_owned()
        }
        Kind::Understood if each.rechecks.is_some() => format!(
            "{ask}ask the owner again, worded differently, the predict or edge questions of each \
             understanding check the detail names, and add them to its rechecks. Give each \
             recheck a `point`; a recheck that asks a missed point again takes the same `point`."
        ),
        Kind::Understood => format!(
            "{ask}run the understanding-check skill with the owner, {ATTACH}, and ask the owner to \
             sign, with `board --personal changes round`, a plans/decision/v1 whose refs name it."
        ),
        Kind::Mockups => format!(
            "{ask}list each mockup by URL or board path under ### Mockups in UX, with a ### \
             Neighbours list, and attach a plans/decision/v1 that names each in its urls or refs, \
             or a plans/answer/v1 and its plans/question/v1 whose chosen option names each, that \
             the owner signs with `board --personal changes round`; or start UX with No UI change \
             and a reason."
        ),
        Kind::Considered => {
            "Cite each surfaced record you build on in the plan's uses, list the rest in its \
             considered field with one line on why they do not apply, and write the plan again \
             with `board changes plan --path {change}`."
                .to_owned()
        }
        Kind::Obligations => {
            "Do the work each obligation names. Once the work is committed, delete each obligation \
             with `board rm <path> -m '<message naming the work>'`; merging the work does not \
             clear it. List an obligation the change leaves owed in the plan's owed field."
                .to_owned()
        }
        Kind::RulePaths => {
            "Revert the edits to the paths those rules list, or move the change to a flow that allows \
             them with `board changes reflow --path {change} --flow <flow>`."
                .to_owned()
        }
        Kind::PlannedRulePaths => {
            "Give the section this check reads what it needs in place of None, or narrow the \
             plan's paths with `board changes plan --path {change}`."
                .to_owned()
        }
        Kind::FlowValid => {
            "Fix each problem the detail names in the drafted flow, write it again with `board \
             put`, and keep it attached with `board changes attach --path {change} --ref \
             <draft>`."
                .to_owned()
        }
        Kind::Exists => format!(
            "{ask}write the record at {} with `board put`.",
            each.path.as_deref().unwrap_or("the path the check names")
        ),
        Kind::Covered => format!("{ask}write a report of the range the detail names and {ATTACH}."),
    };
    capitalised(&said)
}

/// A `field` check's remedy for the field it reads.
fn field(field: Option<Field>) -> String {
    match field {
        Some(Field::Task) => {
            "Add a task with `board tasks add` and set it with `board changes attach \
             --path {change} --task <path>`."
        }
        Some(Field::Route) => {
            "Set the route with `board changes attach --path {change} --route <route>`."
        }
        Some(Field::Head) => {
            "Commit, then record the head with `board changes attach --path {change} --head \
             <sha>`."
        }
        Some(Field::Plan) => "Write the plan with `board changes plan --path {change}`.",
        Some(Field::Tickets) => {
            "Record the ticket with `board jira ref` or `board github ref` and attach it \
             with `board changes attach --path {change} --ticket <path>`."
        }
        Some(Field::Pulls) => {
            "Draft the pull request with `board changes pr --path {change}` and open it with \
             `board github pr-create --change {change}`, which attaches it to the change. \
             Record one opened another way with `board github ref` and attach it with `board \
             changes attach --path {change} --pull <path>`."
        }
        None => "Add a field to the check in the flow.",
    }
    .to_owned()
}

/// `text` with its first letter in upper case.
fn capitalised(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests;
