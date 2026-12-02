//! The records a round binds through an item: each record an answer's or a
//! decision's typed fields name, read in the board that holds the item's
//! record, with the SHA-256 of the content the owner signed off. A field a
//! gate reads to decide what the record approves or signs off, an answer's
//! `approves`, `clears` and `refs` or a decision's `decides`, that names a
//! record that board does not hold leaves the item unbound, so it fails
//! closed: `changes round` refuses it and a `changes.approve` binds no
//! answer. A decision's `refs` may name a change, a task or a URL, so a
//! ref that board does not hold is left unbound without refusing.

use board_model::{Digest, LogicalPath};
use board_ops::{Host, PluginError};
use serde_json::{Map, Value};

use super::{Bound, digest};
use crate::board::get_text;
use crate::change::referenced;
use crate::gates::typed::{Meant, is_answer};
use crate::gates::{DECISION_TYPE, UNDERSTANDING_TYPE, strings};

/// The record type of a revision of a change's plan.
const PLAN_TYPE: &str = "changes/plan/v1";

/// The types of the records a round binds when an item's record names one,
/// each with the fields later work adds without changing what the owner
/// signed off: the plan revision an approval approves, without the
/// `records` attaching adds; the understanding check a data sign-off reads,
/// without its rechecks; the flow draft an adoption reads; the eval an
/// adoption cites, without the `decision` that records the adoption; the
/// mockup version an agreement names; and the conformance record whose
/// differences an acceptance clears, whole, so a difference added later
/// needs a new signature. Other records a field names, such as the change
/// a decision's refs name, change routinely and are bound by path.
const BOUND_TYPES: [(&str, &[&str]); 6] = [
    (PLAN_TYPE, &["records"]),
    (UNDERSTANDING_TYPE, &["rechecks"]),
    ("changes/flow/v1", &[]),
    ("evals/eval/v1", &["decision"]),
    ("artifacts/version/v1", &[]),
    ("changes/conformance/v1", &[]),
];

/// Whether a round binds a record of type `kind` by its content when a
/// typed field names one, so a gate that reads such a record through a
/// signed record needs the signature to bind it.
pub(crate) fn binds_type(kind: &str) -> bool {
    BOUND_TYPES.iter().any(|(each, _)| *each == kind)
}

/// What a round binds through one record: the records bound, and the first
/// path a typed field names that the holder does not hold, when there is
/// one.
#[derive(Debug, Default)]
pub(crate) struct Binding {
    pub(crate) bound: Vec<Bound>,
    pub(crate) unheld: Option<String>,
}

/// The records `holder` holds that the typed fields of the record `body` of
/// type `kind` name, of a type in [`BOUND_TYPES`], each with its digest;
/// for a plan revision, its text too, by the text's path and the SHA-256 of
/// its bytes. `question` is the question an answer answers, as `holder`
/// reads it.
pub(crate) fn bound_of(
    holder: &dyn Host,
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> Result<Binding, PluginError> {
    let Named {
        strict,
        loose,
        malformed,
    } = named(kind, body, question);
    let mut paths: Vec<String> = strict.clone();
    paths.extend(loose.iter().filter(|path| !strict.contains(path)).cloned());
    let beside = (paths.iter()).filter_map(|path| Some(path.strip_suffix(".md")?.to_owned()));
    let beside: Vec<String> = beside.collect();
    paths.extend(beside);
    let held = referenced(holder, &paths)?;
    let unheld = malformed.or_else(|| {
        // A plan's `.md` text is no record; the revision beside it is.
        let holds = |path: &str| {
            held.get(path).is_some()
                || (path.strip_suffix(".md")).is_some_and(|beside| held.get(beside).is_some())
        };
        (strict.iter()).find(|path| !holds(path)).cloned()
    });
    let mut bound = Vec::new();
    for path in paths {
        let Some((found, record)) = held.get(&path) else {
            continue;
        };
        let Some((_, unbound)) = BOUND_TYPES.iter().find(|(each, _)| each == found) else {
            continue;
        };
        if bound.iter().any(|each: &Bound| each.path == path) {
            continue;
        }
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
    Ok(Binding { bound, unheld })
}

/// Every path the typed fields of the record `body` of type `kind` name,
/// each once: what a round would bind through it, read without a digest.
/// On a board whose signed rounds are off, a labelled record counts for
/// each path this gives, as before rounds.
pub(crate) fn named_paths(
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> Vec<String> {
    let Named { strict, loose, .. } = named(kind, body, question);
    let mut paths = strict;
    for path in loose {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// The paths a record's typed fields name, each once in the order first
/// named.
#[derive(Debug, Default)]
struct Named {
    /// The paths a gate reads to decide what the record approves or signs
    /// off, which the holder must hold.
    strict: Vec<String>,
    /// A decision's `refs`, bound when the holder holds them.
    loose: Vec<String>,
    /// The first strict path that is not a logical path Board can parse,
    /// which no board holds.
    malformed: Option<String>,
}

/// The paths the typed fields of the record `body` of type `kind` name: a
/// decision's `decides`, strictly, and its `refs`; for an answer, the
/// `approves`, each `clears` record and the `refs` of the option it chose
/// in `question`, which a `plans/question/v1` has none of, all strictly. No
/// text is searched for a path.
fn named(kind: &str, body: &Map<String, Value>, question: Option<&Map<String, Value>>) -> Named {
    let (strict, loose): (Vec<&str>, Vec<&str>) = if kind == DECISION_TYPE {
        let decides = body.get("decides").and_then(Value::as_str);
        (
            decides.into_iter().collect(),
            strings(body, "refs").collect(),
        )
    } else if is_answer(kind) {
        let choice = body.get("choice").and_then(Value::as_str);
        let meant =
            question.map_or_else(Meant::default, |question| Meant::of_body(question, choice));
        (meant.paths(), Vec::new())
    } else {
        (Vec::new(), Vec::new())
    };
    let mut found = Named::default();
    for path in strict {
        if !path.starts_with('/') || path.parse::<LogicalPath>().is_err() {
            found.malformed.get_or_insert_with(|| path.to_owned());
        } else if !found.strict.iter().any(|each| each == path) {
            found.strict.push(path.to_owned());
        }
    }
    for path in loose {
        if path.parse::<LogicalPath>().is_ok() && !found.loose.iter().any(|each| each == path) {
            found.loose.push(path.to_owned());
        }
    }
    found
}
