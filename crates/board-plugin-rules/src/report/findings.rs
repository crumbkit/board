//! The report rows of the rules `check` applies to files: budgets and
//! version rules, and the pattern, tree, exists and contains rules
//! `rules/report/v3` added.

use std::collections::BTreeMap;

use board_model::LogicalPath;
use board_ops::PluginError;

use super::place::Place;
use super::{
    BrokenLink, Found, Lack, LevelOver, Outcome, Refused, Row, Severity, Source, TooDeep,
    budget_row, cut, unreadable_row, version_row,
};
use crate::check::contains::Contained;
use crate::check::patterns::Patterned;
use crate::check::trees::{self, Treed};
use crate::check::{self, FileRows};
use crate::index::Control;

/// The repository a report measures: its path in the board, `/` for the
/// board's own tree, and its name.
pub(crate) struct Home<'a> {
    pub(crate) path: LogicalPath,
    pub(crate) name: &'a str,
}

impl<'a> Home<'a> {
    /// The repository `place` reads, named `name`.
    pub(crate) fn of(place: &Place, name: &'a str) -> Self {
        let path =
            (place.mount.as_ref()).map_or_else(LogicalPath::root, |(mount, _)| mount.clone());
        Self { path, name }
    }

    /// The exists and contains rules among `controls` that name this
    /// repository, which reach it whether or not it holds one of their
    /// files.
    pub(crate) fn holding_rules(
        &self,
        controls: &BTreeMap<String, Control>,
        mounts: &[LogicalPath],
    ) -> Vec<String> {
        (controls.iter())
            .filter(|(_, control)| {
                trees::holds(control) && trees::named(control, mounts).contains(&self.path)
            })
            .map(|(logical, _)| logical.clone())
            .collect()
    }
}

/// Each row of `rows`, by the logical path of its rule.
pub(super) fn file_rows(
    place: &Place,
    home: &Home,
    controls: &BTreeMap<String, Control>,
    rows: FileRows,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Vec<(String, Row)> {
    let mut out = Vec::new();
    for budget in rows.budgets {
        let row = budget_row(place, &controls[&budget.rule], &budget, source, refused);
        out.push((budget.rule, row));
    }
    for pinned in rows.versions {
        let row = version_row(place, &controls[&pinned.rule], &pinned, source, refused);
        out.push((pinned.rule, row));
    }
    for (logical, applied) in rows.patterns {
        let control = &controls[&logical];
        let row = match applied {
            Ok(patterned) => pattern_row(place, control, &patterned, source, refused),
            Err(error) => unapplied_row(place, &logical, control, error, source, refused),
        };
        out.push((logical, row));
    }
    for treed in rows.trees {
        let row = tree_row(place, home, &controls[&treed.rule], &treed, source, refused);
        out.push((treed.rule.clone(), row));
    }
    for (logical, applied) in rows.contains {
        let control = &controls[&logical];
        let row = match applied {
            Ok(contained) => contains_row(place, home, control, &contained, source, refused),
            Err(error) => unapplied_row(place, &logical, control, error, source, refused),
        };
        out.push((logical, row));
    }
    out
}

/// A contains rule's row: `missing` when it reaches no file in the
/// repository, `lacking` with each expression its files lack, or `within`,
/// or `unreadable` when a file it reaches cannot be read.
fn contains_row(
    place: &Place,
    home: &Home,
    control: &Control,
    contained: &Contained,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Row {
    let mut row = Row::of(&place.id(&contained.rule, source), source, Some(control));
    let home_path = home.path.to_string();
    // A lack in another repository than `home` is that repository's row's.
    row.lacking = (contained.lacking.iter())
        .filter(|lack| contained.each || lack.repositories.contains(&home_path))
        .map(|lack| Lack {
            line: count(lack.line),
            files: place.all_relative(&lack.files),
            omitted: count(lack.omitted.unwrap_or(0)),
        })
        .collect();
    row.omitted.lacking = count(contained.omitted.unwrap_or(0));
    row.result = if contained.missing.contains(&home_path) {
        row.missing = vec![home.name.to_owned()];
        Outcome::Missing
    } else if row.lacking.is_empty() {
        Outcome::Within
    } else {
        Outcome::Lacking
    };
    unreadable_row(&mut row, &contained.unreadable, refused);
    row
}

/// A pattern rule's row: `matched` with its findings, or `within`, or
/// `unreadable` when a file it reaches cannot be read.
fn pattern_row(
    place: &Place,
    control: &Control,
    patterned: &Patterned,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Row {
    let mut row = Row::of(&place.id(&patterned.rule, source), source, Some(control));
    row.result = if patterned.findings.is_empty() {
        Outcome::Within
    } else {
        Outcome::Matched
    };
    row.findings = (patterned.findings.iter())
        .map(|found| Found {
            file: place.relative(&found.file),
            line: count(found.line),
            text: found.text.clone(),
        })
        .collect();
    row.omitted.findings = count(patterned.omitted.unwrap_or(0));
    unreadable_row(&mut row, &patterned.unreadable, refused);
    row
}

/// The row of a pattern or contains rule whose file Board cannot read or
/// whose expression is invalid: `unreadable` with the code, and one refusal.
fn unapplied_row(
    place: &Place,
    logical: &str,
    control: &Control,
    error: PluginError,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Row {
    let id = place.id(logical, source);
    let mut row = Row::of(&id, source, Some(control));
    row.result = Outcome::Unreadable;
    row.code = Some(error.code.clone());
    refused.push(Refused {
        code: error.code,
        severity: Severity::Refusal,
        rules: vec![id],
        message: error.message,
    });
    row
}

/// A tree or exists rule's row. A tree rule is `over` when a doc is over
/// its level's budget or too deep, `unlinked` when its only findings are
/// unreached docs or broken links, and `within` when it finds nothing; an
/// exists rule is `missing` when the repository holds none of its files.
/// Either is `unreadable` when a file it reaches cannot be read.
fn tree_row(
    place: &Place,
    home: &Home,
    control: &Control,
    treed: &Treed,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Row {
    let mut row = Row::of(&place.id(&treed.rule, source), source, Some(control));
    let all = &treed.all;
    let relative = |file: &String| place.relative(file);
    let over: Vec<LevelOver> = (all.over_level.iter())
        .map(|doc| LevelOver {
            file: relative(&doc.file),
            level: count(doc.level),
            used: doc.used,
            max: doc.max,
        })
        .collect();
    let deep: Vec<TooDeep> = (all.too_deep.iter())
        .map(|doc| TooDeep {
            file: relative(&doc.file),
            level: count(doc.level),
        })
        .collect();
    let broken: Vec<BrokenLink> = (all.broken_links.iter())
        .map(|link| BrokenLink {
            file: relative(&link.file),
            line: count(link.line),
            target: link.target.clone(),
        })
        .collect();
    (row.over_level, row.omitted.over_level) = cut(over);
    (row.too_deep, row.omitted.too_deep) = cut(deep);
    (row.broken_links, row.omitted.broken_links) = cut(broken);
    (row.unreached, row.omitted.unreached) = cut(all.unreached.iter().map(relative).collect());
    (row.files, row.omitted.files) = cut(place.all_relative(&all.files));
    if all.missing.contains(&home.path.to_string()) {
        row.missing = vec![home.name.to_owned()];
    }
    row.result = if !row.missing.is_empty() {
        Outcome::Missing
    } else if !(all.over_level.is_empty() && all.too_deep.is_empty()) {
        Outcome::Over
    } else if !(all.unreached.is_empty() && all.broken_links.is_empty()) {
        Outcome::Unlinked
    } else {
        Outcome::Within
    };
    unreadable_row(&mut row, &treed.unreadable, refused);
    row
}

/// `n` as a count a report holds.
fn count(n: usize) -> u64 {
    u64::try_from(n).expect("a count fits in u64")
}

/// The rows `check` would give the rules among `applying`, read under
/// `scope`, for a report on `home`.
pub(super) fn measured(
    host: &dyn board_ops::Host,
    applying: &[&String],
    controls: &BTreeMap<String, Control>,
    reached: &check::Reached,
    scope: &LogicalPath,
    mounts: &[LogicalPath],
) -> Result<FileRows, PluginError> {
    let reach = check::Reach {
        path: scope,
        mounts,
        files: &reached.files,
        unreadable: &reached.unreadable,
    };
    check::file_rows(host, applying, controls, &reach)
}

#[cfg(test)]
mod tests;
