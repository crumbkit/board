//! Reading `.board/board.json` and reporting why a board could not be opened.

use std::path::PathBuf;

use board_model::{
    Classified, Code, Content, Fields, LogicalPath, Object, ObjectId, Source, classify,
    is_config_type,
};
use board_tree::{GitError, Repositories, ResolveError, latest};
use serde::Deserialize;
use serde_json::Value;

use super::Config;
use crate::id::CONFIG_FILE;

/// The logical path of the board's configuration.
pub(super) const CONFIG_PATH: &str = "/.board/board";

/// The configuration `bytes` hold at `path`, when they hold one that reads.
pub(super) fn parse_config(path: &str, bytes: &[u8]) -> Option<Config> {
    match classify(path, Some(bytes)) {
        Classified {
            content: Content::Record {
                record_type, value, ..
            },
            code: None,
        } if is_config_type(record_type.as_str()) => Config::from_value(&value),
        _ => None,
    }
}

/// The configuration in the working tree's `.board/board.json`.
pub(crate) fn read_config(repositories: &Repositories) -> Option<Config> {
    config_file(repositories).ok().map(|(_, _, config)| config)
}

/// The working tree's `.board/board.json`: its blob, its value and the
/// configuration it holds, when it holds a valid one, else why its path
/// does not resolve, if it does not.
pub(crate) fn config_file(
    repositories: &Repositories,
) -> Result<(ObjectId, Value, Config), Option<ResolveError>> {
    if let Some(contents) = repositories.root().read_plain_config()
        && let Classified {
            content: Content::Record {
                record_type, value, ..
            },
            code: None,
        } = classify(CONFIG_FILE, Some(&contents.bytes))
        && is_config_type(record_type.as_str())
        && let Some(config) = Config::from_value(&value)
    {
        return Ok((contents.blob, value, config));
    }
    let path: LogicalPath = CONFIG_PATH.parse().map_err(|_| None)?;
    let location = repositories.resolve(&Source::WorkingTree, &path)?;
    let Object::Blob(blob) = location.object else {
        return Err(None);
    };
    let root = &mut repositories.root().reader();
    let contents = latest(repositories.read(root, &location, blob));
    let contents = contents.ok().flatten().ok_or(None)?;
    match classify(&location.path, Some(&contents.bytes)) {
        Classified {
            content: Content::Record {
                record_type, value, ..
            },
            code: None,
        } if is_config_type(record_type.as_str()) => Config::from_value(&value)
            .map(|config| (contents.blob, value, config))
            .ok_or(None),
        _ => Err(None),
    }
}

/// What is wrong with the configuration that `config_file` refused, as
/// serde reports it, such as a `commit_on_put` that is not a boolean, or
/// empty when the file is not a record that parses as the configuration.
pub(super) fn config_problem(repositories: &Repositories) -> String {
    let problem = || -> Option<String> {
        let path: LogicalPath = CONFIG_PATH.parse().ok()?;
        let location = repositories.resolve(&Source::WorkingTree, &path).ok()?;
        let Object::Blob(blob) = location.object else {
            return None;
        };
        let root = &mut repositories.root().reader();
        let contents = latest(repositories.read(root, &location, blob)).ok()??;
        let value: Value = serde_json::from_slice(&contents.bytes).ok()?;
        Config::deserialize(&value)
            .err()
            .map(|error| error.to_string())
    };
    problem().map_or_else(String::new, |text| format!(": {text}"))
}

/// A board that cannot be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("no board at or above {start:?}: no .board/board.json at a repository root")]
    NotFound { start: PathBuf },
    #[error("no board at or above {start:?}: no git repository holds it")]
    NoRepository { start: PathBuf },
    #[error(
        "the board at {root:?} has a .board/board.json that is not a valid board/config/v1{detail}"
    )]
    Config { root: PathBuf, detail: String },
    #[error("the board at {root:?} cannot read its configuration: {source}")]
    Symlink { root: PathBuf, source: ResolveError },
    #[error(transparent)]
    Git { source: GitError },
}

impl OpenError {
    pub fn code(&self) -> Code {
        match self {
            Self::NotFound { .. } | Self::NoRepository { .. } => Code::ConfigNotFound,
            Self::Config { .. } => Code::ConfigInvalid,
            Self::Symlink { source, .. } => source.code(),
            Self::Git { source } => source.code(),
        }
    }

    /// The symlink at fault, for a configuration a symlink leads nowhere.
    pub fn fields(&self) -> Fields {
        match self {
            Self::Symlink { source, .. } => source.fields(),
            _ => Fields::default(),
        }
    }
}
