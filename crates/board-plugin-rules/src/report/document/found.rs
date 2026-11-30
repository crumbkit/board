//! The findings `rules/report/v3` added to a row: a pattern rule's
//! matches and a tree rule's docs and links.

use board_plugin::shape::{PathKey, Prose};
use schemars::JsonSchema;
use serde::Serialize;

/// A match of a pattern rule in a file.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Found {
    /// The file, from the repository's root.
    #[schemars(with = "PathKey")]
    pub(crate) file: String,
    /// The line the match starts on, from 1.
    pub(crate) line: u64,
    /// What matched.
    #[schemars(with = "Prose")]
    pub(crate) text: String,
}

/// A doc over its tree level's budget.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LevelOver {
    /// The doc, from the repository's root.
    #[schemars(with = "PathKey")]
    pub(crate) file: String,
    /// Its level, from 1 for DOCS.md.
    pub(crate) level: u64,
    /// What it uses.
    pub(crate) used: u64,
    /// Its level's budget.
    pub(crate) max: u64,
}

/// A doc deeper than a tree rule's levels list.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TooDeep {
    /// The doc, from the repository's root.
    #[schemars(with = "PathKey")]
    pub(crate) file: String,
    /// Its level, from 1 for DOCS.md.
    pub(crate) level: u64,
}

/// A relative link whose target is missing.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrokenLink {
    /// The doc that holds the link, from the repository's root.
    #[schemars(with = "PathKey")]
    pub(crate) file: String,
    /// The line the link is on, from 1.
    pub(crate) line: u64,
    /// The link's target as the doc writes it.
    #[schemars(with = "Prose")]
    pub(crate) target: String,
}
