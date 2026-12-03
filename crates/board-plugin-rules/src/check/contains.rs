//! The contains rules `check` applies: each rule's pattern file looked for
//! in the files its `paths` cover, judged in each repository on its own,
//! as an exists rule is.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose};
use regex::Regex;
use schemars::JsonSchema;
use serde::Serialize;

use super::patterns::files;
use super::reach::{Reached, reach};
use super::readings::Readings;
use super::trees::{Scope, named, repository_of};
use super::{Unreadable, under};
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

/// A contains rule, how many of its text files were read, and each
/// expression they lack, at most 20.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Contained {
    pub(crate) rule: String,
    pub(crate) requirement: String,
    /// Whether every file must match every expression, or only some file
    /// each one.
    pub(crate) each: bool,
    /// The text files read; a binary file is left out and counted in
    /// `binary`.
    pub(crate) files: usize,
    /// The files left out as binary: those with a NUL byte in their first
    /// 8 KB.
    pub(crate) binary: usize,
    /// Each expression the files lack, by its line in the pattern file, in
    /// line order.
    pub(crate) lacking: Vec<Lacking>,
    /// How many expressions are left out of `lacking` past the first 20;
    /// null when none is.
    pub(crate) omitted: Option<usize>,
    /// The repositories under the path, by display path, that the rule's
    /// paths name and reach no file in, which fails it as an exists rule
    /// fails.
    pub(crate) missing: Vec<String>,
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
        self.lacking.is_empty() && self.missing.is_empty() && self.unreadable.is_empty()
    }
}

/// An expression the files lack: its line in the pattern file and, for a
/// rule whose `each` is true, the first 20 files that lack it, or for one
/// whose `each` is false, the first 20 repositories in which no file
/// matches it. It never quotes the expression or a file's text.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Lacking {
    pub(crate) line: usize,
    /// The files that lack the expression, in path order; empty for a rule
    /// whose `each` is false.
    pub(crate) files: Vec<String>,
    /// The repositories, by display path, in which no file matches the
    /// expression; empty for a rule whose `each` is true.
    pub(crate) repositories: Vec<String>,
    /// How many files or repositories are left out past the first 20; null
    /// when none is.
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
    scope: &Scope,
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
                Ok(bytes) => {
                    pattern::numbered(logical, &rule.file, false, bytes).map(|expressions| {
                        let read = Read {
                            readings,
                            scope,
                            expressions: &expressions,
                        };
                        applied(logical, control, rule, &read)
                    })
                }
                Err(code) => Err(pattern::unreadable(logical, &rule.file, code)),
            };
            (logical.clone(), applied)
        })
        .collect())
}

/// What a rule's row is judged from: the files read, the path checked
/// with the mounts, and the rule's compiled expressions.
struct Read<'a> {
    readings: &'a Readings<'a>,
    scope: &'a Scope<'a>,
    expressions: &'a [(usize, String, Regex)],
}

/// A rule's row from the files it was read for, judged in each repository
/// on its own. A file with a NUL byte in its first 8 KB is left out and
/// counted in `binary`.
fn applied(logical: &str, control: &Control, rule: &Contains, read: &Read) -> Contained {
    let mounts = read.scope.mounts;
    let (texts, unreadable) = read.readings.texts(logical);
    let reached: BTreeSet<LogicalPath> = (texts.iter().map(|(path, _)| (*path).clone()))
        .chain(unreadable.iter().filter_map(|item| item.file.parse().ok()))
        .collect();
    let missing = (named(control, mounts).into_iter())
        .filter(|repository| under(repository, read.scope.path))
        .filter(|repository| {
            !reached
                .iter()
                .any(|file| repository_of(file, mounts) == *repository)
        })
        .map(|repository| repository.to_string())
        .collect();
    let binary = texts
        .iter()
        .filter(|(_, data)| pattern::is_binary(data))
        .count();
    // In path order, as `texts` lists them, each with its repository.
    let texts: Vec<(String, LogicalPath, String)> = (texts.iter())
        .filter(|(_, data)| !pattern::is_binary(data))
        .map(|(path, data)| {
            let text = String::from_utf8_lossy(data).into_owned();
            (path.to_string(), repository_of(path, mounts), text)
        })
        .collect();
    let repositories: BTreeSet<&LogicalPath> =
        texts.iter().map(|(_, repository, _)| repository).collect();
    let lacking: Vec<Lacking> = (read.expressions.iter())
        .filter_map(|(line, _, expression)| {
            let lacks = |(_, _, text): &&(String, LogicalPath, String)| !expression.is_match(text);
            let listed: Vec<String> = if rule.each() {
                texts
                    .iter()
                    .filter(lacks)
                    .map(|(path, _, _)| path.clone())
                    .collect()
            } else {
                (repositories.iter())
                    .filter(|repository| {
                        (texts.iter())
                            .filter(|(_, held, _)| held == **repository)
                            .all(|text| lacks(&text))
                    })
                    .map(ToString::to_string)
                    .collect()
            };
            (!listed.is_empty()).then(|| {
                let left = listed.len().saturating_sub(SHOWN);
                let shown: Vec<String> = listed.into_iter().take(SHOWN).collect();
                let (files, repositories) = if rule.each() {
                    (shown, Vec::new())
                } else {
                    (Vec::new(), shown)
                };
                Lacking {
                    line: *line,
                    files,
                    repositories,
                    omitted: (left > 0).then_some(left),
                }
            })
        })
        .collect();
    let total = lacking.len();
    Contained {
        rule: logical.to_owned(),
        requirement: control.requirement.clone(),
        each: rule.each(),
        files: texts.len(),
        binary,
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

/// Widens what each contains rule that applies reaches when `scope` lies
/// inside a repository below its root: the rule is then judged by every
/// file it reaches in that repository, so a check of one folder never
/// reads `lacking` because the matching file lies in another. Files in
/// other repositories are not added. A check at a repository's root or
/// above it reads nothing more.
pub(crate) fn widen(
    host: &dyn Host,
    scope: &LogicalPath,
    mounts: &[LogicalPath],
    controls: &BTreeMap<String, Control>,
    reached: &mut Reached,
) -> Result<(), PluginError> {
    let home = repository_of(scope, mounts);
    let rules: Vec<&String> = (reached.applying.iter())
        .filter(|logical| reads(&controls[*logical]))
        .collect();
    if home == *scope || rules.is_empty() {
        return Ok(());
    }
    let inside = |path: &LogicalPath| repository_of(path, mounts) == home;
    let mut wide = reach(host, &home, controls)?;
    for logical in rules {
        let files = reached.files.entry(logical.clone()).or_default();
        files.extend(
            wide.files
                .remove(logical)
                .into_iter()
                .flatten()
                .filter(inside),
        );
        let marked = reached.unreadable.entry(logical.clone()).or_default();
        let more: Vec<Unreadable> = (wide.unreadable.remove(logical).into_iter().flatten())
            .filter(|item| item.file.parse().is_ok_and(|path| inside(&path)))
            .filter(|item| !marked.iter().any(|known| known.file == item.file))
            .collect();
        marked.extend(more);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
