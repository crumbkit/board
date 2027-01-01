//! `board sync`: bringing a board up to date with the remote branch it
//! follows and pushing what it committed (docs/architecture.md, Writes).

use std::time::Duration;

use board_model::{Code, Fields, Refusal};
use board_tree::Deadline;
pub use board_tree::{BeforePush, Conflicted, Guard, Pushing, SyncMode, Synced};

use crate::board::Board;
use crate::put::credential::ESCAPE_DEPTH;

mod credential;
mod pinned;
pub use credential::{CredentialLocation, SyncCredential};

impl Board {
    /// Fetches the branch HEAD follows, merges the commits only this
    /// board has with it, moves HEAD, the index and the working tree to
    /// the result, and pushes it when `push`. Only the local step takes the
    /// board lock, waiting for it up to [`board_tree::LOCK_WAIT`], so puts
    /// run while git fetches and pushes. Before every push, outgoing commits
    /// are scanned for credentials when [`Board::scan_with`] is set. A
    /// second sync of this board while one runs is refused at once. git
    /// still fetching or pushing `deadline` after the sync began is stopped.
    /// Once every lock is released, a mounted clone that lacks the commit a
    /// moved mount pointer pins fetches its upstream branch within the same
    /// deadline.
    pub fn sync(&self, push: bool, deadline: Duration) -> Result<Synced, SyncError> {
        self.sync_waiting(push, deadline, Duration::ZERO)
    }

    /// As [`Self::sync`], in `mode` (`board_tree`'s
    /// `Repository::sync_in`). [`SyncMode::AcceptRewrite`] merges a remote
    /// branch that no longer contains the commit the last fetch left, which
    /// the other modes refuse as `board::sync::rewound`; only a person asks
    /// for this, and the plugin host's sync never does.
    /// [`SyncMode::Guarded`] adds the guard's checks: another branch, a
    /// staged change or a git operation in progress is refused before the
    /// fetch, a merge with a conflict before HEAD moves, and each push runs
    /// only when both the guard and the credential scan admit it. A sync of
    /// this board already running is refused at once.
    pub fn sync_in(
        &self,
        mode: SyncMode<'_, '_>,
        push: bool,
        deadline: Duration,
    ) -> Result<Synced, SyncError> {
        let deadline = Deadline::after(deadline);
        (self.repositories())
            .writable()
            .map_err(board_tree::SyncError::from)?;
        let mut check = |pushing: &Pushing| credential::check_push(self, pushing);
        let synced = (self.repository()).sync_in_checking(
            mode,
            push,
            deadline,
            Duration::ZERO,
            &mut check,
        )??;
        self.fetch_moved_pins(&synced, deadline);
        Ok(synced)
    }

    /// As [`Self::sync`], but a sync already running is waited for up to
    /// `wait`, within `deadline`, before this one is refused as busy.
    pub fn sync_waiting(
        &self,
        push: bool,
        deadline: Duration,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        let deadline = Deadline::after(deadline);
        (self.repositories())
            .writable()
            .map_err(board_tree::SyncError::from)?;
        let mut check = |pushing: &Pushing| credential::check_push(self, pushing);
        let synced = (self.repository()).sync_in_checking(
            SyncMode::Plain,
            push,
            deadline,
            wait,
            &mut check,
        )??;
        self.fetch_moved_pins(&synced, deadline);
        Ok(synced)
    }

    /// As [`Self::sync_waiting`], but without `push` a clone fetched less
    /// than `within` ago whose HEAD holds what that fetch brought is not
    /// fetched again; HEAD is returned as synced, with zero `attempts`
    /// (`board_tree`'s `Repository::sync_unless_fetched`).
    pub fn sync_unless_fetched(
        &self,
        push: bool,
        within: Duration,
        deadline: Duration,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        let deadline = Deadline::after(deadline);
        (self.repositories())
            .writable()
            .map_err(board_tree::SyncError::from)?;
        let mut check = |pushing: &Pushing| credential::check_push(self, pushing);
        let synced = (self.repository())
            .sync_unless_fetched_checking(push, within, deadline, wait, &mut check)??;
        self.fetch_moved_pins(&synced, deadline);
        Ok(synced)
    }
}

/// What to do after a sync refused a path that names git's directory.
const IN_GIT: &str = "remove the path from the remote's branch with git and push that commit, then sync again; a clone whose HEAD already holds the path then drops it from git's index and leaves its file as it is";

/// A sync that stopped before it moved HEAD, or before it pushed.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Tree(#[from] board_tree::SyncError),
    /// An outgoing commit holds a credential, or text still escaped past
    /// Board's decode limit (`board-escape-depth`).
    #[error("{}", credential::message(.0))]
    Credential(Box<SyncCredential>),
    /// The pre-push credential scan could not finish.
    #[error("the credential scan could not finish, so nothing was pushed: {why}")]
    Unscanned { why: String },
}

impl SyncError {
    pub fn code(&self) -> Code {
        match self {
            Self::Tree(error) => error.code(),
            Self::Credential(_) => Code::SyncCredential,
            Self::Unscanned { .. } => Code::SyncUnscanned,
        }
    }

    /// This failure as Board reports it, with the end of git's stderr
    /// when git refused a fetch or push. A path that names git's directory
    /// gets the sync's own recovery, since its code's hint is about how a
    /// put spells a path.
    pub fn refusal(&self) -> Refusal {
        match self {
            Self::Tree(error) => {
                let mut refusal = Refusal::new(self.code(), self, &error.fields());
                if let board_tree::SyncError::InGit { .. } = error {
                    refusal = refusal.with_hint(IN_GIT);
                }
                let stderr = error.stderr();
                if !stderr.is_empty() {
                    let text = String::from_utf8_lossy(stderr);
                    refusal.fields.insert("stderr".to_owned(), text.into());
                    refusal.stderr = Some(stderr.into());
                }
                refusal
            }
            Self::Credential(found) => {
                let refusal = Refusal::new(self.code(), self, &credential::fields(found));
                if found.rule == ESCAPE_DEPTH {
                    refusal.with_hint(credential::SYNC_ESCAPE_DEPTH_HINT)
                } else {
                    refusal
                }
            }
            Self::Unscanned { .. } => Refusal::new(self.code(), self, &Fields::default()),
        }
    }
}

#[cfg(test)]
mod tests;
