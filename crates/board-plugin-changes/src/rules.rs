//! The rules that bear on a change, read through the rules plugin by a
//! nested call and from the board's index: the obligations on a plan's
//! paths or a mount, and the files of a diff that a named rule lists.
//!
//! A board that has not run `rules.migrate --rename` keeps its rules under
//! `/controls/`, and a flow stored before the rename names them there, so
//! each rule's path is compared in its `/rules/` form and looked up in both.

use board_ops::{Host, PluginError, literal};
use board_plugin::mounted;
use serde_json::{Map, Value, json};

use crate::board::{body, call_or_refusal, readable, refused, rows, text};
use crate::refusal;

/// The record types of a rule: the version a message names, the version
/// that adds the tree and exists checkers, then the type from before the
/// rename.
pub(crate) const RULE_TYPES: [&str; 3] = ["rules/rule/v1", "rules/rule/v2", "controls/control/v1"];
/// The prefix rules moved from, and the prefix they moved to.
const MOVED: (&str, &str) = ("/controls/", "/rules/");
/// The codes Board gives a call to a plugin, or a capability, it does not offer.
pub(crate) const RULES_UNAVAILABLE: [&str; 3] = [
    "board::plugin::not_installed",
    "board::plugin::no_capability",
    "board::plugin::not_enabled",
];

/// `path` in its `/rules/` form: a path under `/controls/` moves there, and
/// any other path is kept.
pub(crate) fn current(path: &str) -> String {
    (path.strip_prefix(MOVED.0))
        .map_or_else(|| path.to_owned(), |rest| format!("{}{rest}", MOVED.1))
}

/// Both paths a rule at `path` may be stored at, quoted for SQL.
fn stored_at(path: &str) -> [String; 2] {
    let now = current(path);
    let before = (now.strip_prefix(MOVED.1))
        .map_or_else(|| now.clone(), |rest| format!("{}{rest}", MOVED.0));
    [literal(&now), literal(&before)]
}

/// The rule types, quoted for SQL's `IN`.
fn rule_types() -> String {
    RULE_TYPES.map(literal).join(", ")
}

/// A rule `rules.for-paths` found: its path where it is stored, its
/// summary and, for an obligation, the line that says how to close it, as
/// the rules plugin gives it. An agent reads and closes the rule at that
/// path, so it stays under `/controls/` until the board is migrated.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    pub(crate) rule: String,
    pub(crate) summary: String,
    pub(crate) close: Option<String>,
}

/// The rules `rules.for-paths` finds on `paths`, a plan's files and
/// patterns, in one call; none when the rules plugin is not installed or not
/// enabled, since a board without it records no obligations.
pub(crate) fn on_plan(host: &dyn Host, paths: &[String]) -> Result<Vec<Found>, PluginError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let output = match call_or_refusal(host, "rules.for-paths", &json!({"paths": paths})) {
        Ok(output) => output,
        Err(refusal) if RULES_UNAVAILABLE.contains(&refusal.code.as_str()) => {
            return Ok(Vec::new());
        }
        Err(refusal) => return Err(refused("call", &refusal)),
    };
    found_in(&output)
}

/// The `rules` of a `rules.for-paths` output, or
/// `changes::rules::unreadable` when the output has none, as output in the
/// names from before the rename has `controls`, or when a rule lacks a
/// string `rule` or `summary`. A refusal, since reading such an output as
/// no rules, or as rules with empty names, would drop every obligation.
pub(crate) fn listed(output: &Value) -> Result<&[Value], PluginError> {
    let rules = (output.get("rules").and_then(Value::as_array))
        .map(Vec::as_slice)
        .ok_or_else(|| {
            refusal(
                "changes::rules::unreadable",
                "the rules plugin's output names no `rules`; update Board so its changes and rules plugins agree"
                    .to_owned(),
                [],
            )
        })?;
    for rule in rules {
        for field in ["rule", "summary"] {
            if rule.get(field).and_then(Value::as_str).is_none() {
                return Err(unreadable(field));
            }
        }
    }
    Ok(rules)
}

/// The rules in a `rules.for-paths` output, each with its `rule`.
fn found_in(output: &Value) -> Result<Vec<Found>, PluginError> {
    listed(output)?
        .iter()
        .map(|rule| {
            let text = |key: &str| rule.get(key).and_then(Value::as_str).map(str::to_owned);
            Ok(Found {
                rule: text("rule").ok_or_else(|| unreadable("rule"))?,
                summary: text("summary").ok_or_else(|| unreadable("summary"))?,
                close: text("close"),
            })
        })
        .collect()
}

fn unreadable(field: &str) -> PluginError {
    refusal(
        "changes::rules::unreadable",
        format!(
            "a rule in the rules plugin's output has no `{field}`; update Board so its changes and rules plugins agree"
        ),
        [],
    )
}

/// Each rule `found`, by its path in its `/rules/` form.
pub(crate) fn names(found: &[Found]) -> Vec<String> {
    found.iter().map(|each| current(&each.rule)).collect()
}

/// Which of `rules` are obligations, by the `kind` their records hold.
fn obligations_among(host: &dyn Host, rules: &[String]) -> Result<Vec<String>, PluginError> {
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let listed: Vec<String> = rules.iter().flat_map(|each| stored_at(each)).collect();
    let sql = format!(
        "SELECT logical FROM records WHERE type IN ({}) AND logical IN ({}) AND \
         json_extract(body, '$.kind') = 'obligation' ORDER BY logical",
        rule_types(),
        listed.join(", ")
    );
    let mut owed: Vec<String> = (rows(host, &sql)?.iter())
        .filter_map(|row| text(row.first()).map(current))
        .collect();
    owed.sort();
    owed.dedup();
    Ok(owed)
}

/// Whether a rule of either type that Board reads is stored at `path` under
/// either prefix.
pub(crate) fn exists(host: &dyn Host, path: &str) -> Result<bool, PluginError> {
    let sql = format!(
        "SELECT code FROM records WHERE type IN ({}) AND logical IN ({})",
        rule_types(),
        stored_at(path).join(", ")
    );
    Ok(rows(host, &sql)?.iter().any(|row| readable(row.first())))
}

/// The obligations on anything under `mount`, by path, with each one's
/// summary and close line; none when the rules plugin is not enabled.
pub(crate) fn on_mount(host: &dyn Host, mount: &str) -> Result<Vec<Found>, PluginError> {
    let pattern = format!("{}/**", mount.trim_end_matches('/'));
    obligations_in(host, &on_plan(host, &[pattern])?)
}

/// The obligations among the rules `found`, read with one query.
pub(crate) fn obligations_in(host: &dyn Host, found: &[Found]) -> Result<Vec<Found>, PluginError> {
    let owed = obligations_among(host, &names(found))?;
    Ok((found.iter())
        .filter(|each| owed.contains(&current(&each.rule)))
        .cloned()
        .collect())
}

/// Where the repository mounted at `mount` holds its own copy of the rule
/// named `rule`: `<mount>/rules/<rest>` for a rule named
/// `/rules/<mount name>/<rest>`, and none for any other name.
pub(crate) fn mount_copy(rule: &str, mount: &str) -> Option<String> {
    let mount = mount.trim_end_matches('/');
    let name = crate::change::name_in(mount);
    let rest = current(rule)
        .strip_prefix(&format!("{}{name}/", MOVED.1))?
        .to_owned();
    (!name.is_empty() && !mount.is_empty()).then(|| format!("{mount}/rules/{rest}"))
}

/// The places a rule named `rule` may be held, for a change on `mount`:
/// the board's copy, then the repository's own, when the name has one.
pub(crate) fn places(rule: &str, mount: &str) -> Vec<String> {
    let mut places = vec![current(rule)];
    places.extend(mount_copy(rule, mount));
    places
}

/// The rule named `rule` as a change on `mount` reads it: the board's copy,
/// under either prefix, when the board holds one, else the repository's own
/// copy at [`mount_copy`], with the mount its patterns run from. None when
/// Board reads neither, or when the board's copy is degraded.
fn resolved(host: &dyn Host, rule: &str, mount: &str) -> Result<Option<Resolved>, PluginError> {
    // `/rules/` sorts after `/controls/`, so a migrated rule wins.
    let sql = format!(
        "SELECT code, body, logical FROM records WHERE logical IN ({}) AND type IN ({}) ORDER BY \
         logical DESC",
        stored_at(rule).join(", "),
        rule_types()
    );
    let found = rows(host, &sql)?;
    // A board copy Board marks degraded fails closed: the repository's copy
    // never stands in for a rule the owner wrote in the board.
    if let Some(row) = found.first() {
        return Ok(readable(row.first()).then(|| Resolved {
            at: current(text(row.get(2)).unwrap_or(rule)),
            record: body(row.get(1)),
            from: None,
        }));
    }
    let Some(copy) = mount_copy(rule, mount) else {
        return Ok(None);
    };
    let sql = format!(
        "SELECT code, body FROM records WHERE logical = {} AND type IN ({})",
        literal(&copy),
        rule_types()
    );
    let found = rows(host, &sql)?;
    Ok(
        (found.first().filter(|row| readable(row.first()))).map(|row| Resolved {
            record: body(row.get(1)),
            at: copy,
            from: Some(mount.trim_end_matches('/').to_owned()),
        }),
    )
}

/// A rule a gate names, as [`resolved`] found it: where it is held, its
/// record, and the mount its patterns run from when the repository holds
/// it.
struct Resolved {
    at: String,
    record: Map<String, Value>,
    from: Option<String>,
}

/// Every place each of `rules` may be held for a change on `mount`, joined
/// by "or".
pub(crate) fn either_place(rules: &[String], mount: &str) -> String {
    let all: Vec<String> = rules.iter().flat_map(|rule| places(rule, mount)).collect();
    all.join(" or ")
}

/// Where the rule named `rule` is held for a change on `mount`, in its
/// `/rules/` form: the board's copy, else the repository's own, else none.
pub(crate) fn held_at(
    host: &dyn Host,
    rule: &str,
    mount: &str,
) -> Result<Option<String>, PluginError> {
    Ok(resolved(host, rule, mount)?.map(|found| found.at))
}

/// The files of `edited`, by logical path, that the rule named `rule` lists
/// in its `paths` or `applies_to`, or none when Board reads no such rule.
/// The rule is the board's, under either prefix, or else the copy that the
/// repository mounted at `mount` holds at [`mount_copy`], whose `paths`
/// and `applies_to` run from the mount.
pub(crate) fn listed_by(
    host: &dyn Host,
    rule: &str,
    mount: &str,
    edited: &[String],
) -> Result<Option<Vec<String>>, PluginError> {
    let Some(Resolved { record, from, .. }) = resolved(host, rule, mount)? else {
        return Ok(None);
    };
    let list = |key: &str| -> Vec<String> {
        (record
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten())
        .filter_map(|each| each.as_str().map(str::to_owned))
        .collect()
    };
    let (mut patterns, mut named) = (list("paths"), list("applies_to"));
    if let Some(from) = &from {
        patterns = (patterns.iter())
            .map(|each| mounted::pattern(from, each))
            .collect();
        named = (named.iter())
            .map(|each| mounted::path(from, each))
            .collect();
    }
    if edited.is_empty() {
        return Ok(Some(Vec::new()));
    }
    // A rule's paths are GLOB patterns on the path without its leading
    // slash, as the rules plugin matches them.
    let bare: Vec<&str> = edited
        .iter()
        .map(|each| each.trim_start_matches('/'))
        .collect();
    let listed = |each: &Value| literal(&each.to_string());
    let sql = format!(
        "SELECT '/' || f.value FROM json_each({}) AS f WHERE EXISTS (SELECT 1 FROM json_each({}) \
         AS p WHERE f.value GLOB p.value) ORDER BY f.key",
        listed(&json!(bare)),
        listed(&json!(patterns))
    );
    let mut touched: Vec<String> = (rows(host, &sql)?.iter())
        .filter_map(|row| text(row.first()).map(str::to_owned))
        .collect();
    for each in edited {
        if named.contains(each) && !touched.contains(each) {
            touched.push(each.clone());
        }
    }
    Ok(Some(touched))
}

#[cfg(test)]
pub(crate) mod tests;
