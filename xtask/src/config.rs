//! `lint.toml`: the numbers this lint enforces.

use serde::Deserialize;

use crate::files::{FilesError, Root};
use crate::signing::SigningConfig;

pub(crate) const FILE: &str = "lint.toml";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    #[serde(rename = "$type")]
    _type: ConfigType,
    pub(crate) context: ContextBudget,
    pub(crate) docs_index: FileBudget,
    pub(crate) docs: DirectoryBudget,
    pub(crate) plan: FileBudget,
    pub(crate) plan_leaves: DirectoryBudget,
    pub(crate) skills: SkillsBudget,
    pub(crate) mod_context: ModContextBudget,
    pub(crate) source: SourceBudget,
    pub(crate) expect: ExpectBudget,
    pub(crate) signing: SigningConfig,
}

#[derive(Debug, Deserialize)]
enum ConfigType {
    #[serde(rename = "board/lint-config/v1")]
    V1,
}

/// Files an agent loads at session start, and the most words they may hold
/// together with everything they import.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ContextBudget {
    pub(crate) entry: Vec<String>,
    pub(crate) max_words: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileBudget {
    pub(crate) file: String,
    pub(crate) max_words: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectoryBudget {
    pub(crate) directory: String,
    pub(crate) max_words: usize,
}

/// The skills under `directory`: each `<plugin>/SKILL.md` and
/// `<plugin>/skills/<skill>/SKILL.md`. Each body, the text after the front
/// matter, holds at most `max_words`, and each front matter `description` at
/// most `max_description_words`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillsBudget {
    pub(crate) directory: String,
    pub(crate) max_words: usize,
    pub(crate) max_description_words: usize,
}

/// The block each mod under `directory`, a `<plugin>/claude-code/`
/// directory, adds to a session's context. The mod's own tests measure the
/// block; this lint checks that their copy of the numbers agrees.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModContextBudget {
    pub(crate) directory: String,
    pub(crate) max_words: usize,
    pub(crate) per_item_words: usize,
}

/// One word budget as its rule records it: the section, the files or GLOBs
/// it names, and each of its numbers with its key, in lint.toml's order.
pub(crate) type WordBudget = (&'static str, Vec<String>, Vec<(&'static str, usize)>);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SourceBudget {
    pub(crate) max_lines: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExpectBudget {
    pub(crate) count: usize,
}

impl Config {
    /// Each section with a `max_words`: its name, the files or GLOBs it
    /// names, and its numbers. A directory's GLOB matches every `.md` file
    /// below it, because `*` matches `/` in `SQLite` GLOB.
    pub(crate) fn word_budgets(&self) -> [WordBudget; 7] {
        let max = |max_words| vec![("max_words", max_words)];
        let index = &self.docs_index;
        let skills = &self.skills;
        let mods = &self.mod_context;
        [
            (
                "context",
                self.context.entry.clone(),
                max(self.context.max_words),
            ),
            ("docs_index", vec![index.file.clone()], max(index.max_words)),
            (
                "docs",
                vec![format!("{}/*.md", self.docs.directory)],
                max(self.docs.max_words),
            ),
            (
                "plan",
                vec![self.plan.file.clone()],
                max(self.plan.max_words),
            ),
            (
                "plan_leaves",
                vec![format!("{}/*.md", self.plan_leaves.directory)],
                max(self.plan_leaves.max_words),
            ),
            (
                "skills",
                vec![
                    format!("{}/*/SKILL.md", skills.directory),
                    format!("{}/*/skills/*/SKILL.md", skills.directory),
                ],
                vec![
                    ("max_words", skills.max_words),
                    ("max_description_words", skills.max_description_words),
                ],
            ),
            (
                "mod_context",
                vec![format!("{}/*/claude-code/hooks/*", mods.directory)],
                vec![
                    ("max_words", mods.max_words),
                    ("per_item_words", mods.per_item_words),
                ],
            ),
        ]
    }

    pub(crate) fn load(root: &Root) -> Result<Self, ConfigError> {
        Self::parse(&root.read(FILE)?)
    }

    pub(crate) fn parse(text: &str) -> Result<Self, ConfigError> {
        toml::from_str(text).map_err(|source| ConfigError::Invalid { source })
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ConfigError {
    #[error(transparent)]
    Files(#[from] FilesError),
    #[error("lint.toml is not a valid board/lint-config/v1 document")]
    Invalid {
        #[source]
        source: toml::de::Error,
    },
}

impl ConfigError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Files(error) => error.code(),
            Self::Invalid { .. } => "xtask::config::invalid",
        }
    }
}

#[cfg(test)]
mod tests;
