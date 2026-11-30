//! The records a round binds through an item: each record of a type an
//! owner check reads through an answer or a decision, found where the gates
//! find it, with the SHA-256 of the content the owner signed off.

use board_model::{Digest, LogicalPath};
use board_ops::{Host, PluginError};
use serde_json::{Map, Value};

use super::item::chosen;
use super::{Bound, digest};
use crate::board::get_text;
use crate::change::referenced;
use crate::gates::kinds::whole_paths;
use crate::gates::{DECISION_TYPE, UNDERSTANDING_TYPE, strings};

/// The record type of a revision of a change's plan.
const PLAN_TYPE: &str = "changes/plan/v1";

/// The types of the records a round binds when an item's record names one,
/// each with the fields later work adds without changing what the owner
/// signed off: the plan revision an approval approves, without the
/// `records` attaching adds; the understanding check a data sign-off reads,
/// without its rechecks; the flow draft an adoption reads; the eval an
/// adoption cites, without the `decision` that records the adoption; and
/// the mockup version an agreement names. Other records an item names, such
/// as the change itself or a task, change routinely and are bound by path.
const BOUND_TYPES: [(&str, &[&str]); 5] = [
    (PLAN_TYPE, &["records"]),
    (UNDERSTANDING_TYPE, &["rechecks"]),
    ("changes/flow/v1", &[]),
    ("evals/eval/v1", &["decision"]),
    ("artifacts/version/v1", &[]),
];

/// The records `holder` holds that the record `body` of type `kind` names,
/// of a type in [`BOUND_TYPES`], each with its digest; for a plan revision,
/// its text too, by the text's path and the SHA-256 of its bytes.
pub(crate) fn bound_of(
    holder: &dyn Host,
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> Result<Vec<Bound>, PluginError> {
    let named = named(kind, body, question);
    let held = referenced(holder, &named)?;
    let mut bound = Vec::new();
    for path in named {
        let Some((found, record)) = held.get(&path) else {
            continue;
        };
        let Some((_, unbound)) = BOUND_TYPES.iter().find(|(each, _)| each == found) else {
            continue;
        };
        let mut signed = record.clone();
        for field in *unbound {
            signed.remove(*field);
        }
        let text = (found == PLAN_TYPE)
            .then(|| record.get("text").and_then(Value::as_str))
            .flatten();
        bound.push(Bound {
            digest: digest(&signed),
            path,
        });
        if let Some(text) = text {
            let read = get_text(holder, text)?.unwrap_or_default();
            bound.push(Bound {
                path: text.to_owned(),
                digest: Digest::of(read.as_bytes()).to_string(),
            });
        }
    }
    Ok(bound)
}

/// The paths a gate may read through the record `body` of type `kind`, each
/// once in the order first named: a decision's `decides`, `refs` and `urls`,
/// and each path its text names whole; for an answer, each path the chosen
/// option of its `question` names whole, as the gates find them
/// (`gates::kinds::names_whole`). A path to a plan's `.md` text names the
/// revision record beside it too. Only paths Board can parse count; a URL
/// names no record.
fn named(
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> Vec<String> {
    let mut given: Vec<String> = if kind == DECISION_TYPE {
        let text = body.get("decision").and_then(Value::as_str);
        (body.get("decides").and_then(Value::as_str).into_iter())
            .chain(strings(body, "refs"))
            .chain(strings(body, "urls"))
            .map(str::to_owned)
            .chain(text.map_or_default(whole_paths))
            .collect()
    } else {
        whole_paths(chosen(body, question).unwrap_or_default())
    };
    let records: Vec<String> = (given.iter())
        .filter_map(|path| Some(path.strip_suffix(".md")?.to_owned()))
        .collect();
    given.extend(records);
    let mut found: Vec<String> = Vec::new();
    for path in given {
        if path.starts_with('/') && path.parse::<LogicalPath>().is_ok() && !found.contains(&path) {
            found.push(path);
        }
    }
    found
}
