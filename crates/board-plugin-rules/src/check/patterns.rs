//! The pattern rules `check` applies: each rule's pattern file matched
//! against the files its `paths` cover under the path checked.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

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
/// for it. Each pattern file is read once, through one `get_each`, and
/// compiled once per rule; one Board cannot read is
/// `rules::checker::unreadable`, and an invalid expression is
/// `rules::pattern::invalid`.
pub(crate) fn patterned(
    host: &dyn Host,
    readings: &Readings,
    read_by: &[&String],
    controls: &BTreeMap<String, Control>,
) -> Result<Vec<Patterned>, PluginError> {
    let rules: Vec<(&String, &Control, &Pattern)> = (read_by.iter())
        .filter_map(|logical| {
            let control = &controls[*logical];
            rule_of(control).map(|rule| (*logical, control, rule))
        })
        .collect();
    let sources = sources(host, &rules)?;
    (rules.into_iter())
        .map(|(logical, control, rule)| {
            let expressions = pattern::expressions(logical, rule, &sources[rule.file.as_str()])?;
            Ok(applied(logical, control, rule, &expressions, readings))
        })
        .collect()
}

/// The bytes of each pattern file `rules` name, by the path each rule
/// gives.
fn sources<'a>(
    host: &dyn Host,
    rules: &[(&'a String, &Control, &'a Pattern)],
) -> Result<BTreeMap<&'a str, Vec<u8>>, PluginError> {
    let mut named: BTreeMap<&str, (&str, LogicalPath)> = BTreeMap::new();
    for (control, _, rule) in rules {
        if !named.contains_key(rule.file.as_str()) {
            named.insert(&rule.file, (control.as_str(), logical(&rule.file)?));
        }
    }
    let asked: BTreeSet<&LogicalPath> = named.values().map(|(_, path)| path).collect();
    let mut answers = read(host, asked)?;
    (named.into_iter())
        .map(|(file, (control, path))| match answers.remove(&path) {
            Some(Ok(bytes)) => Ok((file, bytes)),
            Some(Err(code)) => Err(pattern::unreadable(control, file, &code)),
            None => unreachable!("read answers each path it is asked"),
        })
        .collect()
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
