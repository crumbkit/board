//! `check`: evaluate content against every boundary that covers it, write
//! its crossing, and refuse on a failure.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::{Host, PluginError};
use board_plugin::Target;
use board_plugin::shape::{Digest, Open, Ref, Tag};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::boundaries::{self, Boundary, Globs};
use crate::content::{Content, quoted};
use crate::crossing::{self, output};
use crate::records::{self, BoundaryRecord, CrossingRecord, Finding, Status, Verdict};
use crate::{personal, refused};

/// The failures a refusal's message names; its `failures` field holds them
/// all.
const NAMED: usize = 20;
/// The finding of a rule without a checker, which cannot check content, so
/// its verdict fails the crossing; and the step that fixes it.
const NO_CHECKER: &str = "this rule has no checker, so it cannot check content; give it a \
                          checker, or remove it from the boundary";
const GIVE_CHECKER: &str =
    "give each rule without a checker a checker, or remove it from the boundary";

/// Check the parts against every boundary that matches the action,
/// destination and checkout.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckInput")]
pub(crate) struct Input {
    /// The capability that sends the parts, such as github.pr-create.
    action: String,
    /// Where the parts go, such as github:octo/board.
    to: String,
    /// The checkout's path in the personal board, such as /repos/board; left
    /// out for a checkout no board mounts.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    from: Option<String>,
    /// Each part of the content, by its name, such as pr.body.
    #[schemars(extend("minProperties" = 1))]
    parts: BTreeMap<String, String>,
}

/// The crossing written, the boundaries that matched, and every verdict;
/// each check passed.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckOutput")]
pub(crate) struct Output {
    /// The SHA-256 of the content's action, destination and parts.
    #[schemars(with = "Digest")]
    digest: String,
    /// The crossing's path in the personal board.
    crossing: String,
    /// The boundaries that matched, by their paths.
    #[schemars(with = "Vec<Ref<BoundaryRecord>>")]
    boundaries: Vec<String>,
    /// Each check's verdict on each part it applies to.
    verdicts: Vec<Verdict>,
    /// The parts no check of a matching boundary names, by name.
    unchecked: Vec<String>,
    /// Why nothing was checked, or null.
    note: Option<String>,
}

/// Evaluate the parts against each matching boundary's rules, write the
/// crossing, and refuse on a failure.
pub(crate) fn check(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {
        action,
        to,
        from,
        parts,
    } = PluginError::read_input("boundary", "check", input)?;
    let personal = personal(host)?;
    let personal = &*personal;
    let boundaries = boundaries::read(personal)?;
    let names: Vec<&String> = parts.keys().collect();
    let asked = (boundaries.iter()).flat_map(|boundary| boundary.asked(&action, &to, &names));
    let globs = Globs::answer(personal, asked)?;
    let matched: Vec<&Boundary> = (boundaries.iter())
        .filter(|boundary| boundary.covers(&globs, &action, &to, from.as_deref()))
        .collect();
    let (verdicts, unchecked) = evaluate(personal, &matched, &globs, &parts)?;
    let failed: Vec<&Verdict> = verdicts.iter().filter(|verdict| verdict.failed()).collect();
    let content = Content {
        action: &action,
        to: &to,
        parts: &parts,
    };
    let digest = content.digest();
    let paths: Vec<String> = matched
        .iter()
        .map(|boundary| boundary.path.clone())
        .collect();
    let prior = crossing::find(personal, &digest)?;
    let mut crossing = CrossingRecord {
        tag: Tag::default(),
        digest: digest.clone(),
        action: action.clone(),
        to: to.clone(),
        from: from.clone(),
        boundaries: paths.clone(),
        verdicts: verdicts.clone(),
        result: None,
        overridden: None,
    };
    let passed = crossing.passed();
    // A re-check that still passes keeps what the destination returned.
    crossing.result = (prior.as_ref())
        .filter(|_| passed)
        .and_then(|(prior, _)| prior.result.clone());
    crossing::write(
        personal,
        &crossing,
        prior.as_ref().map(|(_, blob)| blob.as_str()),
    )?;
    if !passed {
        return Err(refusal(&action, &digest, &failed));
    }
    let note = if matched.is_empty() {
        let from = from.map_or_else(String::new, |from| format!(" from {from}"));
        Some(format!(
            "no boundary matches {action} to {to}{from}; nothing was checked"
        ))
    } else if verdicts.is_empty() {
        Some(
            "the boundaries that match name no rule for these parts; nothing was checked"
                .to_owned(),
        )
    } else {
        None
    };
    Ok(output(&Output {
        crossing: crossing::path(&digest),
        digest,
        boundaries: paths,
        verdicts,
        unchecked,
        note,
    }))
}

/// Every verdict of the matched boundaries' rules on the parts, sorted by
/// rule and part, and the parts no check names.
///
/// Parts are grouped by the rules that apply to them, and each group is
/// one `rules.evaluate` in the personal board, so a part's budget and
/// pattern checkers run before its judged ones.
fn evaluate(
    host: &dyn Host,
    matched: &[&Boundary],
    globs: &Globs,
    parts: &BTreeMap<String, String>,
) -> Result<(Vec<Verdict>, Vec<String>), PluginError> {
    let mut groups: BTreeMap<Vec<&str>, Map<String, Value>> = BTreeMap::new();
    let mut unchecked = Vec::new();
    for (name, text) in parts {
        let rules: BTreeSet<&str> = (matched.iter())
            .flat_map(|boundary| &boundary.record.checks)
            .filter(|check| check.parts.iter().any(|glob| globs.matches(name, glob)))
            .map(|check| check.rule.as_str())
            .collect();
        if rules.is_empty() {
            unchecked.push(name.clone());
        } else {
            let group = groups.entry(rules.into_iter().collect()).or_default();
            group.insert(name.clone(), json!(text));
        }
    }
    let target: Target = "rules.evaluate"
        .parse()
        .expect("rules.evaluate is <plugin>.<capability>");
    let mut verdicts = Vec::new();
    for (rules, texts) in groups {
        let input = json!({"rules": rules, "parts": texts});
        let report = (host.call(&target, &input)).map_err(|refusal| refused("call", &refusal))?;
        // `Verdict` repeats the rules plugin's result type, so a field added
        // there refuses the check instead of letting the content through. A
        // checker or status boundary does not know refuses it the same way.
        let unreadable = |error: String| PluginError {
            code: "boundary::evaluate::unreadable".to_owned(),
            message: format!("rules.evaluate gave results this plugin cannot read: {error}"),
            fields: Map::new(),
            hint: Some("update Board so its boundary and rules plugins agree".to_owned()),
        };
        let results = records::evaluated(&report.output["results"])
            .map_err(|error| unreadable(error.to_string()))?;
        if let Some(verdict) = (results.iter()).find(|verdict| {
            matches!(verdict.checker, Some(Open::Other(_)))
                || matches!(verdict.status, Open::Other(_))
        }) {
            return Err(unreadable(format!(
                "{} gave a checker or status this plugin does not know",
                verdict.rule
            )));
        }
        verdicts.extend(results);
    }
    verdicts.sort_by(|a, b| (&a.rule, &a.part).cmp(&(&b.rule, &b.part)));
    Ok((verdicts, unchecked))
}

/// `boundary::check::failed`, naming each failing rule, part and line,
/// with the next step.
fn refusal(action: &str, digest: &str, failed: &[&Verdict]) -> PluginError {
    let mut failures = Vec::new();
    let mut named = Vec::new();
    let no_checker = [Finding {
        text: NO_CHECKER.to_owned(),
        line: None,
        pattern: None,
        rewrite: None,
    }];
    for verdict in failed {
        let findings = if verdict.findings.is_empty() {
            &no_checker[..]
        } else {
            &verdict.findings[..]
        };
        for finding in findings {
            let mut failure = json!({
                "rule": verdict.rule,
                "part": verdict.part,
                "text": finding.text,
            });
            if let Some(line) = finding.line {
                failure["line"] = json!(line);
            }
            if let Some(rewrite) = &finding.rewrite {
                failure["rewrite"] = json!(rewrite);
            }
            let line = (finding.line).map_or_else(String::new, |line| format!(" line {line}"));
            let rewrite = (finding.rewrite.as_ref())
                .map_or_else(String::new, |rewrite| format!(" ({rewrite})"));
            failures.push(failure);
            named.push(format!(
                "{} on {}{line}: {}{rewrite}",
                verdict.rule,
                verdict.part,
                quoted(&finding.text)
            ));
        }
    }
    let more = (named.len().checked_sub(NAMED))
        .filter(|more| *more > 0)
        .map_or_else(String::new, |more| format!("; and {more} more"));
    let mut steps = Vec::new();
    if failed
        .iter()
        .any(|verdict| verdict.status == Open::Known(Status::Stated))
    {
        steps.push(GIVE_CHECKER.to_owned());
    }
    let parts: BTreeSet<&str> = (failed.iter())
        .filter(|verdict| verdict.status != Open::Known(Status::Stated))
        .map(|verdict| verdict.part.as_str())
        .collect();
    if !parts.is_empty() {
        steps.push(format!(
            "change {}: remove or reword each quoted match, shorten each part over its budget, \
             and follow each rewrite",
            parts.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    let fields = Map::from_iter([
        ("digest".to_owned(), json!(digest)),
        ("crossing".to_owned(), json!(crossing::path(digest))),
        ("failures".to_owned(), Value::Array(failures)),
    ]);
    PluginError {
        code: "boundary::check::failed".to_owned(),
        message: format!(
            "{} finding(s) stop this content: {}{more}",
            named.len(),
            named[..named.len().min(NAMED)].join("; ")
        ),
        fields,
        hint: Some(format!(
            "Next: {}. Then run `board {}` again, or \
             `board --personal boundary check` with the changed parts on stdin.",
            steps.join("; "),
            action.replacen('.', " ", 1)
        )),
    }
}
