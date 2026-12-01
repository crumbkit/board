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

use super::{Unreadable, referenced, under};
use crate::glob;
use crate::index::{self, Control, Mounts};
use crate::marker::{self, Held, Marker, Mounted, Scanned};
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
    /// Why the obligation holds no marker under the path, when every file
    /// it lists there has no comment syntax or is deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    note: Option<String>,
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
/// holds no marker naming it: `rules::owed::unmarked`, which fails;
/// `rules::owed::deleted`, which fails when every file the obligation
/// lists under the path is deleted; or `rules::owed::not_adopted` in place
/// of either in a repository that holds no marker yet, which only warns.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Unmarked {
    code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pattern: Option<String>,
    /// Why a `rules::owed::not_adopted` entry only warns.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    why: Option<String>,
}

/// A marker that names no obligation listing its file, or gives no next
/// step: `rules::owed::orphan`. Or the first marker a repository holds for
/// an obligation when no file of the repository holds the adoption line:
/// `rules::owed::undeclared`.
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
const DELETED: &str = "rules::owed::deleted";
const NOT_ADOPTED: &str = "rules::owed::not_adopted";
const ORPHAN: &str = "rules::owed::orphan";
const UNDECLARED: &str = "rules::owed::undeclared";

/// What the scan found: the owed section, none when the path holds no
/// obligation and no marker, and whether nothing failed. A repository with
/// no marker yet is reported only in the section, never as a warning,
/// since the session-start mod prints every warning.
pub(crate) struct Scan {
    pub(crate) owed: Option<Owed>,
    pub(crate) passed: bool,
}

/// Scans the files of each mounted repository that holds `scope` or lies
/// under it for markers, and matches them with the obligations among
/// `controls`, which hold the rules of the mounts holding `scope`. Under
/// `/` the mounts' own rules are read here. Only files under `scope` give
/// findings; a repository has adopted markers when any of its files holds
/// a marker or the adoption line, and a repository with a marker that
/// answers an obligation must hold the adoption line, which a discharge
/// leaves in place.
pub(crate) fn scan(
    host: &dyn Host,
    scope: &LogicalPath,
    controls: &BTreeMap<String, Control>,
) -> Result<Scan, PluginError> {
    let mounted = marker::held(host, scope)?;
    let files = &mounted.files;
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
    let own = own_rules(host, scope, files, controls)?;
    let obligations: BTreeMap<&str, &Control> = (controls.iter().chain(own.controls.iter()))
        .filter(|(_, control)| control.kind() == Kind::Obligation)
        .map(|(logical, control)| (logical.as_str(), control))
        .collect();
    let rules = Rules {
        applies: applies(host, &obligations)?,
        obligations,
        controls,
        own: &own.controls,
        mounted: &mounted,
    };
    let mut inside: Vec<&Held> = (files.iter())
        .filter(|file| under(&file.path, scope))
        .collect();
    inside.sort_by(|one, other| one.path.as_str().cmp(other.path.as_str()));
    let mut found = Found::default();
    for file in &inside {
        if let Some(Ok(markers)) = read.get(&file.path) {
            for each in markers.iter().filter(|each| !each.adopts()) {
                rules.place(file, each, &mut found);
            }
        }
    }
    let adopted: BTreeSet<&LogicalPath> = (files.iter())
        .filter(|file| matches!(read.get(&file.path), Some(Ok(markers)) if !markers.is_empty()))
        .map(|file| &file.repository)
        .collect();
    let declared: BTreeSet<&LogicalPath> = (files.iter())
        .filter(|file| {
            matches!(read.get(&file.path), Some(Ok(markers))
                if markers.iter().any(Marker::adopts))
        })
        .map(|file| &file.repository)
        .collect();
    let unsigned: Vec<Orphan> = (found.first.iter())
        .filter(|(repository, _)| !declared.contains(*repository))
        .map(|(_, (file, each))| undeclared(file, each))
        .collect();
    found.orphans.extend(unsigned);
    let repositories: BTreeSet<&LogicalPath> = files.iter().map(|file| &file.repository).collect();
    for (logical, control) in &rules.obligations {
        let reached = rules.reached(logical, &inside);
        if reached.is_empty() {
            let listed = rules.listed(logical, scope, &inside, &repositories);
            if listed.present {
                // A listed file with no comment syntax is there, so only a
                // deleted file that would have held a marker is reported.
                let commented: Vec<&Gone<'_>> = (listed.gone.iter())
                    .filter(|gone| {
                        (gone.file.as_deref()).is_some_and(|file| marker::syntax(file).is_some())
                    })
                    .collect();
                if commented.is_empty() {
                    Rules::uncommented(logical, control, &mut found);
                } else {
                    Rules::gone(logical, control, &commented, false, &adopted, &mut found);
                }
            } else if !listed.gone.is_empty() {
                let gone: Vec<&Gone<'_>> = listed.gone.iter().collect();
                Rules::gone(logical, control, &gone, true, &adopted, &mut found);
            }
        } else {
            rules.unmarked(logical, control, &reached, &read, &adopted, &mut found);
        }
    }
    Ok(assembled(found.rows, found.orphans))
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
    mounted: &'a Mounted,
}

/// What the scan has found so far: each obligation's row, the files under
/// the path that hold a marker for each, the orphan markers, and the first
/// marker each repository holds for an obligation.
#[derive(Default)]
struct Found<'a> {
    rows: BTreeMap<&'a str, Row>,
    marking: BTreeMap<&'a str, BTreeSet<&'a LogicalPath>>,
    orphans: Vec<Orphan>,
    first: BTreeMap<&'a LogicalPath, (&'a Held, Marker)>,
}

/// Why an obligation whose files under the path all lack comment syntax
/// holds no marker there.
const UNCOMMENTED: &str =
    "no file it lists under the path has comment syntax, such as JSON, so none needs a marker";

/// What a board that judges an orphan marker holds: the rule at the
/// marker's path, or only another rule in the same folder.
enum Judged {
    Rule(String),
    Folder,
}

/// What an obligation lists under the path, as [`Rules::listed`] finds it.
#[derive(Default)]
struct Listed<'f> {
    present: bool,
    gone: Vec<Gone<'f>>,
}

/// A file or pattern an obligation lists under the path that names no
/// file there any more, with the repository it would lie in.
struct Gone<'f> {
    file: Option<String>,
    pattern: Option<&'f str>,
    repository: &'f LogicalPath,
}

impl<'a> Rules<'a> {
    /// The rule at `logical`, the board's or a mount's own.
    fn rule(&self, logical: &str) -> Option<&'a Control> {
        self.controls.get(logical).or_else(|| self.own.get(logical))
    }

    /// Whether the board or a mount holds a rule whose path starts with
    /// `prefix`.
    fn holds_under(&self, prefix: &str) -> bool {
        use std::ops::Bound::{Included, Unbounded};
        [self.controls, self.own].iter().any(|rules| {
            (rules.range::<str, _>((Included(prefix), Unbounded)).next())
                .is_some_and(|(logical, _)| logical.starts_with(prefix))
        })
    }

    /// Whether this check judges a marker in `file` that names `rule` and
    /// that no obligation listing the file answers, and what it found
    /// there to say why. Two boards judge it: the repository itself, and the
    /// board that mounts the repository, which is the nearest mount above
    /// it or else the checking board. Either judges it when it holds the
    /// rule's path or another rule in the same folder. A board that holds
    /// neither, such as another board that mounts the repository without
    /// holding its rules, does not judge the marker, so it gives no
    /// orphan.
    fn judged(&self, file: &Held, rule: &str) -> Option<Judged> {
        let mut enclosing = self.mounted.enclosing(&file.path).skip(1);
        let home = enclosing.next().map_or("", LogicalPath::as_str);
        let judges = [file.repository.as_str(), home];
        let held = (judges.iter())
            .map(|root| format!("{root}{rule}"))
            .find(|logical| self.rule(logical).is_some());
        if let Some(held) = held {
            return Some(Judged::Rule(held));
        }
        let folder = &rule[..=rule.rfind('/')?];
        (folder.len() > 1
            && judges
                .iter()
                .any(|root| self.holds_under(&format!("{root}{folder}"))))
        .then_some(Judged::Folder)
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

    /// Places the marker `each` of `file`: in the row of the first
    /// obligation at its path that lists the file, read from the root of
    /// each mount that holds the file, the deepest first, then from the
    /// board's; or as an orphan when a board that judges it says so.
    /// A marker with no next step still marks its file.
    fn place(&self, file: &'a Held, each: &Marker, found: &mut Found<'a>) {
        let roots = (self.mounted.enclosing(&file.path))
            .map(LogicalPath::as_str)
            .chain([""]);
        let listed = roots
            .map(|root| format!("{root}{}", each.rule))
            .find_map(|logical| {
                let key = *self.obligations.get_key_value(logical.as_str())?.0;
                self.lists(key, &file.path).then_some(key)
            });
        let Some(logical) = listed else {
            match self.judged(file, &each.rule) {
                Some(Judged::Rule(target)) => {
                    (found.orphans).push(orphan(file, each, Some(&target), self));
                }
                Some(Judged::Folder) => found.orphans.push(orphan(file, each, None, self)),
                None => {}
            }
            return;
        };
        (found.marking.entry(logical).or_default()).insert(&file.path);
        (found.first.entry(&file.repository)).or_insert_with(|| (file, each.clone()));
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
        let commented = reached
            .iter()
            .any(|file| marker::syntax(file.path.as_str()).is_some());
        let row = (found.rows.entry(logical)).or_insert_with(|| row(logical, control));
        row.unreadable.extend(unreadable);
        if !commented {
            row.note = Some(UNCOMMENTED.to_owned());
        }
        for (file, pattern) in missing {
            row.unmarked.push(entry(
                UNMARKED,
                pattern.is_none().then(|| file.path.to_string()),
                pattern,
                &file.repository,
                adopted,
            ));
        }
    }

    /// What the obligation at `logical`, which reaches no file with a
    /// marker scan, lists under `scope` in one of `repositories`: whether
    /// any file it lists is there, such as a JSON file, and each glob-free
    /// entry that names neither a file nor a folder there and each glob
    /// that matches no file of `inside`. Board lists a JSON file of a
    /// mount at its path without `.json`, so that path counts as the file.
    fn listed<'f>(
        &'f self,
        logical: &str,
        scope: &LogicalPath,
        inside: &[&Held],
        repositories: &BTreeSet<&'f LogicalPath>,
    ) -> Listed<'f> {
        let within = |path: &str| {
            let below = |root: &str| {
                root == "/"
                    || path
                        .strip_prefix(root)
                        .is_some_and(|rest| rest.starts_with('/'))
            };
            if !below(scope.as_str()) && path != scope.as_str() {
                return None;
            }
            (repositories.iter())
                .find(|repository| below(repository.as_str()))
                .copied()
        };
        let at = |path: &str| {
            let first = inside.partition_point(|held| held.path.as_str() < path);
            inside.get(first).is_some_and(|held| {
                let held = held.path.as_str();
                held == path
                    || held
                        .strip_prefix(path)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
        };
        let named_there = |path: &str| at(path) || path.strip_suffix(".json").is_some_and(at);
        let matched = |pattern: &str| {
            let prefix = format!("/{}", glob::prefix(pattern));
            let first = inside.partition_point(|held| held.path.as_str() < prefix.as_str());
            (inside[first..].iter())
                .take_while(|held| held.path.as_str().starts_with(&prefix))
                .any(|held| {
                    let path = held.path.as_str();
                    glob::glob(pattern, &path[1..])
                        || (json(&held.inner) && !json(path))
                            && glob::glob(pattern, &format!("{}.json", &path[1..]))
                })
        };
        let control = self.obligations[logical];
        let mut named: BTreeSet<String> = (self.applies.get(logical).into_iter().flatten())
            .map(ToString::to_string)
            .collect();
        let mut globs = Vec::new();
        for pattern in control.paths.iter().flatten() {
            if globbing(pattern) {
                globs.push(pattern.as_str());
            } else {
                named.insert(format!("/{pattern}"));
            }
        }
        let mut listed = Listed::default();
        for path in named {
            let Some(repository) = within(&path) else {
                continue;
            };
            if named_there(&path) {
                listed.present = true;
            } else {
                listed.gone.push(Gone {
                    file: Some(path),
                    pattern: None,
                    repository,
                });
            }
        }
        for pattern in globs {
            let Some(repository) = within(&format!("/{}", glob::prefix(pattern))) else {
                continue;
            };
            if matched(pattern) {
                listed.present = true;
            } else {
                listed.gone.push(Gone {
                    file: None,
                    pattern: Some(pattern),
                    repository,
                });
            }
        }
        listed
    }

    /// Adds the row of an obligation whose files under the path all lack
    /// comment syntax, such as JSON, so none needs a marker.
    fn uncommented(logical: &'a str, control: &Control, found: &mut Found<'a>) {
        let row = (found.rows.entry(logical)).or_insert_with(|| row(logical, control));
        row.note = Some(UNCOMMENTED.to_owned());
    }

    /// Adds the row of an obligation that reaches no file with comment
    /// syntax under the path, with each entry of `gone` as
    /// `rules::owed::deleted`, so the check fails until the close line
    /// deletes the obligation or the files are restored. `every` says no
    /// listed file or glob matched, so a glob in `gone` matched nothing;
    /// otherwise the files left lack comment syntax, such as JSON, and
    /// `gone` holds the deleted files that had it.
    fn gone(
        logical: &'a str,
        control: &Control,
        gone: &[&Gone<'_>],
        every: bool,
        adopted: &BTreeSet<&LogicalPath>,
        found: &mut Found<'a>,
    ) {
        let row = (found.rows.entry(logical)).or_insert_with(|| row(logical, control));
        let which = if every {
            "every file it lists under the path is deleted"
        } else {
            "a file with comment syntax it lists under the path is deleted, and the files \
             left have none"
        };
        row.note = Some(format!(
            "{which}; if its work is committed, run its close line, otherwise restore the \
             files or list where they moved"
        ));
        for each in gone {
            row.unmarked.push(entry(
                DELETED,
                each.file.clone(),
                each.pattern,
                each.repository,
                adopted,
            ));
        }
    }
}

/// An unmarked entry coded `code`, or `rules::owed::not_adopted` with why
/// it only warns when `repository` holds no marker yet.
fn entry(
    code: &str,
    file: Option<String>,
    pattern: Option<&str>,
    repository: &LogicalPath,
    adopted: &BTreeSet<&LogicalPath>,
) -> Unmarked {
    let (code, why) = if adopted.contains(repository) {
        (code, None)
    } else {
        let why = format!(
            "the repository at {repository} holds no owed marker and no adoption line yet, \
             so this entry only warns and does not fail the check; once the repository \
             holds either, each entry like it there fails"
        );
        (NOT_ADOPTED, Some(why))
    };
    Unmarked {
        code: code.to_owned(),
        file,
        pattern: pattern.map(str::to_owned),
        why,
    }
}

/// The scan's result from its rows and orphans: the rows with an unmarked
/// file first. An entry coded `rules::owed::not_adopted` does not fail.
fn assembled(rows: BTreeMap<&str, Row>, mut orphans: Vec<Orphan>) -> Scan {
    let (mut first, rest): (Vec<Row>, Vec<Row>) =
        rows.into_values().partition(|row| !row.unmarked.is_empty());
    first.extend(rest);
    orphans.sort_by(|one, other| (&one.file, one.line).cmp(&(&other.file, other.line)));
    let passed = orphans.is_empty()
        && (first.iter()).all(|row| {
            row.unreadable.is_empty() && row.unmarked.iter().all(|item| item.code == NOT_ADOPTED)
        });
    let owed = (!first.is_empty() || !orphans.is_empty()).then_some(Owed {
        rules: first,
        orphans,
    });
    Scan { owed, passed }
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
        note: None,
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

/// An undeclared finding for `found`, the first marker `file`'s repository
/// holds for an obligation, when no file of the repository holds the
/// adoption line.
fn undeclared(file: &Held, found: &Marker) -> Orphan {
    let repository = &file.repository;
    Orphan {
        code: UNDECLARED.to_owned(),
        file: file.path.to_string(),
        line: found.line,
        rule: found.rule.clone(),
        next: found.next.clone(),
        why: format!(
            "the repository at {repository} holds markers but no adoption line; add \
             `owed: adopted` as a comment to any file of it, such as a config file, so a \
             discharge that removes its last marker while the obligation remains still \
             fails"
        ),
    }
}

/// Whether `path` names a JSON file, which Board lists in a mount at its
/// path without the extension.
fn json(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "json")
}

/// Whether `pattern` holds a GLOB wildcard, so it names files by a
/// pattern rather than one file.
fn globbing(pattern: &str) -> bool {
    pattern.contains(['*', '?', '['])
}

#[cfg(test)]
mod tests;
