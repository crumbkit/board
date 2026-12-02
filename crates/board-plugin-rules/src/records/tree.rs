//! The two checkers `rules/rule/v2` adds to v1: a tree rule, a budget for
//! each folder level of a repository's docs, and an exists rule, which
//! fails for a repository its paths name when no path matches a file there.

use board_plugin::shape::{Glob, Open};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Unit;

/// A tree rule: each file the rule reaches is a doc at a level of its
/// repository's docs tree and holds at most that level's budget. DOCS.md at
/// the repository's root is level 1, `docs/<a>.md` level 2, `docs/<a>/<b>.md`
/// level 3, and so on; a folder's README.md counts at the folder's level,
/// so `docs/<a>/README.md` is level 2. A doc deeper than `levels` lists fails.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "TreeChecker")]
pub struct Tree {
    /// What each budget counts: `words`, separated by any whitespace,
    /// `bytes`, or `lines`, each ended by a newline, and a last line with
    /// none.
    pub unit: Open<Unit>,
    /// The budget of each level, the first for level 1.
    #[schemars(length(min = 1, max = 8))]
    pub levels: Vec<u64>,
    /// The files left out of the tree, as `SQLite` GLOB patterns from the
    /// repository's root, such as `docs/decisions/*`.
    // Left out when the record leaves it out, so an output repeats the rule
    // as the record holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Vec<Glob>>", extend("type" = "array"))]
    pub exclude: Option<Vec<String>>,
    /// Whether to list each doc that no chain of relative Markdown links
    /// from the repository's DOCS.md reaches, and each relative link whose
    /// target is missing; false when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("type" = "boolean"))]
    pub links: Option<bool>,
}

impl Tree {
    /// The budget of a doc at `level`, from 1, or none when the doc is
    /// deeper than `levels` lists.
    pub fn budget(&self, level: usize) -> Option<u64> {
        level
            .checked_sub(1)
            .and_then(|at| self.levels.get(at))
            .copied()
    }
}

/// An exists rule: for each repository its `paths` name, at least one path
/// matches a file there. It has no other field.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ExistsChecker")]
pub struct Exists {}
