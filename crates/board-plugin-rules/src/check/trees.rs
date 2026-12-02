//! The tree and exists rules `check` applies. A tree rule holds each doc it
//! reaches within the budget of the doc's level in its repository's docs
//! tree; an exists rule fails for each repository its paths name that holds
//! no file they match. A repository is the deepest mount a file lies
//! beneath, or the board's own tree.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose};
use schemars::JsonSchema;
use serde::Serialize;

use super::readings::Readings;
use super::{Unreadable, measure, under};
use crate::index::Control;
use crate::pattern::SHOWN;
use crate::records::{Checker, Kind, ShowAt, Tree};

mod links;
mod repositories;

pub(crate) use repositories::{add_holding, holds, mounts, named, repository_of};
use repositories::{level, within};

/// The control's tree checker, when `check` applies it: one this Board
/// can apply, on a rule that names `paths`.
pub(crate) fn tree_of(control: &Control) -> Option<&Tree> {
    match &control.checker {
        Some(checker @ Checker::Tree(tree)) if names_paths(control) && checker.applies() => {
            Some(tree)
        }
        _ => None,
    }
}

/// Whether the control is an exists rule that names `paths`.
pub(crate) fn is_exists(control: &Control) -> bool {
    matches!(control.checker, Some(Checker::Exists(_))) && names_paths(control)
}

/// Whether `check` gives the control a row in `trees`.
pub(crate) fn reads(control: &Control) -> bool {
    tree_of(control).is_some() || is_exists(control)
}

fn names_paths(control: &Control) -> bool {
    (control.paths.as_ref()).is_some_and(|paths| !paths.is_empty())
}

// Which kind of rule a row of `trees` is. No doc comment, which would
// describe the inlined enum in the output schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum TreeCheck {
    Tree,
    Exists,
}

/// A doc over its level's budget, by its display path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LevelOver {
    pub(crate) file: String,
    pub(crate) level: usize,
    pub(crate) used: u64,
    pub(crate) max: u64,
}

/// A doc deeper than the rule's levels, by its display path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TooDeep {
    pub(crate) file: String,
    pub(crate) level: usize,
}

/// A relative link whose target is missing: the doc, the link's line and
/// its target as written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrokenLink {
    pub(crate) file: String,
    pub(crate) line: usize,
    #[schemars(with = "Prose")]
    pub(crate) target: String,
}

/// Every finding of a tree or exists rule, before a row cuts them.
#[derive(Clone, Default)]
pub(crate) struct Findings {
    pub(crate) over_level: Vec<LevelOver>,
    pub(crate) too_deep: Vec<TooDeep>,
    pub(crate) unreached: Vec<String>,
    pub(crate) broken_links: Vec<BrokenLink>,
    pub(crate) missing: Vec<String>,
    /// The docs counted, or the files an exists rule found, by display
    /// path.
    pub(crate) files: Vec<String>,
}

/// How many findings of each kind a row left out past the first 20.
#[derive(Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TreeOmitted {
    pub(crate) over_level: usize,
    pub(crate) too_deep: usize,
    pub(crate) unreached: usize,
    pub(crate) broken_links: usize,
    pub(crate) missing: usize,
}

/// A tree or exists rule, the docs and repositories it covers under the
/// path, and its first 20 findings: the repositories missing a file
/// first, then docs over budget, too deep, broken links and unreached
/// docs. `omitted` counts the rest of each, null when none is left out.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Treed {
    pub(crate) rule: String,
    pub(crate) requirement: String,
    pub(crate) check: TreeCheck,
    /// The docs a tree rule counted, or the files an exists rule found.
    pub(crate) files: usize,
    /// The repositories a tree rule's docs lie in, or those an exists rule
    /// names under the path and those its files lie in.
    pub(crate) repositories: usize,
    pub(crate) over_level: Vec<LevelOver>,
    pub(crate) too_deep: Vec<TooDeep>,
    /// Docs, by display path, that no chain of relative links from their
    /// repository's DOCS.md reaches; listed only for a rule with `links`
    /// and a repository whose root lies under the path.
    pub(crate) unreached: Vec<String>,
    pub(crate) broken_links: Vec<BrokenLink>,
    /// The repositories, by display path, where an exists rule found no
    /// file.
    pub(crate) missing: Vec<String>,
    pub(crate) omitted: Option<TreeOmitted>,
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
    /// Every finding, uncut, which `report` lists and `check` leaves out.
    #[serde(skip)]
    pub(crate) all: Findings,
}

impl Treed {
    /// Whether the rule found nothing and read every file.
    pub(crate) fn passed(&self) -> bool {
        let all = &self.all;
        all.over_level.is_empty()
            && all.too_deep.is_empty()
            && all.unreached.is_empty()
            && all.broken_links.is_empty()
            && all.missing.is_empty()
            && self.unreadable.is_empty()
    }
}

/// What the tree and exists rules read by: the path checked, the mounts,
/// and the files each rule reaches under the path.
pub(crate) struct Scope<'a> {
    pub(crate) path: &'a LogicalPath,
    pub(crate) mounts: &'a [LogicalPath],
    pub(crate) files: &'a BTreeMap<String, BTreeSet<LogicalPath>>,
}

/// Each tree and exists rule among `read_by`, applied to the files
/// `readings` read for it. One query finds every link target outside the
/// trees.
pub(crate) fn treed(
    host: &dyn Host,
    readings: &Readings,
    read_by: &[&String],
    controls: &BTreeMap<String, Control>,
    scope: &Scope,
) -> Result<Vec<Treed>, PluginError> {
    let mut trees = Vec::new();
    let mut wanted = BTreeSet::new();
    for logical in read_by {
        let control = &controls[*logical];
        if let Some(tree) = tree_of(control) {
            let (texts, unreadable) = readings.texts(logical);
            let docs = links::docs(&texts, tree, scope.mounts);
            if tree.links == Some(true) {
                wanted.extend(links::outside(&docs));
            }
            trees.push((*logical, control, Some((tree, docs)), unreadable));
        } else if is_exists(control) {
            trees.push((*logical, control, None, Vec::new()));
        }
    }
    let present = links::present(host, &wanted)?;
    Ok((trees.into_iter())
        .map(|(logical, control, tree, unreadable)| {
            let (all, repositories) = match tree {
                Some((tree, docs)) => tree_findings(tree, &docs, &present, scope),
                None => exists_findings(logical, control, scope),
            };
            row(logical, control, all, repositories, unreadable)
        })
        .collect())
}

/// What a tree rule found in `docs`, and how many repositories they lie in.
fn tree_findings(
    tree: &Tree,
    docs: &[links::Doc],
    present: &BTreeSet<LogicalPath>,
    scope: &Scope,
) -> (Findings, usize) {
    let unit = *tree.unit.known().expect("tree_of admits only a known unit");
    let mut all = Findings::default();
    for doc in docs {
        let file = doc.path.to_string();
        match tree.budget(doc.level) {
            None => all.too_deep.push(TooDeep {
                file: file.clone(),
                level: doc.level,
            }),
            Some(max) => {
                let used = measure(doc.text, unit);
                if used > max {
                    all.over_level.push(LevelOver {
                        file: file.clone(),
                        level: doc.level,
                        used,
                        max,
                    });
                }
            }
        }
        all.files.push(file);
    }
    if tree.links == Some(true) {
        (all.unreached, all.broken_links) = links::walk(docs, present, scope.path);
    }
    let repositories: BTreeSet<&LogicalPath> = docs.iter().map(|doc| &doc.repository).collect();
    (all, repositories.len())
}

/// What an exists rule found: each repository it names under the path
/// that holds no file it reaches.
fn exists_findings(logical: &str, control: &Control, scope: &Scope) -> (Findings, usize) {
    let reached = &scope.files[logical];
    let repositories: Vec<LogicalPath> = (named(control, scope.mounts).into_iter())
        .filter(|repository| under(repository, scope.path))
        .collect();
    let missing = (repositories.iter())
        .filter(|repository| !reached.iter().any(|file| under(file, repository)))
        .map(ToString::to_string)
        .collect();
    let holding = reached.iter().map(|file| repository_of(file, scope.mounts));
    let counted: BTreeSet<LogicalPath> = repositories.iter().cloned().chain(holding).collect();
    let all = Findings {
        files: reached.iter().map(ToString::to_string).collect(),
        missing,
        ..Findings::default()
    };
    (all, counted.len())
}

/// The row of the rule at `logical`, its findings cut to the first 20.
fn row(
    logical: &str,
    control: &Control,
    all: Findings,
    repositories: usize,
    unreadable: Vec<Unreadable>,
) -> Treed {
    let mut room = SHOWN;
    let mut omitted = TreeOmitted::default();
    let missing = cut(&all.missing, &mut room, &mut omitted.missing);
    let over_level = cut(&all.over_level, &mut room, &mut omitted.over_level);
    let too_deep = cut(&all.too_deep, &mut room, &mut omitted.too_deep);
    let broken_links = cut(&all.broken_links, &mut room, &mut omitted.broken_links);
    let unreached = cut(&all.unreached, &mut room, &mut omitted.unreached);
    let left = omitted.missing
        + omitted.over_level
        + omitted.too_deep
        + omitted.broken_links
        + omitted.unreached;
    Treed {
        rule: logical.to_owned(),
        requirement: control.requirement.clone(),
        check: if is_exists(control) {
            TreeCheck::Exists
        } else {
            TreeCheck::Tree
        },
        files: all.files.len(),
        repositories,
        over_level,
        too_deep,
        unreached,
        broken_links,
        missing,
        omitted: (left > 0).then_some(omitted),
        unreadable,
        kind: control.kind(),
        show: control.show(),
        close: control.kind().close(logical),
        owed_by: control.owed(),
        shadows: None,
        all,
    }
}

/// The first of `items` that fit in `room`, which shrinks by as many, and
/// the count of the rest in `left`.
fn cut<T: Clone>(items: &[T], room: &mut usize, left: &mut usize) -> Vec<T> {
    let shown = items.len().min(*room);
    *room -= shown;
    *left = items.len() - shown;
    items[..shown].to_vec()
}

#[cfg(test)]
mod tests;
