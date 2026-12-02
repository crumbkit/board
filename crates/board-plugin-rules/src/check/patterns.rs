//! The pattern rules `check` applies: each rule's pattern file matched
//! against the files its `paths` cover under the path checked.

use std::borrow::Cow;
use std::collections::BTreeMap;

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose};
use schemars::JsonSchema;
use serde::Serialize;

use super::readings::Readings;
use super::{Unreadable, read};
use crate::index::Control;
use crate::logical;
use crate::pattern::{self, Expressions, SHOWN};
use crate::records::{Checker, Kind, Pattern, ShowAt};

/// Whether `check` applies the control's pattern file to its files: it
/// has a pattern checker this Board can apply and names `paths`. A pattern
/// rule without `paths` is stated.
pub(crate) fn reads(control: &Control) -> bool {
    rule_of(control).is_some()
}

/// The control's pattern checker, when `check` applies it.
fn rule_of(control: &Control) -> Option<&Pattern> {
    let named = (control.paths.as_ref()).is_some_and(|paths| !paths.is_empty());
    match &control.checker {
        Some(checker @ Checker::Pattern(rule)) if named && checker.applies() => Some(rule),
        _ => None,
    }
}

/// A pattern rule by its path, and its row or why it could not be applied.
pub(crate) type Applied = (String, Result<Patterned, PluginError>);

/// A pattern rule, how many of its files under the path were read, and the
/// first 20 matches in them, in file and then line order.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Patterned {
    pub(crate) rule: String,
    pub(crate) requirement: String,
    pub(crate) files: usize,
    pub(crate) findings: Vec<FileFound>,
    /// How many matches are left out past the first 20; null when none is.
    pub(crate) omitted: Option<usize>,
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

impl Patterned {
    /// Whether nothing matched and every file was read.
    pub(crate) fn passed(&self) -> bool {
        self.findings.is_empty() && self.unreadable.is_empty()
    }
}

/// One match in a file: the file, the line the match starts on, what
/// matched, and the expression, which only a rule whose `quote` is
/// `pattern` names.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileFound {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) pattern: Option<String>,
}

/// Each pattern rule among `read_by`, applied to the files `readings` read
/// for it, or why it could not be. Each pattern file is read once, through
/// one `get_each`, and compiled once per rule; for a rule whose file Board
/// cannot read, `rules::checker::unreadable`, and for one whose expression
/// is invalid, `rules::pattern::invalid`. `check` fails with the first;
/// `report` gives each rule its own row.
pub(crate) fn patterned(
    host: &dyn Host,
    readings: &Readings,
    read_by: &[&String],
    controls: &BTreeMap<String, Control>,
) -> Result<Vec<Applied>, PluginError> {
    let rules: Vec<(&String, &Control, &Pattern)> = (read_by.iter())
        .filter_map(|logical| {
            let control = &controls[*logical];
            rule_of(control).map(|rule| (*logical, control, rule))
        })
        .collect();
    let sources = sources(host, &rules)?;
    Ok((rules.into_iter())
        .map(|(logical, control, rule)| {
            let applied = match &sources[rule.file.as_str()] {
                Ok(bytes) => pattern::expressions(logical, rule, bytes)
                    .map(|expressions| applied(logical, control, rule, &expressions, readings)),
                Err(code) => Err(pattern::unreadable(logical, &rule.file, code)),
            };
            (logical.clone(), applied)
        })
        .collect())
}

/// The bytes of each pattern file `rules` name, by the path each rule
/// gives, or Board's code for why it cannot be read.
fn sources<'a>(
    host: &dyn Host,
    rules: &[(&'a String, &Control, &'a Pattern)],
) -> Result<BTreeMap<&'a str, Result<Vec<u8>, String>>, PluginError> {
    files(host, rules.iter().map(|(_, _, rule)| rule.file.as_str()))
}

/// The bytes of each of `named`, read once through one `get_each`, by the
/// path a rule gives, or Board's code for why it cannot be read.
pub(super) fn files<'a>(
    host: &dyn Host,
    named: impl Iterator<Item = &'a str>,
) -> Result<BTreeMap<&'a str, Result<Vec<u8>, String>>, PluginError> {
    let mut paths: BTreeMap<&str, LogicalPath> = BTreeMap::new();
    for file in named {
        if !paths.contains_key(file) {
            paths.insert(file, logical(file)?);
        }
    }
    let mut answers = read(host, paths.values().collect())?;
    Ok((paths.into_iter())
        .map(|(file, path)| {
            let answer = answers.remove(&path);
            (file, answer.expect("read answers each path it is asked"))
        })
        .collect())
}

/// A rule's matches in the files it was read for. A file with a NUL byte
/// in its first 8 KB counts as read and is matched by nothing, and in a
/// file whose name ends in `.md`, in any case, the lines inside a fenced code block are
/// skipped.
fn applied(
    logical: &str,
    control: &Control,
    rule: &Pattern,
    expressions: &Expressions,
    readings: &Readings,
) -> Patterned {
    let (texts, unreadable) = readings.texts(logical);
    let shown = pattern::shown(rule);
    let (mut findings, mut total) = (Vec::new(), 0);
    for (path, data) in &texts {
        if pattern::is_binary(data) {
            continue;
        }
        let whole = String::from_utf8_lossy(data);
        let markdown = std::path::Path::new(path.as_str())
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
        let text = if markdown {
            pattern::unfenced(&whole)
        } else {
            Cow::Borrowed(whole.as_ref())
        };
        let (found, count) = pattern::matches(expressions, shown, &text);
        total += count;
        let room = SHOWN.saturating_sub(findings.len());
        findings.extend(found.into_iter().take(room).map(|found| FileFound {
            file: path.to_string(),
            line: found.line,
            text: found.text,
            pattern: found.pattern,
        }));
    }
    Patterned {
        rule: logical.to_owned(),
        requirement: control.requirement.clone(),
        files: texts.len(),
        findings,
        omitted: (total > SHOWN).then(|| total - SHOWN),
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
