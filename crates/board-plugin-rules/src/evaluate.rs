//! `evaluate`: check named parts of text against controls' budget, pattern,
//! contains, version and judged rules. A zero rule reads a suite's runs, not
//! text, so `evaluate` states it.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::check::measure;
use crate::index;
use crate::judged::Judge;
use crate::logical;
use crate::pattern::{self, Expressions, SHOWN, unreadable};
use crate::records::{Check, Checker, Contains, Pattern, Unit, Version};
use crate::version;

// judged and version split text into lines as a pattern match numbers them.
pub(crate) use crate::pattern::lines;

/// Check each part of text against each control's rule.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    /// The rules to check the parts against, by their logical paths in the board's own tree.
    #[schemars(length(min = 1), inner(regex(pattern = "^/")))]
    rules: Vec<String>,
    /// Each part of text to check, by its name, such as pr.body.
    #[schemars(extend("minProperties" = 1))]
    parts: BTreeMap<String, String>,
}

/// Each control's verdict on each part, by control as given and then by
/// part; `passed` when none failed.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "EvaluateOutput")]
pub(crate) struct Output {
    passed: bool,
    results: Vec<Evaluated>,
}

/// One control's verdict on one part.
///
/// `status` is `skipped` for a judged rule when the part failed a budget or
/// pattern rule, and `stated` for a control without a rule or with a zero
/// rule, which reads runs, not text. `used` and `max`
/// are null except in a budget result. `omitted` counts the findings left out
/// past the first 20, and is null when none is.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Evaluated {
    rule: String,
    part: String,
    checker: Option<Check>,
    status: Status,
    findings: Vec<Finding>,
    used: Option<u64>,
    max: Option<u64>,
    omitted: Option<usize>,
}

/// What a rule found wrong in a part: the text at fault, and its line, or
/// null when it has none.
///
/// A pattern finding quotes what matched, and names the expression as
/// `pattern` only when the rule's `quote` is `pattern`; otherwise `pattern`
/// is null. A judged finding carries `rewrite`, the model's instruction for
/// fixing the text, which is null in every other finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Finding {
    text: String,
    pub(crate) line: Option<usize>,
    pattern: Option<String>,
    rewrite: Option<String>,
}

impl Finding {
    /// A pattern finding: what matched, its line, and the expression when
    /// the rule shows it.
    fn matched(found: pattern::Found) -> Self {
        Self {
            text: found.text,
            line: Some(found.line),
            pattern: found.pattern,
            rewrite: None,
        }
    }

    /// A judged finding: the text at fault, how to rewrite it, and its line
    /// when the model gave one.
    pub(crate) fn judged(text: &str, rewrite: &str, line: Option<usize>) -> Self {
        Self {
            text: text.to_owned(),
            line,
            pattern: None,
            rewrite: Some(rewrite.to_owned()),
        }
    }
}

/// How a part fared against one control.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Status {
    Passed,
    Failed,
    Skipped,
    Stated,
}

/// Each control's verdict on each part: budget and pattern rules first,
/// then judged rules.
///
/// A judged rule skips a part that failed a budget or pattern rule, and a
/// verdict kept for the same prompt and agent is reused. The agent is read
/// from the settings only when a judged rule has a part to read. A
/// control named twice is checked once. Each pattern file and rubric is
/// read once, through one `get_each`, and each pattern file is compiled
/// once per control.
pub(crate) fn evaluate(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    // The judged rules' time starts with the call, as the manifest's timeout does.
    let mut judge = Judge::new(host);
    let Input { rules, parts } = PluginError::read_input("rules", "evaluate", input)?;
    let mut seen = BTreeSet::new();
    let named: Vec<String> = (rules.into_iter())
        .filter(|control| seen.insert(control.clone()))
        .collect();
    let mut known = index::controls(host)?;
    let missing: Vec<&String> = (named.iter())
        .filter(|path| !known.contains_key(*path))
        .collect();
    if !missing.is_empty() {
        return Err(not_found(&missing));
    }
    let rules: Vec<(String, Option<Checker>)> = (named.into_iter())
        .map(|path| {
            // A rule holding a value this Board does not know is stated.
            let rule =
                (known.remove(&path).and_then(|control| control.checker)).filter(Checker::applies);
            (path, rule)
        })
        .collect();
    let sources = sources(host, &rules)?;
    let mut results: BTreeMap<(&str, &str), Evaluated> = BTreeMap::new();
    for (control, rule) in &rules {
        let (expressions, wanted) = compiled(control, rule.as_ref(), &sources)?;
        let floor = match rule {
            Some(Checker::Version(rule)) => Some((version::compile(control, rule)?, rule)),
            _ => None,
        };
        for (part, text) in &parts {
            let result = match rule {
                // A tree or exists rule reads a repository's files, never a part.
                None | Some(Checker::Tree(_) | Checker::Exists(_)) => {
                    Some(stated(control, part, None))
                }
                Some(Checker::Budget(budget)) => (budget.known())
                    .map(|(measure, _)| budgeted(control, part, text, measure, budget.max)),
                Some(Checker::Pattern(rule)) => {
                    let (found, total) = pattern::matches(&expressions, pattern::shown(rule), text);
                    let found = found.into_iter().map(Finding::matched).collect();
                    let status = failed_if(total > 0);
                    Some(result(
                        control,
                        part,
                        Some(Check::Pattern),
                        status,
                        found,
                        total,
                    ))
                }
                Some(Checker::Contains(rule)) => {
                    Some(contained(control, part, text, rule, &wanted))
                }
                Some(Checker::Version(_)) => floor
                    .as_ref()
                    .map(|(expression, rule)| floored(control, part, text, expression, rule)),
                Some(Checker::Zero(_)) => Some(stated(control, part, Some(Check::Zero))),
                Some(Checker::Judged(_) | Checker::Other(_)) => None,
            };
            if let Some(result) = result {
                results.insert((control, part), result);
            }
        }
    }
    let failed: BTreeSet<&str> = (results.iter())
        .filter(|(_, result)| result.status == Status::Failed)
        .map(|((_, part), _)| *part)
        .collect();
    for (control, rule) in &rules {
        let Some(Checker::Judged(judged)) = rule else {
            continue;
        };
        for (part, text) in &parts {
            let kind = Some(Check::Judged);
            let result = if failed.contains(part.as_str()) {
                result(control, part, kind, Status::Skipped, Vec::new(), 0)
            } else {
                let findings = judge.findings(text, &sources[&judged.rubric])?;
                let total = findings.len();
                result(control, part, kind, failed_if(total > 0), findings, total)
            };
            results.insert((control, part), result);
        }
    }
    let ordered: Vec<Evaluated> = (rules.iter())
        .flat_map(|(control, _)| {
            parts
                .keys()
                .map(move |part| (control.as_str(), part.as_str()))
        })
        .filter_map(|key| results.remove(&key))
        .collect();
    let output = Output {
        passed: ordered.iter().all(|result| result.status != Status::Failed),
        results: ordered,
    };
    Ok(serde_json::to_value(output).expect("Output holds only strings, numbers and lists"))
}

/// The bytes of each pattern file and rubric the rules name, by the path
/// the rule gives, or `rules::checker::unreadable`.
fn sources(
    host: &dyn Host,
    rules: &[(String, Option<Checker>)],
) -> Result<BTreeMap<String, Vec<u8>>, PluginError> {
    let mut named: BTreeMap<&str, &str> = BTreeMap::new();
    for (control, rule) in rules {
        let file = match rule {
            Some(Checker::Pattern(pattern)) => &pattern.file,
            Some(Checker::Contains(contains)) => &contains.file,
            Some(Checker::Judged(judged)) => &judged.rubric,
            _ => continue,
        };
        named.entry(file).or_insert(control);
    }
    if named.is_empty() {
        return Ok(BTreeMap::new());
    }
    let paths = (named.keys())
        .map(|file| logical(file))
        .collect::<Result<Vec<LogicalPath>, PluginError>>()?;
    let answers = (host.get_each(&paths))
        .map_err(|error| PluginError::board_refused("rules", "get", &error.refusal("get")))?;
    let mut sources = BTreeMap::new();
    for ((file, control), answer) in named.into_iter().zip(answers) {
        match answer {
            Ok(report) => {
                sources.insert(file.to_owned(), report.bytes);
            }
            Err(error) => return Err(unreadable(control, file, error.code().as_str())),
        }
    }
    Ok(sources)
}

/// A result with the first `SHOWN` of `findings`, which are the first of
/// `total`, and how many were left out.
fn result(
    control: &str,
    part: &str,
    rule: Option<Check>,
    status: Status,
    mut findings: Vec<Finding>,
    total: usize,
) -> Evaluated {
    findings.truncate(SHOWN);
    Evaluated {
        rule: control.to_owned(),
        part: part.to_owned(),
        checker: rule,
        status,
        findings,
        used: None,
        max: None,
        omitted: (total > SHOWN).then(|| total - SHOWN),
    }
}

/// `failed` when a rule found something, else `passed`.
fn failed_if(found: bool) -> Status {
    if found {
        Status::Failed
    } else {
        Status::Passed
    }
}

/// The result for a control without a rule, which never fails.
fn stated(control: &str, part: &str, checker: Option<Check>) -> Evaluated {
    result(control, part, checker, Status::Stated, Vec::new(), 0)
}

/// The verdict of a budget on `text`, with what it used.
fn budgeted(control: &str, part: &str, text: &str, budget: Unit, max: u64) -> Evaluated {
    let used = measure(text.as_bytes(), budget);
    let unit = budget.name();
    let over: Vec<Finding> = (used > max)
        .then(|| Finding {
            text: format!("{used} {unit}, more than the {max} allowed"),
            line: None,
            pattern: None,
            rewrite: None,
        })
        .into_iter()
        .collect();
    let total = over.len();
    Evaluated {
        used: Some(used),
        max: Some(max),
        ..result(
            control,
            part,
            Some(Check::Budget),
            failed_if(total > 0),
            over,
            total,
        )
    }
}

/// The verdict of a version rule on `text`: a finding for each version it
/// pins that is older than the rule's.
fn floored(control: &str, part: &str, text: &str, expression: &Regex, rule: &Version) -> Evaluated {
    let findings: Vec<Finding> = (version::behind(expression, &rule.at_least, text).into_iter())
        .map(|old| Finding {
            text: format!("{}, older than {}", old.found, rule.at_least),
            line: Some(old.line),
            pattern: None,
            rewrite: None,
        })
        .collect();
    let total = findings.len();
    result(
        control,
        part,
        Some(Check::Version),
        failed_if(total > 0),
        findings,
        total,
    )
}

/// The verdict of a contains rule on `text`, a part read as one file
/// whatever the rule's `each`: a finding for each expression no line
/// matches, naming its line in the pattern file and never quoting it.
fn contained(
    control: &str,
    part: &str,
    text: &str,
    rule: &Contains,
    wanted: &[(usize, String, Regex)],
) -> Evaluated {
    let findings: Vec<Finding> = (wanted.iter())
        .filter(|(_, _, expression)| !expression.is_match(text))
        .map(|(line, _, _)| Finding {
            text: format!("no line matches line {line} of {}", rule.file),
            line: None,
            pattern: None,
            rewrite: None,
        })
        .collect();
    let total = findings.len();
    result(
        control,
        part,
        Some(Check::Contains),
        failed_if(total > 0),
        findings,
        total,
    )
}

/// A pattern rule's expressions, and a contains rule's with their line
/// numbers.
type Compiled = (Expressions, Vec<(usize, String, Regex)>);

/// The expressions of a pattern rule's file, and those of a contains
/// rule's file with their line numbers, read from `sources`; none for any
/// other rule.
fn compiled(
    control: &str,
    rule: Option<&Checker>,
    sources: &BTreeMap<String, Vec<u8>>,
) -> Result<Compiled, PluginError> {
    Ok(match rule {
        Some(Checker::Pattern(rule)) => (expressions(control, rule, sources)?, Vec::new()),
        Some(Checker::Contains(rule)) => (
            Vec::new(),
            pattern::numbered(control, &rule.file, false, &sources[&rule.file])?,
        ),
        _ => (Vec::new(), Vec::new()),
    })
}

/// The expressions of the pattern file `rule` names, read from `sources`.
fn expressions(
    control: &str,
    rule: &Pattern,
    sources: &BTreeMap<String, Vec<u8>>,
) -> Result<Expressions, PluginError> {
    pattern::expressions(control, rule, &sources[&rule.file])
}

fn not_found(missing: &[&String]) -> PluginError {
    let names: Vec<&str> = missing.iter().map(|path| path.as_str()).collect();
    PluginError {
        code: "rules::rule::not_found".to_owned(),
        message: format!(
            "no valid control is in the board's own tree at {}; run `board get` on the path and \
             `board check` to see what is there",
            names.join(", ")
        ),
        fields: Map::from_iter([("rules".to_owned(), Value::from(names))]),
        hint: None,
    }
}

#[cfg(test)]
mod tests;
