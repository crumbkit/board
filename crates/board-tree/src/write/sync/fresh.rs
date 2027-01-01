//! A sync that runs no fetch when the clone was fetched a moment ago
//! (docs/architecture/writes/sync/fresh.md), and the fetch of a mounted
//! clone that a sync starts.

use std::convert::Infallible;
use std::time::{Duration, SystemTime};

use board_model::ObjectId;

use super::{Pushing, SyncError, SyncMode, Synced};
use crate::git::Repository;
use crate::transport::{self, Deadline, Upstream};

/// What a fetch of a mounted clone adds so that git asks for nothing: with
/// these, git runs no askpass program, wherever one is named. The owner's
/// credential helpers stay, because a private clone cannot be fetched
/// without them.
const ASKS_NOTHING: &[&str] = &["-c", "core.askPass=", "-c", "credential.interactive=false"];

impl Repository {
    /// Fetches the branch HEAD follows into its tracking ref, as a sync's
    /// fetch does, within `deadline` and asking for nothing
    /// (`ASKS_NOTHING`). It takes no lock and changes no branch, index or
    /// working tree: git moves the tracking ref only after the objects it
    /// names have landed, and its ref lock refuses a second fetch at once.
    pub fn fetch_upstream(&self, deadline: Deadline) -> Result<(), SyncError> {
        let upstream = self.upstream()?;
        let (ssh, maintenance) = (self.ssh(), self.maintenance());
        transport::fetch_with(
            self.path(),
            &upstream,
            &ssh,
            maintenance,
            deadline,
            ASKS_NOTHING,
        )
    }

    /// As [`Self::sync`], but runs no fetch when the clone was fetched less
    /// than `within` ago and nothing is left to do: without `push`, HEAD
    /// holds what that fetch brought; with `push`, HEAD is what it brought,
    /// so a clone with a commit to push always syncs. It then changes
    /// nothing, takes no lock, and returns HEAD as both `old` and `new`, the
    /// remote-tracking commit as `fetched`, and zero `attempts`. The last
    /// fetch is fresh when git's `FETCH_HEAD` was written less than `within`
    /// ago and names the remote-tracking commit for the upstream branch.
    /// git rewrites `FETCH_HEAD` only after it has reached the remote, so a
    /// fetch that cannot reach it leaves the previous fetch's file and date;
    /// one that fails after that leaves it empty or naming a commit the
    /// tracking ref does not, as does a sync refused as rewound, which puts
    /// the tracking ref back, and none of those counts. A clone mid-merge
    /// or lacking history syncs in full, so it is refused as [`Self::sync`]
    /// refuses it (docs/architecture/writes/sync/fresh.md).
    pub fn sync_unless_fetched(
        &self,
        push: bool,
        within: Duration,
        deadline: Deadline,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        match self.sync_unless_fetched_checking(push, within, deadline, wait, &mut |_| {
            Ok::<(), Infallible>(())
        })? {
            Ok(synced) => Ok(synced),
            Err(never) => match never {},
        }
    }

    /// As [`Self::sync_unless_fetched`], running `check` before every push
    /// via [`Self::sync_in_checking`] when a full sync runs. A fresh fetch
    /// that pushes nothing never calls `check`.
    pub fn sync_unless_fetched_checking<E>(
        &self,
        push: bool,
        within: Duration,
        deadline: Deadline,
        wait: Duration,
        check: &mut dyn FnMut(&Pushing) -> Result<(), E>,
    ) -> Result<Result<Synced, E>, SyncError> {
        if let Some(synced) = self.fetched_within(push, within)? {
            return Ok(Ok(synced));
        }
        self.sync_in_checking(SyncMode::Plain, push, deadline, wait, check)
    }

    /// HEAD as a sync that fetched nothing reports it, when the last fetch
    /// is younger than `within` and named the remote-tracking commit, HEAD
    /// is that commit, or with `push` false holds it, and no refusal before
    /// integration applies, or `None` when the sync must run in full.
    fn fetched_within(&self, push: bool, within: Duration) -> Result<Option<Synced>, SyncError> {
        let upstream = self.upstream()?;
        if self.operation_in_progress().is_some() || self.incomplete(&upstream.remote).is_some() {
            return Ok(None);
        }
        let Some(named) = self.fetch_head_within(&upstream, within) else {
            return Ok(None);
        };
        let (Some(fetched), Some(head)) = (self.tracking_before(&upstream)?, self.head()?) else {
            return Ok(None);
        };
        let done = head == fetched || (!push && self.contains(head, fetched));
        if named != fetched || !done {
            return Ok(None);
        }
        Ok(Some(Synced {
            upstream,
            fetched,
            old: Some(head),
            new: head,
            merged: false,
            conflicts: Vec::new(),
            pins: Vec::new(),
            failing: Vec::new(),
            pushed: false,
            attempts: 0,
            kept: Vec::new(),
        }))
    }

    /// The commit `FETCH_HEAD` names for `upstream`'s branch, when the file
    /// was written less than `within` ago by this machine's clock and every
    /// line naming that branch names the same commit, else `None`.
    fn fetch_head_within(&self, upstream: &Upstream, within: Duration) -> Option<ObjectId> {
        let path = self.git_dir().join("FETCH_HEAD");
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
        let age = SystemTime::now().duration_since(modified).ok()?;
        if age >= within {
            return None;
        }
        let text = std::fs::read_to_string(&path).ok()?;
        named_for(&text, &upstream.branch)
    }
}

/// The commit that `FETCH_HEAD`'s `text` names for the remote branch
/// `branch`: each line is the commit, a tab, `not-for-merge` or nothing, a
/// tab, and `branch '<branch>' of <remote>`. `None` when no line names the
/// branch, or two name different commits.
fn named_for(text: &str, branch: &str) -> Option<ObjectId> {
    let described = format!("branch '{branch}' of ");
    let mut named = None;
    for line in text.lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(commit), Some(_), Some(description)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if !description.starts_with(&described) {
            continue;
        }
        let commit = ObjectId::from_hex(commit)?;
        if named.is_some_and(|named| named != commit) {
            return None;
        }
        named = Some(commit);
    }
    named
}
