//! The owed section of `check` and the output of `owed`: each obligation
//! that reaches a file of a mounted repository under the path, with the
//! markers that name it and the files it lists that hold none, and each
//! marker that names no obligation listing its file.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose};
use schemars::JsonSchema;
use serde::Serialize;

use super::{Unreadable, Warning, referenced, under};
use crate::glob;
use crate::index::{self, Control, Mounts};
use crate::marker::{self, Held, Marker, Scanned};
use crate::records::Kind;

/// Each obligation that reaches a file of a mounted repository under the
/// path, those with an unmarked file first, then each marker that names no
/// obligation listing its file.
#[derive(Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "OwedOutput")]
pub(crate) struct Owed {
    rules: Vec<Row>,
    orphans: Vec<Orphan>,
}

/// An obligation, its markers under the path, and each file or pattern it
/// lists there that holds no marker naming it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Row {
    #[schemars(with = "BoardPath")]
    rule: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    owed_by: Option<String>,
    /// How to close the obligation once its work is committed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    close: Option<String>,
    markers: Vec<Placed>,
    unmarked: Vec<Unmarked>,
    unreadable: Vec<Unreadable>,
}

/// A marker by its file, its line and the next step it gives.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Placed {
    #[schemars(with = "BoardPath")]
    file: String,
    line: usize,
    #[schemars(with = "Prose")]
    next: String,
}

/// A file the obligation lists, or a pattern whose files it matches, that
/// holds no marker naming it: `rules::owed::unmarked`, which fails, or
/// `rules::owed::not_adopted` in a repository that holds no marker yet,
/// which warns.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Unmarked {
    code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pattern: Option<String>,
}

/// A marker that names no obligation listing its file, or gives no next
/// step: `rules::owed::orphan`.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Orphan {
    code: String,
    #[schemars(with = "BoardPath")]
    file: String,
    line: usize,
    /// The rule path the marker names.
    rule: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    next: Option<String>,
    #[schemars(with = "Prose")]
    why: String,
}

const UNMARKED: &str = "rules::owed::unmarked";
const NOT_ADOPTED: &str = "rules::owed::not_adopted";
const ORPHAN: &str = "rules::owed::orphan";

/// What the scan found: the owed section, none when the path holds no
/// obligation and no marker, the warnings for repositories with no marker,
/// and whether nothing failed.
pub(crate) struct Scan {
    pub(crate) owed: Option<Owed>,
    pub(crate) warnings: Vec<Warning>,
    pub(crate) passed: bool,
}

/// Scans the files of each mounted repository that holds `scope` or lies
/// under it for markers, and matches them with the obligations among
/// `controls`, which hold the rules of the mounts holding `scope`. Under
/// `/` the mounts' own rules are read here. Only files under `scope` give
/// findings; a repository counts as holding a marker when any of its files
/// does.
pub(crate) fn scan(
    host: &dyn Host,
    scope: &LogicalPath,
    controls: &BTreeMap<String, Control>,
) -> Result<Scan, PluginError> {
    let files = marker::held(host, scope)?;
    let readable: Vec<Scanned<'_>> = (files.iter())
        .filter_map(|file| {
            Some(Scanned {
                path: &file.path,
                source: &file.source,
                inner: &file.inner,
                blob: &file.blob,
                syntax: marker::syntax(file.path.as_str())?,
            })
        })
        .collect();
    let read = marker::scan(host, &readable)?;
    let own = own_rules(host, scope, &files, controls)?;
    let obligations: BTreeMap<&str, &Control> = (controls.iter().chain(own.controls.iter()))
        .filter(|(_, control)| control.kind() == Kind::Obligation)
        .map(|(logical, control)| (logical.as_str(), control))
        .collect();
    let rules = Rules {
        applies: applies(host, &obligations)?,
        obligations,
        controls,
        own: &own.controls,
    };
    let mut inside: Vec<&Held> = (files.iter())
        .filter(|file| under(&file.path, scope))
        .collect();
    inside.sort_by(|one, other| one.path.as_str().cmp(other.path.as_str()));
    let mut found = Found::default();
    for file in &inside {
        if let Some(Ok(markers)) = read.get(&file.path) {
            for each in markers {
                rules.place(file, each, &mut found);
            }
        }
    }
    let adopted: BTreeSet<&LogicalPath> = (files.iter())
        .filter(|file| matches!(read.get(&file.path), Some(Ok(markers)) if !markers.is_empty()))
        .map(|file| &file.repository)
        .collect();
    for (logical, control) in &rules.obligations {
        let reached = rules.reached(logical, &inside);
        if !reached.is_empty() {
            rules.unmarked(logical, control, &reached, &read, &adopted, &mut found);
        }
    }
    Ok(assembled(found.rows, found.orphans, found.waiting))
}

/// The rules the mounts hold themselves, read only under `/`, where
/// `check` has not read them; elsewhere `controls` already holds them.
fn own_rules(
    host: &dyn Host,
    scope: &LogicalPath,
    files: &[Held],
    controls: &BTreeMap<String, Control>,
) -> Result<index::Own, PluginError> {
    if *scope != LogicalPath::root() {
        return Ok(index::Own::default());
    }
    let repositories: BTreeSet<String> = (files.iter())
        .map(|file| file.repository.to_string())
        .collect();
    let holding: Vec<String> = repositories.into_iter().collect();
    let read = Mounts {
        holding: &holding,
        beneath: &[],
        held: false,
    };
    index::own(host, &read, controls)
}

/// The files each of `obligations` references in `applies_to`. A mount's
/// own rule names its files from the repository's root, which
/// `from_mount` has already moved to the board's, so they are added as
/// written; the index resolves them from the repository's root.
fn applies(
    host: &dyn Host,
    obligations: &BTreeMap<&str, &Control>,
) -> Result<BTreeMap<String, BTreeSet<LogicalPath>>, PluginError> {
    let named: Vec<&str> = (obligations.iter())
        .filter(|(_, control)| control.applies_to.as_ref().is_some_and(|to| !to.is_empty()))
        .map(|(logical, _)| *logical)
        .collect();
    let mut applies = referenced(host, &named)?;
    for logical in named {
        let written = (obligations[logical].applies_to.iter().flatten())
            .filter_map(|target| target.parse::<LogicalPath>().ok());
        (applies.entry(logical.to_owned()).or_default()).extend(written);
    }
    Ok(applies)
}

/// The rules a marker may name, and what each obligation lists.
struct Rules<'a> {
    obligations: BTreeMap<&'a str, &'a Control>,
    applies: BTreeMap<String, BTreeSet<LogicalPath>>,
    controls: &'a BTreeMap<String, Control>,
    own: &'a BTreeMap<String, Control>,
}

/// What the scan has found so far: each obligation's row, the files under
/// the path that hold a marker for each, the orphan markers, and the
/// obligations with unmarked files in each repository that holds no marker.
#[derive(Default)]
struct Found<'a> {
    rows: BTreeMap<&'a str, Row>,
    marking: BTreeMap<&'a str, BTreeSet<&'a LogicalPath>>,
    orphans: Vec<Orphan>,
    waiting: BTreeMap<LogicalPath, BTreeSet<String>>,
}

impl<'a> Rules<'a> {
    /// The rule at `logical`, the board's or a mount's own.
    fn rule(&self, logical: &str) -> Option<&'a Control> {
        self.controls.get(logical).or_else(|| self.own.get(logical))
    }

    /// Whether the obligation at `logical` lists `file`, in `applies_to` or
    /// through a pattern of its `paths`.
    fn lists(&self, logical: &str, file: &LogicalPath) -> bool {
        self.applies
            .get(logical)
            .is_some_and(|files| files.contains(file))
            || (self.obligations[logical].paths.iter().flatten())
                .any(|pattern| glob::glob(pattern, &file.as_str()[1..]))
    }

    /// The files of `inside`, sorted by path, that the obligation at
    /// `logical` lists. Each pattern is compared only with the files that
    /// start with its literal prefix, since a board that mounts many
    /// repositories holds tens of thousands of files.
    fn reached<'f>(&self, logical: &str, inside: &[&'f Held]) -> Vec<&'f Held> {
        let mut reached: BTreeSet<usize> = BTreeSet::new();
        if let Some(files) = self.applies.get(logical) {
            for file in files {
                if let Ok(at) =
                    inside.binary_search_by(|held| held.path.as_str().cmp(file.as_str()))
                {
                    reached.insert(at);
                }
            }
        }
        for pattern in self.obligations[logical].paths.iter().flatten() {
            let prefix = format!("/{}", glob::prefix(pattern));
            let first = inside.partition_point(|held| held.path.as_str() < prefix.as_str());
            let candidates = (inside[first..].iter().enumerate())
                .take_while(|(_, held)| held.path.as_str().starts_with(&prefix));
            for (at, held) in candidates {
                if glob::glob(pattern, &held.path.as_str()[1..]) {
                    reached.insert(first + at);
                }
            }
        }
        reached.into_iter().map(|at| inside[at]).collect()
    }

    /// Places the marker `each` of `file`: in its obligation's row, or as
    /// an orphan. A marker with no next step still marks its file.
    fn place(&self, file: &'a Held, each: &Marker, found: &mut Found<'a>) {
        let target = [
            each.rule.clone(),
            format!("{}{}", file.repository, each.rule),
        ]
        .into_iter()
        .find(|logical| self.rule(logical).is_some());
        let listed = target.as_deref().and_then(|logical| {
            let key = *self.obligations.get_key_value(logical)?.0;
            self.lists(key, &file.path).then_some(key)
        });
        let Some(logical) = listed else {
            found
                .orphans
                .push(orphan(file, each, target.as_deref(), self));
            return;
        };
        (found.marking.entry(logical).or_default()).insert(&file.path);
        let Some(next) = &each.next else {
            found.orphans.push(orphan(file, each, Some(logical), self));
            return;
        };
        let control = self.obligations[logical];
        let row = (found.rows.entry(logical)).or_insert_with(|| row(logical, control));
        row.markers.push(Placed {
            file: file.path.to_string(),
            line: each.line,
            next: next.clone(),
        });
    }

    /// Adds to the obligation's row each file of `reached` that it lists
    /// and that holds no marker for it: each file `applies_to` or a
    /// glob-free pattern names, and each glob none of whose files holds
    /// one. A file with no comment syntax needs none.
    fn unmarked(
        &self,
        logical: &'a str,
        control: &Control,
        reached: &[&Held],
        read: &BTreeMap<LogicalPath, Result<Vec<Marker>, String>>,
        adopted: &BTreeSet<&LogicalPath>,
        found: &mut Found<'a>,
    ) {
        let marked = |found: &Found<'_>, file: &Held| {
            (found.marking.get(logical)).is_some_and(|set| set.contains(&file.path))
        };
        let mut missing: Vec<(&Held, Option<&str>)> = Vec::new();
        let mut unreadable = Vec::new();
        let mut globbed: BTreeMap<&str, Vec<&Held>> = BTreeMap::new();
        for file in reached {
            if let Some(Err(code)) = read.get(&file.path) {
                unreadable.push(Unreadable {
                    file: file.path.to_string(),
                    code: Some(code.clone()),
                });
                continue;
            }
            if marker::syntax(file.path.as_str()).is_none() {
                continue;
            }
            let patterns: Vec<&str> = (control.paths.iter().flatten())
                .filter(|pattern| glob::glob(pattern, &file.path.as_str()[1..]))
                .map(String::as_str)
                .collect();
            let named = (self.applies.get(logical)).is_some_and(|set| set.contains(&file.path))
                || patterns.iter().any(|pattern| !globbing(pattern));
            if named {
                if !marked(found, file) {
                    missing.push((file, None));
                }
            } else {
                for pattern in patterns {
                    globbed.entry(pattern).or_default().push(file);
                }
            }
        }
        for (pattern, matched) in globbed {
            if !matched.iter().any(|file| marked(found, file)) {
                missing.push((matched[0], Some(pattern)));
            }
        }
        let row = (found.rows.entry(logical)).or_insert_with(|| row(logical, control));
        row.unreadable.extend(unreadable);
        for (file, pattern) in missing {
            let code = if adopted.contains(&file.repository) {
                UNMARKED
            } else {
                (found.waiting.entry(file.repository.clone()).or_default())
                    .insert(logical.to_owned());
                NOT_ADOPTED
            };
            row.unmarked.push(Unmarked {
                code: code.to_owned(),
                file: pattern.is_none().then(|| file.path.to_string()),
                pattern: pattern.map(str::to_owned),
            });
        }
    }
}

/// The scan's result from its rows and orphans: the rows with an unmarked
/// file first, and a warning for each repository in `waiting`, which holds
/// no marker yet, naming the obligations that list its files.
fn assembled(
    rows: BTreeMap<&str, Row>,
    mut orphans: Vec<Orphan>,
    waiting: BTreeMap<LogicalPath, BTreeSet<String>>,
) -> Scan {
    let (mut first, rest): (Vec<Row>, Vec<Row>) =
        rows.into_values().partition(|row| !row.unmarked.is_empty());
    first.extend(rest);
    orphans.sort_by(|one, other| (&one.file, one.line).cmp(&(&other.file, other.line)));
    let warnings = (waiting.into_iter())
        .map(|(repository, rules)| Warning {
            code: NOT_ADOPTED.to_owned(),
            detail: format!(
                "the repository at {repository} holds no owed marker yet, so files its \
                 obligations list are not checked for one: {}; once it holds one marker, \
                 each unmarked file fails",
                rules.into_iter().collect::<Vec<_>>().join(", ")
            ),
        })
        .collect();
    let passed = orphans.is_empty()
        && (first.iter()).all(|row| {
            row.unreadable.is_empty() && row.unmarked.iter().all(|item| item.code != UNMARKED)
        });
    let owed = (!first.is_empty() || !orphans.is_empty()).then_some(Owed {
        rules: first,
        orphans,
    });
    Scan {
        owed,
        warnings,
        passed,
    }
}

/// An empty row for the obligation at `logical`.
fn row(logical: &str, control: &Control) -> Row {
    Row {
        rule: logical.to_owned(),
        summary: control.summary.clone(),
        owed_by: control.owed(),
        close: control.kind().close(logical),
        markers: Vec::new(),
        unmarked: Vec::new(),
        unreadable: Vec::new(),
    }
}

/// An orphan finding for `found` in `file`, whose rule resolved to
/// `target`, saying why.
fn orphan(file: &Held, found: &Marker, target: Option<&str>, rules: &Rules<'_>) -> Orphan {
    let rule = &found.rule;
    let why = match target {
        None => format!("no rule is at {rule}; restore the rule, or delete the marker"),
        Some(logical) if !rules.obligations.contains_key(logical) => format!(
            "{logical} is a standing rule, and only an obligation is owed; delete the marker"
        ),
        Some(logical) if found.next.is_some() => format!(
            "the obligation {logical} does not list {}; add the file to its applies_to or \
             paths, or delete the marker",
            file.path
        ),
        Some(_) => "the marker gives no next step; write one after ` - `".to_owned(),
    };
    Orphan {
        code: ORPHAN.to_owned(),
        file: file.path.to_string(),
        line: found.line,
        rule: rule.clone(),
        next: found.next.clone(),
        why,
    }
}

/// Whether `pattern` holds a GLOB wildcard, so it names files by a
/// pattern rather than one file.
fn globbing(pattern: &str) -> bool {
    pattern.contains(['*', '?', '['])
}

#[cfg(test)]
mod tests;
