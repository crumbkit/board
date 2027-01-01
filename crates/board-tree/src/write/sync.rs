//! `board sync`: fetching the branch HEAD follows, merging it into HEAD,
//! pushing the result, and moving HEAD, the index and the working tree to
//! it (docs/architecture/writes.md, Sync). The board lock keeps puts out
//! while the merge is written.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::io;
use std::time::Duration;

use board_model::{Code, ConflictKind, Fields, ObjectId, Side};
use gix::bstr::BString;
use gix::object::tree::EntryKind;

use super::entries::{stage_entry, unstage_entry};
use super::stop::{self, Stop};
use super::{Lock, Staged, WriteError};
use crate::git::{GitError, Repository, model_id};
use crate::transport::{self, Deadline, Pushed, Ssh, Upstream};

mod change;
use change::{Change, File, IndexEntry};
mod checkout;
use checkout::{Recorded, Started};
mod error;
mod fresh;
mod guard;
use guard::OnConflict;
mod integrate;
mod merge;
mod outgoing;
mod refuse;

pub use error::SyncError;
use error::fields_at;
pub use guard::{BeforePush, Guard, Pushing, SyncMode};
pub use merge::{PinBasis, PinResolution};
pub use outgoing::{OutgoingBlob, OutgoingCommit, OutgoingFile};

/// How many times a sync fetches and pushes before it gives up.
pub const ATTEMPTS: u32 = 3;

/// What a sync did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Synced {
    pub upstream: Upstream,
    /// The remote branch's commit after the last fetch.
    pub fetched: ObjectId,
    /// HEAD before, or `None` for an unborn branch.
    pub old: Option<ObjectId>,
    /// HEAD after: the fetched commit, or the merge commit that joins it
    /// to the commits only this clone had.
    pub new: ObjectId,
    /// Whether `new` is a merge commit this sync made.
    pub merged: bool,
    /// Each file both sides changed, with the record that names it.
    pub conflicts: Vec<Conflicted>,
    /// Each mount pointer both sides moved, and the pin taken.
    pub pins: Vec<PinResolution>,
    /// Records this clone added or changed that fail a schema both sides
    /// changed, as the remote's schema reads them: their paths.
    pub failing: Vec<String>,
    pub pushed: bool,
    pub attempts: u32,
    /// Each file edited during the sync, kept without the remote's change.
    pub kept: Vec<Fields>,
}

/// A file both sides changed. The merge kept one side's content, as the
/// record `board/conflict/v1` at `record` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflicted {
    pub path: String,
    pub kind: ConflictKind,
    /// The side whose content the merged tree holds at `path`.
    pub kept: Side,
    /// The record's path in the repository.
    pub record: String,
}

/// What one integrate did, or the rounds of a sync added together.
struct Integrated {
    old: Option<ObjectId>,
    new: ObjectId,
    merged: bool,
    conflicts: Vec<Conflicted>,
    pins: Vec<PinResolution>,
    failing: Vec<String>,
    kept: Vec<Fields>,
}

impl Integrated {
    /// This round followed by `next`, which merged what this round left.
    fn then(mut self, next: Self) -> Self {
        self.new = next.new;
        self.merged |= next.merged;
        self.conflicts.extend(next.conflicts);
        self.pins.extend(next.pins);
        self.failing.extend(next.failing);
        self.kept.extend(next.kept);
        self
    }

    fn into_synced(
        self,
        upstream: &Upstream,
        fetched: ObjectId,
        pushed: bool,
        attempts: u32,
    ) -> Synced {
        Synced {
            upstream: upstream.clone(),
            fetched,
            old: self.old,
            new: self.new,
            merged: self.merged,
            conflicts: self.conflicts,
            pins: self.pins,
            failing: self.failing,
            pushed,
            attempts,
            kept: self.kept,
        }
    }
}

/// A tree's files by `/`-separated path, each with its object and kind.
type Files = BTreeMap<BString, (gix::ObjectId, EntryKind)>;

impl Repository {
    /// The remote branch that the branch HEAD is on follows, from git's
    /// `branch.<name>.remote` and `branch.<name>.merge`.
    pub fn upstream(&self) -> Result<Upstream, SyncError> {
        use gix::remote::Direction::Fetch;
        let git = self.git();
        let name = git
            .head_name()
            .map_err(|source| self.unreadable(source))?
            .ok_or(SyncError::NoRemote { branch: None })?;
        let short = name.shorten().to_string();
        let no_remote = || SyncError::NoRemote {
            branch: Some(short.clone()),
        };
        let remote = git
            .branch_remote_name(name.shorten(), Fetch)
            .ok_or_else(no_remote)?
            .as_bstr()
            .to_string();
        let merged = git
            .branch_remote_ref_name(name.as_ref(), Fetch)
            .ok_or_else(no_remote)?
            .map_err(|source| self.unreadable(source))?;
        let branch = merged.shorten().to_string();
        let tracking = git
            .branch_remote_tracking_ref_name(name.as_ref(), Fetch)
            .ok_or_else(no_remote)?
            .map_err(|source| self.unreadable(source))?;
        Ok(Upstream {
            remote,
            branch,
            tracking: tracking.to_string(),
        })
    }

    /// Brings this clone up to date with the upstream in rounds of fetch,
    /// integrate and, with `push`, push, up to [`ATTEMPTS`] rounds.
    /// Fetch and push run without the board lock, so puts continue while
    /// they wait on the network. Integrate takes the board lock for its
    /// local step only: it merges the fetched commit into HEAD, then HEAD,
    /// the index and the working tree move to the result. A rejected push, or HEAD moved by another program during
    /// integrate, starts the next round from the fetch. A file the remote
    /// changed that is edited here stops the sync before it writes. One
    /// sync runs per clone: `sync.lock` refuses a second with
    /// [`SyncError::Busy`] once `wait` has passed; zero refuses at once. Every fetch, push and wait for the board lock
    /// shares `deadline`, and the git run at it is stopped.
    pub fn sync(
        &self,
        push: bool,
        deadline: Deadline,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        self.sync_in(SyncMode::Plain, push, deadline, wait)
    }

    /// As [`Self::sync`], in `mode`. [`SyncMode::AcceptRewrite`] merges a
    /// remote branch that no longer contains the commit the last fetch
    /// left, which the other modes refuse as [`SyncError::Rewound`]. A
    /// merge or rebase in progress and a shallow or partial clone are
    /// refused in every mode, before the board lock is taken.
    /// [`SyncMode::Guarded`] adds the guard's checks: HEAD on another
    /// branch than the guard's, an index that differs from HEAD and a git
    /// operation in progress are refused before the fetch, a merge with any
    /// conflict, any pin neither side's commit descends from or any failing
    /// record is refused before HEAD moves, writing no conflict record, and
    /// each push runs only when the guard's `before_push` answers
    /// [`BeforePush::Push`].
    pub fn sync_in(
        &self,
        mode: SyncMode<'_, '_>,
        push: bool,
        deadline: Deadline,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        match self.sync_in_checking(
            mode,
            push,
            deadline,
            wait,
            &mut |_| Ok::<(), Infallible>(()),
        )? {
            Ok(synced) => Ok(synced),
            Err(never) => match never {},
        }
    }

    /// As [`Self::sync_in`], running `check` right before every `git push`
    /// (including first push to an empty remote and every retry after a
    /// rejected push), after any [`Guard::before_push`], excluding `check`'s
    /// elapsed time from `deadline`. Returning `Err` from `check` stops the
    /// sync before pushing and returns `Ok(Err(error))`.
    pub fn sync_in_checking<E>(
        &self,
        mode: SyncMode<'_, '_>,
        push: bool,
        mut deadline: Deadline,
        wait: Duration,
        check: &mut dyn FnMut(&Pushing) -> Result<(), E>,
    ) -> Result<Result<Synced, E>, SyncError> {
        let (accept_rewrite, mut guard) = match mode {
            SyncMode::Plain => (false, None),
            SyncMode::AcceptRewrite => (true, None),
            SyncMode::Guarded(guard) => {
                self.refuse_unguarded(&guard.branch)?;
                (false, Some(guard))
            }
        };
        let upstream = self.upstream()?;
        let _only = self.sync_lock(wait.min(deadline.left()))?;
        let on_conflict = match guard {
            Some(_) => OnConflict::Refuse,
            None => OnConflict::Record,
        };
        let ssh = self.ssh();
        let maintenance = self.maintenance();
        let mut summary: Option<Integrated> = None;
        let mut reason = String::new();
        let mut created = false;
        for attempts in 1..=ATTEMPTS {
            let previous = self.tracking_before(&upstream)?;
            if let Err(failed) =
                transport::fetch(self.path(), &upstream, &ssh, maintenance, deadline)
            {
                let head = self.start_branch(&upstream, previous, push, &ssh, deadline, failed)?;
                let pushing = Pushing {
                    fetched: None,
                    new: head,
                };
                match self.push_checked(
                    &upstream,
                    pushing,
                    guard.as_deref_mut(),
                    check,
                    &ssh,
                    &mut deadline,
                )? {
                    Err(refused) => return Ok(Err(refused)),
                    // The branch is HEAD now: fetch it, and integrate
                    // finds nothing to do.
                    Ok(Pushed::Done) => created = true,
                    Ok(Pushed::Rejected(why)) => {
                        reason = why;
                        continue;
                    }
                }
                transport::fetch(self.path(), &upstream, &ssh, maintenance, deadline)?;
            }
            let fetched = self.tracking(&upstream)?;
            let before = refuse::Before {
                previous: previous.filter(|_| !accept_rewrite),
                restore: previous,
            };
            let round = match self.integrate(&upstream, fetched, before, on_conflict, deadline) {
                Ok(round) => round,
                Err(SyncError::Write(WriteError::HeadMoved)) if attempts < ATTEMPTS => continue,
                // A board lock still held when the deadline is spent is the
                // deadline running out, not a put in the way.
                Err(SyncError::Write(error))
                    if error.code() == Code::PutLocked && deadline.left().is_zero() =>
                {
                    return Err(SyncError::TimedOut {
                        operation: "integrate",
                        remote: upstream.remote.clone(),
                        left: Duration::ZERO,
                        deadline: deadline.given,
                    });
                }
                Err(error) => return Err(error),
            };
            let new = round.new;
            let total = match summary.take() {
                Some(before) => before.then(round),
                None => round,
            };
            if !push || new == fetched {
                return Ok(Ok(total.into_synced(&upstream, fetched, created, attempts)));
            }
            let pushing = Pushing {
                fetched: Some(fetched),
                new,
            };
            match self.push_checked(
                &upstream,
                pushing,
                guard.as_deref_mut(),
                check,
                &ssh,
                &mut deadline,
            )? {
                Err(refused) => return Ok(Err(refused)),
                Ok(Pushed::Done) => {
                    return Ok(Ok(total.into_synced(&upstream, fetched, true, attempts)));
                }
                Ok(Pushed::Rejected(why)) => reason = why,
            }
            summary = Some(total);
        }
        Err(SyncError::GaveUp {
            attempts: ATTEMPTS,
            reason,
        })
    }

    /// Runs `guard` and `check` for `pushing`, then pushes `pushing.new`
    /// leased to `pushing.fetched`.
    fn push_checked<E>(
        &self,
        upstream: &Upstream,
        pushing: Pushing,
        guard: Option<&mut Guard<'_>>,
        check: &mut dyn FnMut(&Pushing) -> Result<(), E>,
        ssh: &Ssh,
        deadline: &mut Deadline,
    ) -> Result<Result<Pushed, E>, SyncError> {
        if let Some(refused) =
            Self::before_push(guard, check, deadline, pushing.fetched, pushing.new)?
        {
            return Ok(Err(refused));
        }
        let commit = pushing.new.to_string();
        Ok(Ok(transport::push(
            self.path(),
            upstream,
            &commit,
            pushing.fetched,
            ssh,
            *deadline,
        )?))
    }

    /// After a fetch that failed with `failed`, gives HEAD, to push to create
    /// the remote branch, when the remote answers that it has none, this clone
    /// never fetched it (`previous` is `None`), the sync may push and HEAD
    /// has a commit; the caller then fetches what the push made. A remote
    /// that has the branch, or that does not answer, keeps `failed`; a
    /// branch this clone fetched before, a sync without push and an unborn
    /// HEAD are [`SyncError::NoBranch`].
    fn start_branch(
        &self,
        upstream: &Upstream,
        previous: Option<ObjectId>,
        push: bool,
        ssh: &Ssh,
        deadline: Deadline,
        failed: SyncError,
    ) -> Result<ObjectId, SyncError> {
        if !matches!(failed, SyncError::Failed { .. }) {
            return Err(failed);
        }
        match transport::lacks_branch(self.path(), upstream, ssh, deadline) {
            Ok(true) => {}
            Err(timed_out @ SyncError::TimedOut { .. }) => return Err(timed_out),
            Ok(false) | Err(_) => return Err(failed),
        }
        let absent = || SyncError::NoBranch {
            remote: upstream.remote.clone(),
            branch: upstream.branch.clone(),
            previous,
            push,
        };
        match self.head()? {
            Some(head) if previous.is_none() && push => Ok(head),
            _ => Err(absent()),
        }
    }

    /// Asks `guard`, when there is one, and then `check` whether to push
    /// `new` over `fetched`, moving `deadline` later by the time either
    /// takes. A guard's [`BeforePush::Hold`] stops with [`SyncError::Held`];
    /// an error from `check` stops before the push and returns `Ok(Some(e))`.
    fn before_push<E>(
        guard: Option<&mut Guard<'_>>,
        check: &mut dyn FnMut(&Pushing) -> Result<(), E>,
        deadline: &mut Deadline,
        fetched: Option<ObjectId>,
        new: ObjectId,
    ) -> Result<Option<E>, SyncError> {
        let pushing = Pushing { fetched, new };
        if let Some(guard) = guard {
            let asked = std::time::Instant::now();
            let answer = (guard.before_push)(&pushing);
            // The guard's own work has its own limit; the sync deadline
            // covers git's fetches and pushes.
            deadline.excluding(asked.elapsed());
            if answer == BeforePush::Hold {
                return Err(SyncError::Held { new });
            }
        }
        let checked = std::time::Instant::now();
        let outcome = check(&pushing);
        deadline.excluding(checked.elapsed());
        Ok(outcome.err())
    }

    /// Takes an exclusive file lock on `sync.lock` in the git directory, which
    /// admits one sync at a time, trying again until `wait` has passed, then
    /// refuses with [`SyncError::Busy`]. The kernel drops the lock when the
    /// process ends, however it ends, so a file left behind by a killed sync
    /// does not hold anything.
    fn sync_lock(&self, wait: Duration) -> Result<crumbkit_durable::PathLock, SyncError> {
        use crumbkit_durable::{LockError, PathLock};
        let lock = self.git_dir().join("sync.lock");
        PathLock::acquire(&lock, std::time::Instant::now() + wait).map_err(|error| match error {
            LockError::Io { path, source, .. } => SyncError::Write(WriteError::Io { path, source }),
            _ => SyncError::Busy { lock },
        })
    }

    /// The commit `upstream`'s tracking ref names before a fetch, or `None`
    /// when the ref does not exist yet (a first sync). A ref that exists and
    /// cannot be read is an error, so it is never taken for a first sync.
    fn tracking_before(&self, upstream: &Upstream) -> Result<Option<ObjectId>, SyncError> {
        let found = self
            .git()
            .try_find_reference(upstream.tracking.as_str())
            .map_err(|source| self.unreadable(source))?;
        let Some(mut found) = found else {
            return Ok(None);
        };
        let id = found
            .peel_to_id()
            .map_err(|source| self.unreadable(source))?;
        Ok(Some(model_id(&id)))
    }

    /// The commit `upstream`'s tracking ref names after a fetch.
    fn tracking(&self, upstream: &Upstream) -> Result<ObjectId, SyncError> {
        let mut found = self
            .git()
            .find_reference(upstream.tracking.as_str())
            .map_err(|source| self.unreadable(source))?;
        let id = found
            .peel_to_id()
            .map_err(|source| self.unreadable(source))?;
        Ok(model_id(&id))
    }

    /// The files of `commit`'s tree, or none for `None`.
    fn files_of(&self, commit: Option<ObjectId>) -> Result<Files, SyncError> {
        let Some(commit) = commit else {
            return Ok(Files::new());
        };
        self.files(self.tree_of(self.gix_id(commit)?)?)
    }

    /// The tree of the commit `id`.
    fn tree_of(&self, id: gix::ObjectId) -> Result<gix::ObjectId, SyncError> {
        let commit = self
            .git()
            .find_commit(id)
            .map_err(|source| self.unreadable(source))?;
        let tree = commit.tree_id().map_err(|source| self.unreadable(source))?;
        Ok(tree.detach())
    }

    /// Every file beneath the tree `root`, by path.
    fn files(&self, root: gix::ObjectId) -> Result<Files, SyncError> {
        let git = self.git();
        let mut files = Files::new();
        let mut pending = vec![(BString::default(), root)];
        while let Some((prefix, tree)) = pending.pop() {
            let tree = git
                .find_tree(tree)
                .map_err(|source| self.unreadable(source))?;
            let decoded = tree.decode().map_err(|source| self.unreadable(source))?;
            for entry in decoded.entries {
                let mut path = prefix.clone();
                path.extend_from_slice(entry.filename);
                let kind = entry.mode.kind();
                if kind == EntryKind::Tree {
                    path.push(b'/');
                    pending.push((path, entry.oid.to_owned()));
                } else {
                    files.insert(path, (entry.oid.to_owned(), kind));
                }
            }
        }
        Ok(files)
    }

    /// The paths to write between `old` and `new`, each with the blob and
    /// mode to write there, or `None` to remove the file. A path is listed when
    /// `old` and `new` differ there, and also when the target of a checkout
    /// in `recorded` differs from both at a path that checkout wrote. A file
    /// whose working-tree bytes are none of its old blob, its new one or the
    /// blob a recorded checkout wrote there is edited, and stops
    /// the sync, as does a file that is, or lies beneath a directory that
    /// is, a symlink on disk, which a write would follow; a path that is not
    /// a plain file in `new` is removed. A path that names git's directory
    /// is checked before all that, by [`Change::in_git`].
    fn changes(
        &self,
        old: &Files,
        new: &Files,
        recorded: &[Written],
    ) -> Result<Vec<Change>, SyncError> {
        let mut changes = Vec::new();
        let paths: std::collections::BTreeSet<_> = old
            .keys()
            .chain(new.keys())
            .chain(recorded.iter().flat_map(Written::paths))
            .collect();
        for path in paths {
            let (was, now) = (old.get(path), new.get(path));
            let written: Vec<_> = recorded
                .iter()
                .filter(|checkout| checkout.wrote(path))
                .map(|checkout| checkout.target.get(path))
                .collect();
            if was == now && written.iter().all(|entry| *entry == was) {
                continue;
            }
            let (in_new, was, now) = (now.is_some(), File::of(was), File::of(now));
            let written: Vec<_> = written.into_iter().map(File::of).collect();
            let path = path.to_string();
            if let Some(in_git) = Change::in_git(&path, in_new, was, &written) {
                changes.push(in_git?);
                continue;
            }
            // A prefix that is still a file here, which the remote turned
            // into a directory, holds no symlink; check_out removes it first.
            let symlink = match self.symlink_on_way(&path) {
                Err(GitError::File { source, .. })
                    if source.kind() == io::ErrorKind::NotADirectory =>
                {
                    None
                }
                other => other?,
            };
            if let Some(symlink) = symlink {
                return Err(SyncError::Symlink { path, symlink });
            }
            let change = Change {
                path,
                was,
                now,
                written,
            };
            if change.is_edited(self.working_held(&change.path)?) {
                return Err(SyncError::Edited {
                    path: change.path,
                    staged: false,
                });
            }
            changes.push(change);
        }
        Ok(changes)
    }

    /// Moves HEAD from `old` to `new` and makes the working tree and index
    /// follow: each changed file is written or removed, then HEAD moves,
    /// then the index is written, as a put finishes. Before it writes
    /// anything it refuses a change a person staged in git's index at a
    /// path it would write; the index stays locked from that check until it
    /// is written, so nothing can be staged in between. Returns each file
    /// edited since `changes` compared it, which it leaves as edited.
    fn check_out(
        &self,
        lock: &Lock,
        old: Option<ObjectId>,
        new: ObjectId,
        changes: Vec<Change>,
        mut recorded: Vec<Recorded>,
    ) -> Result<Vec<Fields>, SyncError> {
        let (index_lock, index, owner) = self.lock_index(lock)?;
        if let Some(change) = (changes.iter())
            .find(|change| change.is_staged_edit(IndexEntry::at(&index, &change.path)))
        {
            return Err(SyncError::Edited {
                path: change.path.clone(),
                staged: true,
            });
        }
        let mut staged = Staged {
            commit: new,
            parent: old,
            index,
            index_lock,
            owner,
        };
        let mut kept = Vec::new();
        recorded.retain(|checkout| checkout.target != new);
        recorded.push(Recorded {
            started: old.map_or(Started::Unborn, Started::At),
            target: new,
        });
        self.record_checkout(lock, &recorded)?;
        stop::at(Stop::Record);
        for (position, change) in change::unstage_in_git(&mut staged.index, changes).enumerate() {
            let held = self.working_held(&change.path)?;
            if change.is_edited(held) {
                kept.push(fields_at(&change.path));
            } else if let Some(now) = change.now {
                let bytes = self
                    .read_blob(now.blob)?
                    .ok_or_else(|| self.missing(now.blob, "the blob is over the size limit"))?;
                self.write_file_as(lock, &change.path, &bytes, change.executable(now, held))?;
            } else {
                self.remove_file(lock, &change.path)?;
            }
            match change.now {
                Some(now) => stage_entry(
                    &mut staged.index,
                    &change.path,
                    self.gix_id(now.blob)?,
                    change.executable(now, held),
                ),
                None => unstage_entry(&mut staged.index, &change.path),
            }
            if position == 0 {
                stop::at(Stop::FirstFile);
            }
        }
        stop::at(Stop::LastFile);
        self.finish(lock, staged, "board sync")?;
        self.clear_checkout(lock)?;
        Ok(kept)
    }

    fn unreadable(&self, source: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> SyncError {
        GitError::Unreadable {
            repository: self.path().to_path_buf(),
            source: source.into(),
        }
        .into()
    }
}

/// The files of a recorded checkout: those of the commit it was moving to,
/// and those of the commit it started from when the record holds it.
struct Written {
    start: Option<Files>,
    target: Files,
}

impl Written {
    /// Every path of either commit.
    fn paths(&self) -> impl Iterator<Item = &BString> {
        self.start
            .iter()
            .flat_map(Files::keys)
            .chain(self.target.keys())
    }

    /// Whether the checkout wrote `path`, which is where its start and
    /// target commits differ. A start the record does not hold means no
    /// path was written.
    fn wrote(&self, path: &BString) -> bool {
        self.start
            .as_ref()
            .is_some_and(|start| start.get(path) != self.target.get(path))
    }
}
