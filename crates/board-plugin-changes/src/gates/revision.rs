//! Which revision of the change's plan each owner approval approved, and
//! whether the current plan differs from it in substance.
//!
//! Only an explicit approval of the plan counts, and it names the revision
//! it approves in a typed field: a decision whose refs name the change and
//! whose `decides` names a revision; an answer whose chosen option, in a
//! `plans/question/v2` blocking the change, names a revision in its
//! `approves`; or a Touch ID approval of the revision it signed. The
//! signature that covers the decision or answer must bind that revision.
//! Any other decision or answer approves nothing, whatever its text says.
//! An approval of a revision Board no longer reads lapses. The plan
//! differs in substance when its typed answers differ (a `gates` answer
//! left out reads as none), the text of its Outcome, Out of scope, UX,
//! Data or Gate changes section differs once runs of whitespace are
//! collapsed, or its `paths` add a path that is not a test, doc or
//! CHANGELOG path (`amend::kind`); anything else is routine.

use serde_json::{Map, Value};

use super::kinds::{ANSWER_TYPE, answers_count, meets};
use super::typed::{binds, meant, revision_of};
use super::{Approval, Observed};
use crate::flow::{self, Where};

pub(crate) mod carried;
mod differences;

use differences::differences;

/// The id of the option that approves the plan in the question `changes
/// ask` files.
pub(crate) const APPROVE: &str = "approve";
/// What a detail names the owner's Touch ID approval by.
pub(crate) const TOUCH_ID: &str = "Touch ID";

/// One revision of the change's plan: its path, its record as Board holds
/// it, and its text, none when Board reads no text for it. For a plan kept
/// in a repository file, `file_text` is the text of the blob its record
/// names, none when git cannot read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Revision {
    pub(crate) path: String,
    pub(crate) record: Map<String, Value>,
    pub(crate) text: Option<String>,
    pub(crate) file_text: Option<String>,
}

impl Revision {
    /// The plan text an approval is judged against: for a record that names
    /// a file, the text of its blob and never the note its `text` holds;
    /// for any other, its text.
    pub(crate) fn judged(&self) -> Option<&str> {
        if self.record.contains_key("file") {
            self.file_text.as_deref()
        } else {
            self.text.as_deref()
        }
    }
}

/// Where one approval stands against the current plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// It approved the current revision.
    Current,
    /// It approved an earlier revision, and the current plan changes only
    /// the routine parts `changed` since.
    Routine {
        revision: String,
        changed: Vec<String>,
    },
    /// It approved an earlier revision, and the current plan changes the
    /// parts `changed`, which the approval covers; `paths` are the added
    /// paths among them that are not test, doc or CHANGELOG paths, and
    /// `gated` says whether its `gates` answer or Gate changes section is
    /// among them.
    Lapsed {
        revision: String,
        changed: Vec<String>,
        paths: Vec<String>,
        gated: bool,
    },
    /// It approved a revision Board no longer reads, `named` as a detail
    /// names it.
    Gone { named: String },
}

impl Standing {
    /// Whether the approval still counts.
    pub(crate) fn counts(&self) -> bool {
        !matches!(self, Self::Lapsed { .. } | Self::Gone { .. })
    }

    /// Whether the approval lapsed in a way a later phase still judges:
    /// the current plan added a path that is not a test, doc or CHANGELOG
    /// path, or changed its `gates` answer or its Gate changes section.
    pub(crate) fn lapsed_after_plan(&self) -> bool {
        matches!(self, Self::Lapsed { paths, gated, .. } if *gated || !paths.is_empty())
    }
}

/// The revision the owner's decision or answer `body`, at `path`, approves,
/// the one helper both routes go through. A decision approves the revision
/// its `decides` names exactly, as a `<change>/plans/<id>` record or its
/// `.md` file. An answer approves the revision its chosen option's
/// `approves` names exactly, when its question is attached and blocks the
/// change. Where the check counts only what the owner signed (`signed`),
/// either counts only when the signature that covers it binds that revision
/// (`typed::binds`); a carried check judging whether an unsigned approval
/// lapsed reads the revision without one. Any other decision or answer
/// approves nothing, whatever its text names.
pub(crate) fn approved(
    observed: &Observed,
    path: &str,
    body: &Map<String, Value>,
    answer: bool,
    signed: bool,
) -> Option<String> {
    let revision = if answer {
        let question = body.get("question").and_then(Value::as_str)?;
        let (_, asked) = observed.records.get(question)?;
        if asked.get("blocks").and_then(Value::as_str) != Some(observed.path.as_str()) {
            return None;
        }
        revision_of(observed, meant(observed, body).approves?, false)?
    } else {
        revision_of(observed, body.get("decides").and_then(Value::as_str)?, true)?
    };
    (!signed || binds(observed, path, &revision)).then_some(revision)
}

/// Where an approval of `revision` stands against the current plan.
fn standing(observed: &Observed, revision: String) -> Standing {
    if observed.change.plan.as_deref() == Some(revision.as_str()) {
        return Standing::Current;
    }
    let revisions = observed.revisions.as_deref().unwrap_or_default();
    let Some(earlier) = (revisions.iter())
        .find(|each| each.path == revision)
        .filter(|each| each.judged().is_some())
    else {
        return Standing::Gone {
            named: short(observed, &revision).to_owned(),
        };
    };
    let current = current(observed);
    if let Some(blob) = unread_file(&current) {
        // Board cannot tell what the current plan changes, so the approval
        // lapses, after plan too.
        return Standing::Lapsed {
            revision,
            changed: vec![format!(
                "its plan file, whose blob {blob} Board cannot read in the mounted repository"
            )],
            paths: Vec::new(),
            gated: true,
        };
    }
    let found = differences(&observed.change.mount, earlier, &current);
    if found.substance.is_empty() {
        Standing::Routine {
            revision,
            changed: found.routine,
        }
    } else {
        Standing::Lapsed {
            revision,
            changed: found.substance,
            paths: found.paths,
            gated: found.gated,
        }
    }
}

/// The current revision: the one the change names, as Board listed it, or
/// else the plan text and answers the gate read.
fn current(observed: &Observed) -> Revision {
    let named = observed.change.plan.clone().unwrap_or_default();
    let revisions = observed.revisions.as_deref().unwrap_or_default();
    (revisions.iter().find(|each| each.path == named).cloned()).unwrap_or_else(|| {
        let mut record = Map::new();
        record.insert(
            "answers".to_owned(),
            serde_json::to_value(observed.answers).unwrap_or_default(),
        );
        Revision {
            path: named,
            record,
            text: observed.plan.clone(),
            file_text: None,
        }
    })
}

/// The blob a revision kept in a file names, when Board read no text for
/// it.
fn unread_file(revision: &Revision) -> Option<&str> {
    let file = revision.record.get("file")?;
    if revision.judged().is_some() {
        return None;
    }
    Some(file.get("blob").and_then(Value::as_str).unwrap_or("named"))
}

/// `items` joined as a reader lists them: `a`, `a and b`, `a, b and c`.
pub(crate) fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// `revision` as a detail names it, relative to the change.
fn short<'a>(observed: &Observed, revision: &'a str) -> &'a str {
    (revision.strip_prefix(observed.path.as_str()))
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(revision)
}

/// How a detail says where the approval `by` is: in the record that holds
/// it, or with Touch ID.
fn source(by: &str) -> String {
    if by == TOUCH_ID {
        "with Touch ID".to_owned()
    } else {
        format!("in {by}")
    }
}

/// The `where` of a check that names none.
pub(super) const NONE: Where = Where {
    at_head: None,
    values: None,
    no_findings: None,
    owner_signed: None,
    refs: None,
    unchanged_by: None,
};

/// Each attached record of the check's type, and for a check that counts
/// the owner's answers each such answer, that meets its `where` at `head`,
/// by path, with whether it is an answer. Such a check counts only a
/// decision that approves the plan explicitly.
pub(super) fn meeting<'a>(
    observed: &'a Observed,
    each: &'a flow::Check,
    rules: &'a Where,
    head: Option<&'a str>,
) -> impl Iterator<Item = (&'a str, &'a Map<String, Value>, bool)> {
    let kind = each.record_type.as_deref().unwrap_or_default();
    let owners = answers_count(each);
    let signed = rules.owner_signed == Some(true);
    let answers = owners.then(|| observed.records.of_type(ANSWER_TYPE));
    (observed.records.of_type(kind))
        .filter(move |(path, body)| meets(observed, path, body, rules, head, false))
        .filter(move |(path, body)| {
            !owners || approved(observed, path, body, false, signed).is_some()
        })
        .map(|(path, body)| (path, body, false))
        .chain(
            (answers.into_iter().flatten())
                .filter(move |(path, body)| meets(observed, path, body, rules, head, true))
                .map(|(path, body)| (path, body, true)),
        )
}

/// Where each approval a check that counts the owner's answers reads
/// stands against the current plan, by the record that holds it or
/// [`TOUCH_ID`]: each record that meets its `where`, and the owner's Touch
/// ID approval.
pub(super) fn approvals(
    observed: &Observed,
    each: &flow::Check,
    rules: &Where,
    head: Option<&str>,
) -> Vec<(String, Standing)> {
    let signed = rules.owner_signed == Some(true);
    let mut judged: Vec<(String, Standing)> = meeting(observed, each, rules, head)
        .filter_map(|(path, body, answer)| {
            let revision = approved(observed, path, body, answer, signed)?;
            Some((path.to_owned(), standing(observed, revision)))
        })
        .collect();
    if let Approval::Signed { revision, .. } = &observed.approval {
        let standing = standing(observed, revision.clone());
        judged.push((TOUCH_ID.to_owned(), standing));
    }
    judged
}

/// What a missing check that counts the owner's answers says when no
/// approval lapsed: the explicit approvals it counts, with why Board could
/// not read the Touch ID approval.
pub(super) fn unmet(observed: &Observed) -> String {
    let path = &observed.path;
    let plan = (observed.change.plan.clone()).unwrap_or_else(|| format!("{path}/plans/<id>"));
    let unread = match &observed.approval {
        Approval::Unread(refusal) => format!(
            "; Board could not read that approval: {} {}",
            refusal.code.as_str(),
            refusal.message
        ),
        Approval::None | Approval::Signed { .. } => String::new(),
    };
    let rounds = super::rounds_unread(observed);
    format!(
        "no plans/decision/v1 whose refs name {path} and whose decides names a revision of the \
         plan, such as {plan}, is attached, nor an answer whose chosen option, in an attached \
         question blocking {path}, names a revision of the plan in its approves, as the question \
         `board changes ask` files does, that a round the owner signed names with its current \
         content and binds, nor the owner's Touch ID approval of changes.approve for the current \
         plan{unread}{rounds}"
    )
}

/// What a passing owner-approval check says of the approvals that count,
/// each by the record that holds it: nothing when one approved the current
/// revision, else that the newest earlier one still counts and what
/// changed since.
pub(crate) fn passed(observed: &Observed, counted: &[(String, Standing)]) -> String {
    if counted.iter().any(|(_, each)| *each == Standing::Current) {
        return String::new();
    }
    let routine = (counted.iter())
        .filter_map(|(by, each)| match each {
            Standing::Routine { revision, changed } => Some((by, revision, changed)),
            _ => None,
        })
        .max_by(|one, other| one.1.cmp(other.1));
    routine.map_or_else(String::new, |(by, revision, changed)| {
        let (revision, by) = (short(observed, revision), source(by));
        if changed.is_empty() {
            format!(
                "the owner approved {revision} {by}, and the current plan changes nothing that \
                 needs a new approval"
            )
        } else {
            format!(
                "the owner approved {revision} {by}, and the current plan changes only {} since, \
                 which needs no new approval",
                listed(changed)
            )
        }
    })
}

/// What a missing owner-approval check says when approvals lapsed: each
/// revision approved and what the current plan changes of it, newest
/// first, and how to ask the owner again; none when none lapsed.
pub(crate) fn lapsed(observed: &Observed, judged: &[(String, Standing)]) -> Option<String> {
    let mut said: Vec<(&str, String)> = Vec::new();
    for (by, each) in judged {
        let (key, sentence) = match each {
            Standing::Lapsed {
                revision, changed, ..
            } => (
                revision.as_str(),
                format!(
                    "the owner approved {} {}, and the current plan changes {}",
                    short(observed, revision),
                    source(by),
                    listed(changed)
                ),
            ),
            Standing::Gone { named } => (
                named.as_str(),
                format!(
                    "the owner approved {named} {}, which Board can no longer read",
                    source(by)
                ),
            ),
            _ => continue,
        };
        if !said.iter().any(|(each, _)| *each == key) {
            said.push((key, sentence));
        }
    }
    if said.is_empty() {
        return None;
    }
    said.sort_by(|one, other| other.0.cmp(one.0));
    let sentences: Vec<String> = said.into_iter().map(|(_, sentence)| sentence).collect();
    Some(format!(
        "{}; ask the owner again with the question `board changes ask` files, or with `board \
         changes approve` and Touch ID",
        sentences.join("; ")
    ))
}

/// What a missing owner-approval check says when Board refused to list
/// the plan's revisions.
pub(crate) fn unlisted(observed: &Observed, refusal: &str) -> String {
    format!(
        "Board could not list the revisions of the plan of {}, so it cannot tell which one the \
         owner approved: {refusal}",
        observed.path
    )
}
