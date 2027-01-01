//! Listing the directories of a walk on several threads, ahead of the
//! thread that walks them.

use std::cell::OnceCell;
use std::collections::HashSet;
use std::io;
use std::panic;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::thread;

use board_model::{LogicalPath, Stat};

use crate::address;
use crate::git::GitError;
use crate::tree::{Addressing, Folded, RawEntry, Visit};
use crate::worktree::{Listing, WorkingTree};

mod cached;
use cached::raw_in;
pub use cached::{Directories, DirectoryListing, Item, ItemType};
pub(super) use cached::{items, raw};

/// One item of a directory as the file system lists it: its name as git
/// spells it, and what it is.
pub(crate) struct Raw {
    pub(crate) name: Vec<u8>,
    pub(crate) kind: RawKind,
    /// Its logical path, when the listing thread was given its directory's.
    pub(crate) logical: Option<LogicalPath>,
}

pub(crate) enum RawKind {
    /// A directory, whether it holds `.git`, and whether its cached listing
    /// in `earlier` was already verified unchanged.
    Directory { has_git: bool, verified: bool },
    /// A file, with its metadata.
    File(Stat),
    /// A symlink, with its metadata and its target, if that can be read.
    Symlink { stat: Stat, target: Option<Vec<u8>> },
    /// An item whose type or metadata cannot be read.
    Unreadable,
}

/// The logical path of `raw` inside the directory at `parent`, guessing its
/// segment from how it was listed: a directory's is its whole name, and
/// anything else's drops `.json`, as [`address::segment`] gives once the
/// walk has classified it.
fn logical(parent: &LogicalPath, raw: &Raw) -> Option<LogicalPath> {
    let name = std::str::from_utf8(&raw.name).ok()?;
    let segment = match raw.kind {
        RawKind::Directory { .. } => name,
        _ => name.strip_suffix(".json").unwrap_or(name),
    };
    address::child(parent, segment)
}

/// Lists `directory` beneath `root` as [`items`] does, with each item's
/// metadata, its logical path when `parent` is the directory's, and how it
/// was listed. When `verified` is true, `directory`'s listing in `earlier`
/// was already verified unchanged while listing its parent.
pub(super) fn read(
    (root, directory): (&Path, &Path),
    listings: &AtomicUsize,
    earlier: (&Directories, i64),
    parent: Option<&LogicalPath>,
    verified: bool,
) -> io::Result<(Vec<Raw>, Option<DirectoryListing>)> {
    let absolute = root.join(directory);
    let (items, listed) = if verified && let Some(listed) = earlier.0.get(directory) {
        (listed.items.clone(), Some(listed.clone()))
    } else {
        items((root, directory), listings, earlier)?
    };
    let raw = items.into_iter().map(|item| {
        let mut raw = raw_in(&absolute, directory, item, Some(earlier));
        raw.logical = parent.and_then(|parent| logical(parent, &raw));
        raw
    });
    Ok((raw.collect(), listed))
}

/// A directory to list, with the payload the walk gave it and whether its
/// cached listing in `earlier` was already verified unchanged.
type ToList<P> = (PathBuf, P, bool);

/// A directory listed, with its payload: the listing and how it was listed,
/// or the payload of the panic that listing it raised.
type Reply<P> = (
    PathBuf,
    P,
    thread::Result<io::Result<(Vec<Raw>, Option<DirectoryListing>)>>,
);

/// Lists the directories received from `take`, one at a time, until the
/// walk stops receiving, or until it has dropped its sender and every
/// directory already sent has been listed. Only one thread waits on the
/// receiver; the others wait for the lock. Every directory received gets
/// one reply: a panic while listing it is caught and sent as the reply.
fn list_from<P: Addressing>(
    (root, listings, earlier): (&Path, &AtomicUsize, (&Directories, i64)),
    take: &Mutex<Receiver<ToList<P>>>,
    send: &Sender<Reply<P>>,
) {
    loop {
        let received = take.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok((directory, payload, verified)) = received else {
            return;
        };
        let parent = payload.logical().cloned();
        let listed = panic::catch_unwind(|| {
            read(
                (root, &directory),
                listings,
                earlier,
                parent.as_ref(),
                verified,
            )
        });
        if send.send((directory, payload, listed)).is_err() {
            return;
        }
    }
}

impl<T: Send> WorkingTree<'_, '_, T> {
    /// Visits as [`crate::tree::Tree::visit_all`] does, listing directories
    /// on the repository's threads ahead of `visit`, which runs on this
    /// thread: a directory is listed as soon as `visit` returns it.
    ///
    /// # Panics
    ///
    /// When a listing thread panics, with its payload, as if the panic
    /// were here: the thread catches it and sends it back as the
    /// directory's listing, and this thread raises it. `read` makes no
    /// call that panics today.
    pub(crate) fn visit_ahead<P: Send + Addressing>(
        &mut self,
        start: (PathBuf, P),
        visit: Visit<'_, Self, P>,
    ) -> Result<(), GitError> {
        let repository = self.repository;
        let root = repository.path();
        let listings = repository.listings();
        let earlier = (self.earlier, self.started_ns);
        let (to_list, take) = mpsc::channel();
        let (send, listed) = mpsc::channel();
        let take = &Mutex::new(take);
        thread::scope(|scope| {
            // The closure owns the sender, so returning or a panic in
            // `visit` drops it. Dropping it ends each listing thread once
            // the directories already sent have been listed, and the scope
            // then joins them. A listing thread catches its own panics, so
            // the join raises none.
            let to_list = to_list;
            for _ in 0..repository.threads() {
                let send = send.clone();
                scope.spawn(move || list_from((root, listings, earlier), take, &send));
            }
            drop(send);
            self.visit_received(start, visit, &to_list, &listed)
        })
    }

    /// The entries of `directory`, listed as `raw`, as git sees them, kept
    /// as its listing so that a later lookup there reads nothing again, and
    /// the logical path each was listed with. Also records child directories
    /// whose cached listing in `earlier` was already verified unchanged.
    fn classify(
        &mut self,
        directory: &Path,
        raw: Vec<Raw>,
        verified: &mut HashSet<PathBuf>,
    ) -> (Rc<[RawEntry<PathBuf>]>, Vec<Option<LogicalPath>>) {
        let (mut items, mut seen, mut given) = (Vec::new(), Vec::new(), Vec::new());
        for mut raw in raw {
            // An item already classified is not read again, so its type
            // is not needed.
            let (name, file_type) = (raw.name.clone(), None);
            let child_verified = matches!(raw.kind, RawKind::Directory { verified: true, .. });
            items.push(Item { name, file_type });
            let logical = raw.logical.take();
            let entry = self.seen(directory, raw);
            if let Some(ref seen_entry) = entry {
                given.push(logical);
                if child_verified && let crate::tree::Kind::Directory(ref child) = seen_entry.kind {
                    verified.insert(child.clone());
                }
            }
            seen.push(OnceCell::from(entry));
        }
        let listed = seen.iter().filter_map(|seen| seen.get()?.clone()).collect();
        let listing = Listing {
            items,
            seen,
            folded: Folded::default(),
        };
        self.listed.insert(directory.to_path_buf(), listing);
        (listed, given)
    }

    /// Visits each directory as its listing arrives from `listed`, sending
    /// the directories `visit` returns to `to_list`, until every directory
    /// sent has been visited. A listing that is a panic's payload is raised
    /// here.
    pub(crate) fn visit_received<P: Addressing>(
        &mut self,
        start: (PathBuf, P),
        visit: Visit<'_, Self, P>,
        to_list: &Sender<ToList<P>>,
        listed: &Receiver<Reply<P>>,
    ) -> Result<(), GitError> {
        let root = self.repository.path();
        let mut awaited: usize = 0;
        let mut verified: HashSet<PathBuf> = HashSet::new();
        let mut next = vec![start];
        loop {
            for (directory, payload) in next {
                let hit = verified.remove(&directory);
                to_list
                    .send((directory, payload, hit))
                    .expect("the walk holds the receiver until every listing thread has ended");
                awaited += 1;
            }
            if awaited == 0 {
                return Ok(());
            }
            // A listing thread ends only once this sender is dropped or
            // the receiver is, and both outlive this loop; a panic while
            // listing is caught on the thread, so it does not end it.
            let (directory, payload, raw) = listed
                .recv()
                .expect("a listing thread lives until the walk drops its sender");
            awaited -= 1;
            let raw = raw.unwrap_or_else(|payload| panic::resume_unwind(payload));
            let listed = raw
                .map(|(raw, listed)| {
                    if let Some(listed) = listed {
                        self.directories.insert(directory.clone(), listed);
                    }
                    let (entries, given) = self.classify(&directory, raw, &mut verified);
                    self.given = (payload.logical().cloned())
                        .map(|parent| (directory.clone(), parent, given));
                    entries
                })
                .map_err(|source| GitError::File {
                    path: root.join(&directory),
                    source,
                });
            next = visit(self, (directory, payload), listed)?;
        }
    }
}
