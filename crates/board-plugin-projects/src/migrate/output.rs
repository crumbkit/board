//! What `migrate` reports for each entry, pointer and repository.

use board_ops::PluginError;
use board_plugin::shape::{BoardPath, Slug};
use schemars::JsonSchema;
use serde::Serialize;

use super::survey::Survey;
use crate::records::proposal::Entry;

/// Where an entry or a pointer stands (plugins/projects/README.md,
/// Migrating). `proposed` passed every check and waits for `--yes`;
/// `recorded` has its project written and its far task not
/// yet rewritten; `done` is finished; `refused` failed a check or a
/// commit, with its code; `skipped` was left out. A pointer to delete is
/// `proposed` until a run rewrites the references through it, then
/// `rewritten` until the owner removes it, then `done`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    Proposed,
    Recorded,
    Done,
    Refused,
    Skipped,
    Rewritten,
}

/// One entry: its name and task, where it stands, and the code, message
/// and hint of why it was refused or stopped.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EntryRow {
    #[schemars(with = "Slug")]
    pub(crate) name: String,
    #[schemars(with = "BoardPath")]
    pub(crate) task: String,
    pub(crate) state: State,
    pub(crate) code: Option<String>,
    pub(crate) message: Option<String>,
    /// What the owner does about the refusal, when its code says.
    pub(crate) hint: Option<String>,
}

impl EntryRow {
    /// The row of `entry`, which `refused` refuses when given.
    pub(crate) fn checked(entry: &Entry, refused: Option<PluginError>) -> Self {
        let mut row = Self {
            name: entry.name.clone(),
            task: entry.task.clone(),
            state: if entry.skip {
                State::Skipped
            } else {
                State::Proposed
            },
            code: None,
            message: None,
            hint: None,
        };
        if let Some(error) = refused {
            row.refuse(&error);
        }
        row
    }

    pub(crate) fn refuse(&mut self, error: &PluginError) {
        self.state = State::Refused;
        self.note(error);
    }

    /// Records `error`'s code, message and hint, leaving the state as it
    /// is.
    pub(crate) fn note(&mut self, error: &PluginError) {
        self.code = Some(error.code.clone());
        self.message = Some(error.message.clone());
        self.hint.clone_from(&error.hint);
    }
}

/// One pointer: its path, where it stands, how many records' typed
/// references pass through it, and once they are rewritten, the command
/// the owner runs to remove it, which Board refuses to a plugin.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PointerRow {
    #[schemars(with = "BoardPath")]
    pub(crate) path: String,
    pub(crate) state: State,
    pub(crate) refs: usize,
    pub(crate) remove: Option<String>,
}

impl PointerRow {
    pub(crate) fn new(path: &str, delete: bool, survey: &Survey) -> Self {
        let present = survey.pointers.iter().any(|each| each.path == path);
        let under = format!("{path}/");
        let refs = (survey.references.iter())
            .filter(|each| each.target == path || each.target.starts_with(&under))
            .map(|each| each.record.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let state = match (present, delete) {
            (false, _) => State::Done,
            (true, true) => State::Proposed,
            (true, false) => State::Skipped,
        };
        Self {
            path: path.to_owned(),
            state,
            refs,
            remove: None,
        }
    }
}

/// One repository: the commit the run made there, the codes of its sync
/// before and its push after, and why its commit was refused.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RepoRow {
    #[schemars(with = "BoardPath")]
    pub(crate) repo: String,
    pub(crate) commit: Option<String>,
    pub(crate) unsynced: Option<String>,
    pub(crate) unpushed: Option<String>,
    pub(crate) refused: Option<Refused>,
}

/// A refusal's code and message.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Refused {
    pub(crate) code: String,
    pub(crate) message: String,
}

impl RepoRow {
    pub(crate) fn new(repo: &str, unsynced: Option<String>, refused: Option<PluginError>) -> Self {
        Self {
            repo: repo.to_owned(),
            commit: None,
            unsynced,
            unpushed: None,
            refused: refused.map(|error| Refused {
                code: error.code,
                message: error.message,
            }),
        }
    }

    pub(crate) fn landed(repo: &str, commit: Option<String>, unpushed: Option<String>) -> Self {
        Self {
            commit,
            unpushed,
            ..Self::new(repo, None, None)
        }
    }

    /// Takes `later`'s commit, push and refusal, keeping this row's sync.
    pub(crate) fn merge(&mut self, later: Self) {
        self.commit = later.commit;
        self.unpushed = later.unpushed;
        self.refused = later.refused.or(self.refused.take());
    }
}
