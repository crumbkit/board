//! `board sync`: bringing a board up to date with the remote branch it
//! follows and pushing what it committed (docs/architecture.md, Writes).

use std::time::Duration;

use board_model::{Code, Refusal};
use board_tree::Deadline;
pub use board_tree::{BeforePush, Conflicted, Guard, Pushing, Synced};

use crate::board::Board;

impl Board {
    /// Fetches the branch HEAD follows, merges the commits only this
    /// board has with it, moves HEAD, the index and the working tree to
    /// the result, and pushes it when `push`. Only the local step takes the
    /// board lock, waiting for it up to [`board_tree::LOCK_WAIT`], so puts
    /// run while git fetches and pushes. A second sync of this board
    /// while one runs is refused at once. git still fetching or pushing
    /// `deadline` after the sync began is stopped.
    pub fn sync(&self, push: bool, deadline: Duration) -> Result<Synced, SyncError> {
        self.sync_waiting(push, deadline, Duration::ZERO)
    }

    /// As [`Self::sync`], and with `accept_rewrite` a remote branch that no
    /// longer contains the commit the last fetch left is merged instead of
    /// refused as `board::sync::rewound`. Only a person asks for this: the
    /// plugin host's sync never does.
    pub fn sync_accepting_rewrite(
        &self,
        push: bool,
        accept_rewrite: bool,
        deadline: Duration,
    ) -> Result<Synced, SyncError> {
        let deadline = Deadline::after(deadline);
        (self.repositories())
            .writable()
            .map_err(board_tree::SyncError::from)?;
        Ok(self
            .repository()
            .sync_accepting(push, accept_rewrite, deadline, Duration::ZERO)?)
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
        Ok(self.repository().sync(push, deadline, wait)?)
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
        Ok(self
            .repository()
            .sync_unless_fetched(push, within, deadline, wait)?)
    }
}

impl Board {
    /// As [`Self::sync`], with `guard`'s checks (`board_tree`'s
    /// `Repository::sync_guarded`): another branch, a staged change or a
    /// git operation in progress is refused before the fetch, a merge with
    /// a conflict before HEAD moves, and each push runs only when the
    /// guard admits it. A sync of this board already running is refused at
    /// once.
    pub fn sync_guarded(
        &self,
        push: bool,
        guard: &mut Guard<'_>,
        deadline: Duration,
    ) -> Result<Synced, SyncError> {
        let deadline = Deadline::after(deadline);
        (self.repositories())
            .writable()
            .map_err(board_tree::SyncError::from)?;
        Ok(self
            .repository()
            .sync_guarded(push, guard, deadline, Duration::ZERO)?)
    }
}

/// What to do after a sync refused a path that names git's directory.
const IN_GIT: &str = "remove the path from the remote's branch with git and push that commit, then sync again; a clone whose HEAD already holds the path then drops it from git's index and leaves its file as it is";

/// A sync that stopped before it moved HEAD.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct SyncError(#[from] board_tree::SyncError);

impl SyncError {
    pub fn code(&self) -> Code {
        self.0.code()
    }

    /// This failure as Board reports it, with the end of git's stderr
    /// when git refused a fetch or push. A path that names git's directory
    /// gets the sync's own recovery, since its code's hint is about how a
    /// put spells a path.
    pub fn refusal(&self) -> Refusal {
        let mut refusal = Refusal::new(self.code(), self, &self.0.fields());
        if let board_tree::SyncError::InGit { .. } = self.0 {
            refusal = refusal.with_hint(IN_GIT);
        }
        let stderr = self.0.stderr();
        if !stderr.is_empty() {
            let text = String::from_utf8_lossy(stderr);
            refusal.fields.insert("stderr".to_owned(), text.into());
            refusal.stderr = Some(stderr.into());
        }
        refusal
    }
}

#[cfg(test)]
mod tests;
