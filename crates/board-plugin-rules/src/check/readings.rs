//! The files the budget, version and pattern rules read, each read once
//! however many rules reach it, which of them each rule could not read,
//! and each rule's row from them.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError};

use super::trees::{self, Scope, Treed};
use super::{Checked, Pinned, Unreadable, checked, contains, patterns, pinned, read};
use crate::index::Control;
use crate::records::Checker;

/// What one `get_each` read for a set of rules: each file's bytes or
/// Board's code for why it could not be read, and the files the index
/// marked degraded, which were not read.
pub(crate) struct Readings<'a> {
    files: &'a BTreeMap<String, BTreeSet<LogicalPath>>,
    unreadable: &'a BTreeMap<String, Vec<Unreadable>>,
    skipped: BTreeMap<&'a str, &'a Unreadable>,
    reads: BTreeMap<LogicalPath, Result<Vec<u8>, String>>,
}

impl<'a> Readings<'a> {
    /// Reads, through one `get_each`, every file a rule in `read_by`
    /// reaches, leaving out each file the index marks degraded for any of
    /// them, since a degraded file is degraded for every rule that reaches
    /// it, unless its only fault is a reference, which a tree rule reads
    /// through.
    pub(crate) fn read(
        host: &dyn Host,
        read_by: &[&String],
        files: &'a BTreeMap<String, BTreeSet<LogicalPath>>,
        unreadable: &'a BTreeMap<String, Vec<Unreadable>>,
    ) -> Result<Self, PluginError> {
        let skipped: BTreeMap<&str, &Unreadable> = (read_by.iter())
            .filter_map(|logical| unreadable.get(*logical))
            .flatten()
            .filter(|item| !super::reach::only_a_reference(item.code.as_deref()))
            .map(|item| (item.file.as_str(), item))
            .collect();
        let distinct: BTreeSet<&LogicalPath> = (read_by.iter())
            .flat_map(|logical| &files[*logical])
            .filter(|path| !skipped.contains_key(path.as_str()))
            .collect();
        let reads = read(host, distinct)?;
        Ok(Self {
            files,
            unreadable,
            skipped,
            reads,
        })
    }

    /// The bytes of each file the rule `logical` reaches that was read, in
    /// path order, and each file that was not: those marked degraded for
    /// this rule, those skipped as degraded for any, and those whose read
    /// failed, by file.
    pub(crate) fn texts(&self, logical: &str) -> (Vec<(&LogicalPath, &[u8])>, Vec<Unreadable>) {
        let marked = self.unreadable.get(logical).map_or(&[][..], Vec::as_slice);
        let mut failed = marked.to_vec();
        let mut texts = Vec::new();
        for path in &self.files[logical] {
            if marked.iter().any(|item| item.file == path.as_str()) {
                continue;
            }
            match self.reads.get(path) {
                Some(Ok(data)) => texts.push((path, data.as_slice())),
                Some(Err(code)) => failed.push(Unreadable {
                    file: path.to_string(),
                    code: Some(code.clone()),
                }),
                None => failed.extend(self.skipped.get(path.as_str()).map(|item| (*item).clone())),
            }
        }
        failed.sort_by(|a, b| a.file.cmp(&b.file));
        failed.dedup_by(|a, b| a.file == b.file);
        (texts, failed)
    }
}

/// Each budget, version, pattern, tree, exists and contains rule among
/// `applying`, applied to its files under the path, which are each read
/// once through one `get_each` however many rules reach them. A pattern or
/// contains rule that could not be applied carries why.
pub(crate) struct FileRows {
    pub(crate) budgets: Vec<Checked>,
    pub(crate) versions: Vec<Pinned>,
    pub(crate) patterns: Vec<patterns::Applied>,
    pub(crate) trees: Vec<Treed>,
    pub(crate) contains: Vec<contains::Applied>,
}

/// What [`file_rows`] reads under: the path, the mounts, the files each
/// rule reaches there, and those the index marks degraded.
pub(crate) struct Reach<'a> {
    pub(crate) path: &'a LogicalPath,
    pub(crate) mounts: &'a [LogicalPath],
    pub(crate) files: &'a BTreeMap<String, BTreeSet<LogicalPath>>,
    pub(crate) unreadable: &'a BTreeMap<String, Vec<Unreadable>>,
}

/// The rows of every rule among `applying` that `check` applies to files.
/// A file the index marks degraded is not read; it and each file Board
/// cannot read go in the rule's `unreadable`.
pub(crate) fn file_rows(
    host: &dyn Host,
    applying: &[&String],
    controls: &BTreeMap<String, Control>,
    reach: &Reach,
) -> Result<FileRows, PluginError> {
    let reads = |control: &Control| {
        control.reads_files()
            || patterns::reads(control)
            || contains::reads(control)
            || trees::tree_of(control).is_some()
    };
    let read_by: Vec<&String> = (applying.iter().copied())
        .filter(|logical| reads(&controls[*logical]))
        .collect();
    let readings = Readings::read(host, &read_by, reach.files, reach.unreadable)?;
    let budgeted: Vec<&String> = (read_by.iter().copied())
        .filter(|logical| controls[*logical].reads_files())
        .collect();
    let (budgets, versions) = measured(&readings, &budgeted, controls)?;
    let patterns = patterns::patterned(host, &readings, &read_by, controls)?;
    let scope = Scope {
        path: reach.path,
        mounts: reach.mounts,
        files: reach.files,
    };
    let contains = contains::contained(host, &readings, &read_by, controls, &scope)?;
    let tree_rules: Vec<&String> = (applying.iter().copied())
        .filter(|logical| trees::reads(&controls[*logical]))
        .collect();
    let trees = trees::treed(host, &readings, &tree_rules, controls, &scope)?;
    Ok(FileRows {
        budgets,
        versions,
        patterns,
        trees,
        contains,
    })
}

/// Each budget control and each version control among `read_by`, measured
/// over the files `readings` read for it.
fn measured(
    readings: &Readings,
    read_by: &[&String],
    controls: &BTreeMap<String, Control>,
) -> Result<(Vec<Checked>, Vec<Pinned>), PluginError> {
    let (mut budgets, mut versions) = (Vec::new(), Vec::new());
    for logical in read_by {
        let control = &controls[*logical];
        let (texts, failed) = readings.texts(logical);
        match &control.checker {
            Some(Checker::Budget(budget)) => {
                if let Some(known) = budget.known() {
                    budgets.push(checked(logical, control, known, budget.max, &texts, failed));
                }
            }
            Some(Checker::Version(rule)) => {
                versions.push(pinned(logical, control, rule, &texts, failed)?);
            }
            _ => {}
        }
    }
    Ok((budgets, versions))
}
