//! Which of the paths a plan revision adds a signing-owner rule names. The
//! owner chose on 29 Nov that a revision that only adds paths keeps his
//! approval of the plan, except for a path a signing-owner rule names, which
//! still needs him, because such a rule asks his explicit approval of any
//! change to the files it lists. A signing-owner rule is a rule whose path
//! ends in `/signing-owner`, such as `/rules/board/signing-owner`.

use std::collections::BTreeSet;

use board_ops::Host;
use serde_json::{Value, json};

use crate::board::call_or_refusal;
use crate::rules::{RULES_UNAVAILABLE, current};

/// The last segment of a signing-owner rule's path.
const RULE: &str = "signing-owner";

/// The paths of `paths` that a signing-owner rule names, as one
/// `rules.for-paths` call matches them; none when the rules plugin is not
/// installed or enabled, since such a board holds no rule. `Err` says why
/// Board could not tell, and the caller then lapses the approval on every
/// added path that is not a test, doc or CHANGELOG path.
pub(crate) fn named(host: &dyn Host, paths: &[String]) -> Result<BTreeSet<String>, String> {
    if paths.is_empty() {
        return Ok(BTreeSet::new());
    }
    match call_or_refusal(host, "rules.for-paths", &json!({"paths": paths})) {
        Ok(output) => in_output(&output),
        Err(refusal) if RULES_UNAVAILABLE.contains(&refusal.code.as_str()) => Ok(BTreeSet::new()),
        Err(refusal) => Err(format!("{} {}", refusal.code.as_str(), refusal.message)),
    }
}

/// The asked paths that reached a signing-owner rule in a `rules.for-paths`
/// output. `Err` when the output has no `rules` list or a rule there lacks
/// its `rule` or its `matched` list, since reading that as no match would
/// keep an approval the owner must give again.
pub(crate) fn in_output(output: &Value) -> Result<BTreeSet<String>, String> {
    let rules = (output.get("rules").and_then(Value::as_array))
        .ok_or_else(|| "the rules plugin's output names no `rules`".to_owned())?;
    let mut found = BTreeSet::new();
    for rule in rules {
        let name = (rule.get("rule").and_then(Value::as_str))
            .ok_or_else(|| "a rule in the rules plugin's output has no `rule`".to_owned())?;
        if current(name).rsplit('/').next() != Some(RULE) {
            continue;
        }
        let matched = (rule.get("matched").and_then(Value::as_array))
            .ok_or_else(|| format!("{name} in the rules plugin's output has no `matched`"))?;
        found.extend(matched.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
