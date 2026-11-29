//! The check that a reference `attach`, `start` or `stop` writes reaches
//! a record of a type it accepts.

use board_ops::{Host, PluginError, literal};
use serde_json::{Value, json};

use crate::board::{self, rows, text};
use crate::refusal;

/// Refuses `reference` when nothing is there, or when `types` names some
/// and it is a record of none of them.
///
/// A reference at which the index holds exactly one entry, sound and not a
/// pointer, that `types` admits passes from the snapshot the call's queries
/// already read. Anything else goes through `refs`, which takes a snapshot
/// of its own and gives the refusal: a path beneath a link, a link or mount
/// whose target may be missing, a shadowed name, which has two entries, a
/// degraded entry, or a record of another type.
pub(crate) fn check_target(
    host: &dyn Host,
    reference: &str,
    types: &[&str],
) -> Result<(), PluginError> {
    // Two rows at most, so a second entry at the same path, which makes
    // the name ambiguous, is seen whatever its code or kind.
    let sql = format!(
        "SELECT type, code IS NULL AND kind <> 'pointer' FROM entries WHERE logical = {} LIMIT 2",
        literal(reference)
    );
    let held = rows(host, &sql)?;
    let admitted = match held.as_slice() {
        [row] if row.get(1).and_then(Value::as_i64) == Some(1) => {
            types.is_empty() || text(row.first()).is_some_and(|found| types.contains(&found))
        }
        _ => false,
    };
    if admitted {
        return Ok(());
    }
    let Some(answer) = board::resolve(host, reference)? else {
        return Err(refusal(
            "changes::ref::dangling",
            format!(
                "nothing is at {reference}, so it cannot be attached; check the path with `board ls`"
            ),
            [("ref", json!(reference))],
        ));
    };
    if types.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "SELECT type FROM entries WHERE logical = {}",
        literal(answer.display.as_str())
    );
    let found = rows(host, &sql)?;
    let found = found
        .first()
        .and_then(|row| text(row.first()))
        .map(str::to_owned);
    if found.as_deref().is_some_and(|found| types.contains(&found)) {
        return Ok(());
    }
    let kind = found.as_ref().map_or_else(
        || "is not a record".to_owned(),
        |found| format!("has type {found}"),
    );
    Err(refusal(
        "changes::ref::wrong_type",
        format!(
            "{reference} {kind}, and this reference accepts only {} records; point it at one of \
             those, or check the target's `$type` with `board get {reference}`",
            types.join(" or ")
        ),
        [
            ("ref", json!(reference)),
            ("type", json!(found)),
            ("accepts", json!(types)),
        ],
    ))
}
