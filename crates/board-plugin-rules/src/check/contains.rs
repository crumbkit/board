//! The contains rules `check` applies: each rule's pattern file looked for
//! in the files its `paths` cover under the path checked.

use std::borrow::Cow;
use std::collections::BTreeMap;

use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose};
use regex::Regex;
use schemars::JsonSchema;
use serde::Serialize;

use super::Unreadable;
use super::patterns::files;
use super::readings::Readings;
use crate::index::Control;
use crate::pattern::{self, SHOWN};
use crate::records::{Checker, Contains, Kind, ShowAt};

/// Whether `check` applies the control's contains checker to its files: it
/// has one and names `paths`. A contains rule without `paths` is stated.
pub(crate) fn reads(control: &Control) -> bool {
    rule_of(control).is_some()
}

/// The control's contains checker, when `check` applies it.
fn rule_of(control: &Control) -> Option<&Contains> {
    let named = (control.paths.as_ref()).is_some_and(|paths| !paths.is_empty());
    match &control.checker {
        Some(Checker::Contains(rule)) if named => Some(rule),
        _ => None,
    }
}

/// A contains rule by its path, and its row or why it could not be applied.
pub(crate) type Applied = (String, Result<Contained, PluginError>);

/// A contains rule, how many of its files under the path were read, and
/// each expression they lack, at most 20.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Contained {
    pub(crate) rule: String,
    pub(crate) requirement: String,
    /// Whether every file must match every expression, or only some file
    /// each one.
    pub(crate) each: bool,
    pub(crate) files: usize,
    /// Each expression the files lack, by its line in the pattern file, in
    /// line order.
    pub(crate) lacking: Vec<Lacking>,
    /// How many expressions are left out of `lacking` past the first 20;
    /// null when none is.
    pub(crate) omitted: Option<usize>,
    /// Whether the rule's paths reach no file under the path, which fails
    /// it as an exists rule fails.
    pub(crate) missing: bool,
    pub(crate) unreadable: Vec<Unreadable>,
    pub(crate) kind: Kind,
    pub(crate) show: ShowAt,
    /// How to close an obligation; left out for a standing control.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    pub(crate) close: Option<String>,
    /// What left an obligation owed; left out when it names nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) owed_by: Option<String>,
    /// The repository's rule that this board rule hides, by its path; left
    /// out when it hides none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    pub(crate) shadows: Option<String>,
}

impl Contained {
    /// Whether no expression is lacking, a file was reached and every file
    /// was read.
    pub(crate) fn passed(&self) -> bool {
        self.lacking.is_empty() && !self.missing && self.unreadable.is_empty()
    }
}

/// An expression the files lack: its line in the pattern file and, for a
/// rule whose `each` is true, the first 20 files that lack it. It never
/// quotes the expression or a file's text.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Lacking {
    pub(crate) line: usize,
    /// The files that lack the expression, in path order; empty for a rule
    /// whose `each` is false, which no file matched.
    pub(crate) files: Vec<String>,
    /// How many files are left out past the first 20; null when none is.
    pub(crate) omitted: Option<usize>,
}

/// Each contains rule among `read_by`, applied to the files `readings`
/// read for it, or why it could not be. Each pattern file is read once,
/// through one `get_each`, and compiled once per rule; for a rule whose
/// file Board cannot read, `rules::checker::unreadable`, and for one whose
/// expression is invalid, `rules::pattern::invalid`, which names the line
/// and never quotes it.
pub(crate) fn contained(
    host: &dyn Host,
    readings: &Readings,
    read_by: &[&String],
    controls: &BTreeMap<String, Control>,
) -> Result<Vec<Applied>, PluginError> {
    let rules: Vec<(&String, &Control, &Contains)> = (read_by.iter())
        .filter_map(|logical| {
            let control = &controls[*logical];
            rule_of(control).map(|rule| (*logical, control, rule))
        })
        .collect();
    let sources = files(host, rules.iter().map(|(_, _, rule)| rule.file.as_str()))?;
    Ok((rules.into_iter())
        .map(|(logical, control, rule)| {
            let applied = match &sources[rule.file.as_str()] {
                Ok(bytes) => pattern::numbered(logical, &rule.file, false, bytes)
                    .map(|expressions| applied(logical, control, rule, &expressions, readings)),
                Err(code) => Err(pattern::unreadable(logical, &rule.file, code)),
            };
            (logical.clone(), applied)
        })
        .collect())
}

/// A rule's row from the files it was read for. A file with a NUL byte in
/// its first 8 KB counts as read and matches nothing, as a pattern rule
/// reads it.
fn applied(
    logical: &str,
    control: &Control,
    rule: &Contains,
    expressions: &[(usize, String, Regex)],
    readings: &Readings,
) -> Contained {
    let (texts, unreadable) = readings.texts(logical);
    let missing = texts.is_empty() && unreadable.is_empty();
    // In path order, as `texts` lists them.
    let texts: Vec<(String, Cow<str>)> = (texts.iter())
        .map(|(path, data)| {
            let text = if pattern::is_binary(data) {
                Cow::Borrowed("")
            } else {
                String::from_utf8_lossy(data)
            };
            (path.to_string(), text)
        })
        .collect();
    let lacking: Vec<Lacking> = (expressions.iter())
        .filter_map(|(line, _, expression)| {
            let lack: Vec<&String> = (texts.iter())
                .filter(|(_, text)| !expression.is_match(text))
                .map(|(path, _)| path)
                .collect();
            let lacks = if rule.each() {
                !lack.is_empty()
            } else {
                !texts.is_empty() && lack.len() == texts.len()
            };
            let listed = if rule.each() { lack.len() } else { 0 };
            lacks.then(|| Lacking {
                line: *line,
                files: (lack.into_iter().take(listed.min(SHOWN)).cloned()).collect(),
                omitted: (listed > SHOWN).then(|| listed - SHOWN),
            })
        })
        .collect();
    let total = lacking.len();
    Contained {
        rule: logical.to_owned(),
        requirement: control.requirement.clone(),
        each: rule.each(),
        files: texts.len(),
        lacking: lacking.into_iter().take(SHOWN).collect(),
        omitted: (total > SHOWN).then(|| total - SHOWN),
        missing,
        unreadable,
        kind: control.kind(),
        show: control.show(),
        close: control.kind().close(logical),
        owed_by: control.owed(),
        shadows: None,
    }
}

#[cfg(test)]
mod tests;
