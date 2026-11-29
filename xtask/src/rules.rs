//! `rules/budgets/<section>.json` records the lint.toml word budget
//! `[section]`, which this lint enforces. The two must agree: the rule names
//! the section's files and states each of its numbers, in order.

use std::collections::BTreeSet;

use serde::Deserialize;

use crate::LintError;
use crate::config::Config;
use crate::files::Root;

const DIRECTORY: &str = "rules/budgets";

/// The fields this check reads. The rule's schema decides the rest.
#[derive(Debug, Deserialize)]
struct Rule {
    requirement: String,
    #[serde(default)]
    applies_to: Vec<String>,
    #[serde(default)]
    paths: Vec<String>,
    checker: Option<serde_json::Value>,
}

/// One field of a budget rule that disagrees with lint.toml: the rule,
/// the field, its value, what lint.toml says, and what to change.
#[derive(Debug, thiserror::Error)]
#[error("{0}: {1} = {2}, but lint.toml {3}; {4}")]
pub(crate) struct Divergence(String, &'static str, String, String, String);

impl Divergence {
    pub(crate) const CODE: &str = "xtask::rule::differs";
}

/// Every way the rules in `rules/budgets/` and lint.toml's word budgets
/// disagree. A rule that is not JSON or has no requirement stops the lint.
pub(crate) fn check(root: &Root, config: &Config) -> Result<Vec<Divergence>, LintError> {
    let budgets = config.word_budgets();
    let mut divergences = Vec::new();
    for path in root.files_with_extension(DIRECTORY, "json")? {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        if !budgets.iter().any(|(section, ..)| *section == name) {
            divergences.push(Divergence(
                root.display(&path),
                "file name",
                name.to_string(),
                format!("has no [{name}] word budget"),
                "rename the rule after a word budget, or remove it".to_owned(),
            ));
        }
    }
    for (section, covers, limits) in budgets {
        let rule = format!("{DIRECTORY}/{section}.json");
        let stated = format!("[{section}] sets {}", sets(&limits));
        let wanted: Vec<usize> = limits.iter().map(|(_, number)| *number).collect();
        let (that, only) = if limits.len() == 1 {
            ("that number", "make that the requirement's only number")
        } else {
            (
                "those numbers, in that order,",
                "make those the requirement's only numbers, in that order",
            )
        };
        let differs =
            |field, found, expected, fix| Divergence(rule.clone(), field, found, expected, fix);
        if !root.path().join(&rule).is_file() {
            divergences.push(differs(
                "file",
                "absent".to_owned(),
                stated,
                format!(
                    "add the rule, naming the same files and stating {that} in its requirement"
                ),
            ));
            continue;
        }
        let record: Rule =
            serde_json::from_str(&root.read(&rule)?).map_err(|source| LintError::Rule {
                path: rule.clone(),
                source,
            })?;
        let found: BTreeSet<&str> = record
            .applies_to
            .iter()
            .map(|reference| reference.strip_prefix('/').unwrap_or(reference))
            .chain(record.paths.iter().map(String::as_str))
            .collect();
        let expected: BTreeSet<&str> = covers.iter().map(String::as_str).collect();
        if found != expected {
            divergences.push(differs(
                "applies_to and paths",
                format!("{found:?}"),
                format!("[{section}] names {expected:?}"),
                "change the rule to name the same files".to_owned(),
            ));
        }
        if numbers(&record.requirement) != wanted {
            divergences.push(differs(
                "requirement",
                format!("{:?}", record.requirement),
                stated,
                format!("{only}, or change lint.toml in a change that says why"),
            ));
        }
        if let Some(checker) = record.checker {
            divergences.push(differs(
                "checker",
                checker.to_string(),
                format!("[{section}] enforces this budget"),
                "remove checker, because a budget rule only records lint.toml".to_owned(),
            ));
        }
    }
    Ok(divergences)
}

/// A section's numbers as lint.toml sets them, such as `max_words = 400,
/// per_item_words = 60`.
fn sets(limits: &[(&str, usize)]) -> String {
    limits
        .iter()
        .map(|(key, number)| format!("{key} = {number}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The numbers `text` writes, with or without thousands separators.
fn numbers(text: &str) -> Vec<usize> {
    text.split(|character: char| !(character.is_ascii_digit() || character == ','))
        .filter_map(|number| number.replace(',', "").parse().ok())
        .collect()
}

#[cfg(test)]
mod tests;
