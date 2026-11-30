//! The files the budget, version and pattern rules read, each read once
//! however many rules reach it, which of them each rule could not read,
//! and each rule's row from them.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError};

use super::{Checked, Pinned, Unreadable, checked, patterns, pinned, read};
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
    /// it.
    pub(crate) fn read(
        host: &dyn Host,
        read_by: &[&String],
        files: &'a BTreeMap<String, BTreeSet<LogicalPath>>,
        unreadable: &'a BTreeMap<String, Vec<Unreadable>>,
    ) -> Result<Self, PluginError> {
        let skipped: BTreeMap<&str, &Unreadable> = (read_by.iter())
            .filter_map(|logical| unreadable.get(*logical))
            .flatten()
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

/// Each budget, version and pattern rule among `applying`, applied to its
/// files under the path, which are each read once through one `get_each`
/// however many rules reach them.
pub(super) type FileRows = (Vec<Checked>, Vec<Pinned>, Vec<patterns::Patterned>);

pub(super) fn file_rows(
    host: &dyn Host,
    applying: &[&String],
    controls: &BTreeMap<String, Control>,
    files: &BTreeMap<String, BTreeSet<LogicalPath>>,
    unreadable: &BTreeMap<String, Vec<Unreadable>>,
) -> Result<FileRows, PluginError> {
    let read_by: Vec<&String> = (applying.iter().copied())
        .filter(|logical| controls[*logical].reads_files() || patterns::reads(&controls[*logical]))
        .collect();
    let readings = Readings::read(host, &read_by, files, unreadable)?;
    let budgeted: Vec<&String> = (read_by.iter().copied())
        .filter(|logical| controls[*logical].reads_files())
        .collect();
    let (budgets, versions) = measured(&readings, &budgeted, controls)?;
    let patterned = patterns::patterned(host, &readings, &read_by, controls)?;
    Ok((budgets, versions, patterned))
}

/// Each budget control and each version control among `applying`,
/// measured over its files under the path, which are each read once. A
/// file the index marks degraded is not read; it and each file Board
/// cannot read go in the control's `unreadable`.
pub(crate) fn measure_files(
    host: &dyn Host,
    applying: &[&String],
    controls: &BTreeMap<String, Control>,
    files: &BTreeMap<String, BTreeSet<LogicalPath>>,
    unreadable: &BTreeMap<String, Vec<Unreadable>>,
) -> Result<(Vec<Checked>, Vec<Pinned>), PluginError> {
    let read_by: Vec<&String> = (applying.iter().copied())
        .filter(|logical| controls[*logical].reads_files())
        .collect();
    let readings = Readings::read(host, &read_by, files, unreadable)?;
    measured(&readings, &read_by, controls)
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
