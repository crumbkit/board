//! The typed fields of a question's options: each `approves` names a
//! revision of a change's plan, each `clears` a difference a conformance
//! record lists by its id, and each `refs` entry one of the records an
//! option may concern. `plans.ask` refuses a question whose fields name
//! anything else, before it writes, so an owner's answer never binds a
//! record its option does not mean.

use board_model::parse_json;
use board_ops::{Host, Limit, PluginError, literal};
use serde_json::{Map, Value, json};

use crate::records::{CONCERNED_TYPES, PLAN_TYPE};

/// The record type of a critic's comparison of a build with a design.
const CONFORMANCE_TYPE: &str = "changes/conformance/v1";

/// One path a typed field names, the field that names it, and the types it
/// may hold.
struct Named<'a> {
    path: &'a str,
    field: &'static str,
    types: &'static [&'static str],
    /// For a `clears` entry, the difference id the record must list.
    difference: Option<&'a str>,
}

/// `Ok` when every typed field of `question`'s options names a record of
/// the type the field takes, and each `clears` entry the one difference its
/// conformance record lists with that id; otherwise the refusal for the first that does
/// not.
pub(crate) fn checked(host: &dyn Host, question: &Map<String, Value>) -> Result<(), PluginError> {
    let named = named(question);
    if named.is_empty() {
        return Ok(());
    }
    let paths: Vec<String> = (named.iter()).map(|each| literal(each.path)).collect();
    let sql = format!(
        "SELECT logical, type, body FROM records WHERE type IS NOT NULL AND logical IN ({})",
        paths.join(", ")
    );
    let report = (host.query(&sql, Limit::ALL))
        .map_err(|error| PluginError::board_refused("plans", "query", &error.refusal()))?;
    let held = |path: &str| {
        (report.rows.iter()).find(|row| row.first().and_then(Value::as_str) == Some(path))
    };
    for each in named {
        let Some(row) = held(each.path) else {
            return Err(refused(
                "unread_reference",
                &each,
                format!("no record Board reads is at {}", each.path),
            ));
        };
        let kind = row.get(1).and_then(Value::as_str).unwrap_or("file");
        if !each.types.contains(&kind) {
            return Err(refused(
                "wrong_reference",
                &each,
                format!(
                    "{} is a {kind}, and {} takes a {}",
                    each.path,
                    each.field,
                    each.types.join(" or ")
                ),
            ));
        }
        let Some(id) = each.difference else {
            continue;
        };
        let body = (row.get(2).and_then(Value::as_str))
            .and_then(|body| parse_json(body.as_bytes()).ok())
            .unwrap_or(Value::Null);
        let listed = (body
            .get("differences")
            .and_then(Value::as_array)
            .into_iter())
        .flatten()
        .filter(|difference| difference.get("id").and_then(Value::as_str) == Some(id))
        .count();
        if listed == 0 {
            return Err(refused(
                "unknown_difference",
                &each,
                format!("{} lists no difference with the id {id}", each.path),
            ));
        }
        // The owner reads one id, so it must name one difference; the
        // changes gate clears nothing in a record that repeats an id.
        if listed > 1 {
            return Err(refused(
                "repeated_difference",
                &each,
                format!(
                    "{} gives the id {id} to {listed} differences, so clearing it would settle \
                     differences the owner does not read about; have the critic write a new \
                     conformance record whose differences have distinct ids",
                    each.path
                ),
            ));
        }
    }
    Ok(())
}

/// Every path a typed field of `question`'s options names, in order.
fn named(question: &Map<String, Value>) -> Vec<Named<'_>> {
    let mut found = Vec::new();
    let options = question.get("options").and_then(Value::as_array);
    for option in options.into_iter().flatten() {
        if let Some(path) = option.get("approves").and_then(Value::as_str) {
            found.push(Named {
                path,
                field: "approves",
                types: &[PLAN_TYPE],
                difference: None,
            });
        }
        let clears = option.get("clears").and_then(Value::as_array);
        for entry in clears.into_iter().flatten() {
            if let Some(path) = entry.get("conformance").and_then(Value::as_str) {
                found.push(Named {
                    path,
                    field: "clears",
                    types: &[CONFORMANCE_TYPE],
                    difference: Some(
                        entry
                            .get("difference")
                            .and_then(Value::as_str)
                            .unwrap_or(""),
                    ),
                });
            }
        }
        let refs = option.get("refs").and_then(Value::as_array);
        for path in refs.into_iter().flatten().filter_map(Value::as_str) {
            found.push(Named {
                path,
                field: "refs",
                types: &CONCERNED_TYPES,
                difference: None,
            });
        }
    }
    found
}

/// `plans::ask::<reason>`, naming the field and the path.
fn refused(reason: &str, each: &Named, message: String) -> PluginError {
    let mut fields = Map::new();
    fields.insert("field".to_owned(), json!(each.field));
    fields.insert("path".to_owned(), json!(each.path));
    PluginError {
        code: format!("plans::ask::{reason}"),
        message,
        fields,
        hint: Some(format!(
            "name in {} a record of the type it takes, or leave it out",
            each.field
        )),
    }
}
