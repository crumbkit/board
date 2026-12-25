//! Resolving a logical path to a Location (docs/architecture/paths.md, Pointers:
//! links and mounts). Pointers are followed with POSIX symlink semantics.

use std::collections::{HashSet, VecDeque};
use std::path::Path;

use board_model::{
    BlobSet, Board, Code, Location, LogicalPath, Mount, Object, ObjectId, Pointer, Source,
};

use crate::address::{Named, Pointers};
use crate::git::{CommitTree, Contents, GitError, Repository, Sizes, latest};
use crate::mounts::PinError;
use crate::repositories::Repositories;
use crate::symlink::{Chains, End, Node, ROOT, Refused};
use crate::tree::{Kind, RawEntry, Tree};
use crate::worktree::{Known, Listings, WorkingTree};
use crate::write::Target;

mod error;

pub(crate) use error::{MAX_NEAREST, nearest, offered, ranked};
pub use error::{MAX_NEAREST_LISTED, ResolveError};

/// The board `tree` is the source of.
fn board_of<T: Tree>(tree: &T) -> Board {
    Board {
        repository: tree.repository().to_path_buf(),
        source: tree.source(),
    }
}

/// The most pointers one resolution follows, as POSIX allows symlinks.
pub const MAX_HOPS: usize = 40;

/// Where a path that names nothing would be: its deepest ancestor that
/// resolves, and the segments past it (docs/architecture/paths/writes.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ancestor {
    /// Where the ancestor resolved, with every pointer followed.
    pub location: Location,
    /// The segments of the path past the ancestor; at least one.
    pub rest: Vec<String>,
    /// The ancestor's own logical path.
    pub logical: LogicalPath,
}

impl Ancestor {
    /// The physical path the rest would have beneath the ancestor: in it,
    /// when it is a directory, or in the directory beside it, when it is a
    /// JSON file. `None` when it is any other file, which holds nothing.
    pub fn path(&self) -> Option<String> {
        let directory = match self.location.object {
            Object::Directory => self.location.path.as_str(),
            Object::Blob(_) => self.location.path.strip_suffix(".json")?,
        };
        let mut parts: Vec<&str> = Vec::new();
        if !directory.is_empty() {
            parts.push(directory);
        }
        parts.extend(self.rest.iter().map(String::as_str));
        Some(parts.join("/"))
    }
}

impl Repositories {
    /// Resolves `path` in `source` of the board's own repository, following
    /// every pointer on the way, including one at the end.
    pub fn resolve(&self, source: &Source, path: &LogicalPath) -> Result<Location, ResolveError> {
        match source {
            Source::Commit(commit) => self.resolve_in(self.root(), *commit, path),
            Source::WorkingTree => self.snapshot()?.resolve(path),
        }
    }

    /// Resolves `path` in `commit` of `repository`, which is the board's own
    /// or one its mounts name, as [`Repositories::resolve`] does.
    pub fn resolve_in(
        &self,
        repository: &Repository,
        commit: ObjectId,
        path: &LogicalPath,
    ) -> Result<Location, ResolveError> {
        self.in_commit(repository, commit)?.resolve(path)
    }

    /// A resolver for many paths in `commit` of `repository`, as
    /// [`Repositories::resolve_in`] resolves one.
    pub fn in_commit<'r>(
        &'r self,
        repository: &'r Repository,
        commit: ObjectId,
    ) -> Result<InCommit<'r>, GitError> {
        Ok(InCommit {
            repositories: self,
            tree: repository.commit_tree(commit)?.sizing(Sizes::Symlinks),
            pointers: Pointers::default(),
            chains: Chains::default(),
        })
    }

    /// The deepest ancestor of `path` that resolves in the working tree,
    /// as [`Resolver::ancestor`] finds it.
    pub fn ancestor(&self, path: &LogicalPath) -> Result<Ancestor, ResolveError> {
        self.snapshot()?.ancestor(path)
    }

    /// A resolver for many paths in the snapshot of the working tree that
    /// `walked`, a walk's listings, holds. It hashes a file it picks or
    /// reads only when neither the walk nor `known` knows its blob.
    pub fn resolver<'k>(
        &self,
        known: Known<'k>,
        walked: Listings,
    ) -> Result<Resolver<'_, 'k>, GitError> {
        let tree = self.root().working_tree(Some(known))?.on_demand();
        Ok(Resolver {
            repositories: self,
            tree: tree.listed(walked),
            pointers: Pointers::default(),
            chains: Chains::default(),
        })
    }

    /// A resolver for many paths in one snapshot of the working tree, which
    /// hashes each file it picks or reads, once. A batch of writes checks every record
    /// against one snapshot, so it lists each directory once.
    pub fn snapshot(&self) -> Result<Resolver<'_, 'static>, GitError> {
        self.snapshot_from(Seen::default())
    }

    /// A resolver of the working tree as [`Repositories::snapshot`] gives
    /// it, which reads nothing that `seen`, from an earlier resolver of
    /// it, holds: what it listed, hashed and read as pointers.
    pub fn snapshot_from(&self, seen: Seen) -> Result<Resolver<'_, 'static>, GitError> {
        let tree = self.root().working_tree(None)?.on_demand();
        Ok(Resolver {
            repositories: self,
            tree: tree.listed(seen.listings),
            pointers: seen.pointers,
            chains: seen.chains,
        })
    }

    /// Resolves `path` in `tree`, following a pointer at its end when
    /// `follow_last` is set.
    pub(crate) fn resolve_tree<T: Tree>(
        &self,
        tree: &mut T,
        path: &LogicalPath,
        follow_last: bool,
        (pointers, chains): (&mut Pointers, &mut Chains<T::Directory>),
    ) -> Result<Location, ResolveError> {
        let mut trail = Trail {
            path: path.clone(),
            pointers: Vec::new(),
            visited: HashSet::new(),
            link: None,
            follow_last,
        };
        let segments = path.segments().map(str::to_owned).collect();
        self.walk(tree, segments, 0, &mut trail, (pointers, chains))
    }

    /// Resolves `remaining` from the root of `tree`, recording on `trail`
    /// every pointer followed. A mount
    /// continues in the mounted repository with what remains. The first
    /// `from_link` segments came from the last link's target, so a miss
    /// among them is that link dangling.
    fn walk<T: Tree>(
        &self,
        tree: &mut T,
        mut remaining: VecDeque<String>,
        mut from_link: usize,
        trail: &mut Trail,
        (pointers, chains): (&mut Pointers, &mut Chains<T::Directory>),
    ) -> Result<Location, ResolveError> {
        let path = &trail.path.clone();
        let board = board_of(tree);
        let mut directory = Some((tree.root(), ROOT));
        let mut physical: Vec<String> = Vec::new();
        let mut object = Object::Directory;
        while let Some(segment) = remaining.pop_front() {
            let missing = |from_link: usize, trail: &Trail| match &trail.link {
                Some((link, target)) if from_link > 0 => ResolveError::Dangling {
                    path: path.clone(),
                    link: link.clone(),
                    target: target.clone(),
                },
                _ => not_found(path, remaining.len()),
            };
            let Some((current, place)) = directory.take() else {
                return Err(missing(from_link, trail));
            };
            let entries = tree.alike(&current, segment.as_bytes(), Some(&segment))?;
            let Some(entry) = pick(
                tree,
                &current,
                &entries,
                segment,
                remaining.is_empty(),
                path,
                pointers,
            )?
            else {
                let missed = missing(from_link, trail);
                return Err(offered(pointers, missed, (tree, &current)));
            };
            let entry = tree.settle(&current, entry);
            from_link = usize::saturating_sub(from_link, 1);
            physical.push(String::from_utf8_lossy(&entry.name).into_owned());
            let reached = path.segments().count().saturating_sub(remaining.len());
            let entered = chains.enter(tree, place, &entry);
            let (entry, at) = &through(tree, chains, entered, entry, &physical, (path, reached))?;
            match &entry.kind {
                Kind::Directory(child) => {
                    object = Object::Directory;
                    directory = Some((child.clone(), entered));
                }
                Kind::File(id) => {
                    object = Object::Blob(*id);
                    if remaining.is_empty() && !trail.follow_last {
                        continue;
                    }
                    let held = (entry, physical.join("/"));
                    let Some(next) = pointer(tree, (chains, *at), held, path, pointers)? else {
                        continue;
                    };
                    trail.pointers.push(Location {
                        board: board.clone(),
                        path: physical.join("/"),
                        object,
                        pointers: Vec::new(),
                        follow: next.follow(),
                    });
                    if trail.pointers.len() > MAX_HOPS {
                        return Err(ResolveError::TooManyHops { path: path.clone() });
                    }
                    match next {
                        Pointer::Link(target) => {
                            let next: VecDeque<String> = target
                                .segments()
                                .map(str::to_owned)
                                .chain(remaining.drain(..))
                                .collect();
                            if !trail.visited.insert((board.clone(), next.clone())) {
                                return Err(ResolveError::Cycle { path: path.clone() });
                            }
                            from_link = target.segments().count();
                            trail.followed_link(target);
                            remaining = next;
                            directory = Some((tree.root(), ROOT));
                            physical.clear();
                            object = Object::Directory;
                        }
                        Pointer::Mount(mount) => {
                            let mount = self.read_as(&board.source, &physical.join("/"), mount);
                            let from = &board.repository;
                            return self.enter(from, &mount, remaining, from_link, trail, pointers);
                        }
                    }
                }
                Kind::Symlink(id) => object = Object::Blob(*id),
                Kind::Submodule => return Err(ResolveError::Submodule { path: path.clone() }),
                Kind::Unreadable => return Err(ResolveError::Unreadable { path: path.clone() }),
                Kind::Unhashed(_) => unreachable!("resolution settles each entry it picks"),
            }
        }
        Ok(Location {
            board,
            path: physical.join("/"),
            object,
            pointers: std::mem::take(&mut trail.pointers),
            follow: None,
        })
    }

    /// The commit the repository `mount`, a pointer in the repository at
    /// `from`, names now at its `follow` ref. A missing repository is
    /// `mount::repo_missing`; a ref that is missing, not a valid name, or not
    /// peeled to a commit is `mount::follow_missing`.
    pub(crate) fn followed(&self, from: &Path, mount: &Mount) -> Result<ObjectId, Code> {
        let mounted = self.mounted(from, mount).ok_or(Code::MountRepoMissing)?;
        at_ref(&mounted, &mount.follow)
    }

    /// A new mount of the repository at `repo`, a path as a pointer in the
    /// repository at `from` would hold it, following `follow` or else the
    /// branch checked out there, at the commit that ref names now, found as
    /// `mount update` finds it. `None` when no `follow` is
    /// given and the checked-out branch has no commit, or HEAD is detached.
    /// A repository that cannot be opened is `mount::repo_missing`, and a
    /// ref that names no commit is `mount::follow_missing`.
    pub fn mounting(
        &self,
        from: &Path,
        repo: &str,
        follow: Option<String>,
    ) -> Result<Option<Mount>, Code> {
        // `mounted` reads only `repo`; `follow` and `commit` are set below.
        let mut mount = Mount {
            repo: repo.to_owned(),
            follow: String::new(),
            commit: ObjectId::Sha1([0; 20]),
        };
        let mounted = self.mounted(from, &mount).ok_or(Code::MountRepoMissing)?;
        let git = mounted.git();
        let branch = || {
            let head = git.head_name().ok().flatten();
            let head = head.filter(|_| git.head_id().is_ok());
            head.map(|name| name.shorten().to_string())
        };
        let Some(follow) = follow.or_else(branch) else {
            return Ok(None);
        };
        mount.follow = follow;
        mount.commit = at_ref(&mounted, &mount.follow)?;
        Ok(Some(mount))
    }

    /// The pointer file at `path` in the working tree, which is not
    /// followed: where it is, its blob and bytes, and what it points at.
    /// `None` when `path` names a file that is not a pointer.
    pub fn pointer_at(
        &self,
        path: &LogicalPath,
    ) -> Result<Option<(Target, Contents, Pointer)>, PinError> {
        let refused = |code| PinError::Mount {
            path: path.clone(),
            code,
        };
        let target = self.pointer_target(path)?;
        let Object::Blob(resolved) = target.location.object else {
            return Ok(None);
        };
        if !board_model::can_hold_pointer(&target.path) {
            return Ok(None);
        }
        let root = self.root();
        let read = root
            .reader()
            .read(&Source::WorkingTree, &target.path, resolved);
        let Some(contents) = latest(read).map_err(|error| refused(error.code()))? else {
            return Ok(None);
        };
        match board_model::pointer(&contents.bytes) {
            Ok(Some(pointer)) => Ok(Some((target, contents, pointer))),
            Ok(None) => Ok(None),
            Err(error) => Err(refused(error.code())),
        }
    }

    /// Continues with `remaining` at the root of the tree `mount`, a pointer
    /// in the repository at `from`, names.
    fn enter(
        &self,
        from: &Path,
        mount: &Mount,
        remaining: VecDeque<String>,
        from_link: usize,
        trail: &mut Trail,
        pointers: &mut Pointers,
    ) -> Result<Location, ResolveError> {
        let at = trail.last_pointer();
        let crossing = (from.to_path_buf(), mount.repo.clone(), mount.commit);
        pointers.crossed.push(crossing);
        let mounted = self
            .mounted(from, mount)
            .ok_or_else(|| ResolveError::RepoMissing {
                path: at.clone(),
                repo: mount.repo.clone(),
            })?;
        let key = (mounted.path().to_path_buf(), mount.commit);
        let (mut tree, mut chains) = if let Some((decoded, chains)) = pointers.entered.remove(&key)
        {
            (mounted.resume(mount.commit, decoded), chains)
        } else {
            let tree =
                mounted
                    .commit_tree(mount.commit)
                    .map_err(|_| ResolveError::CommitMissing {
                        path: at,
                        commit: mount.commit,
                    })?;
            (tree.sizing(Sizes::Symlinks), Chains::default())
        };
        let board = Board {
            repository: mounted.path().to_path_buf(),
            source: tree.source(),
        };
        // One resolution cannot cycle through mounts alone: each pins a
        // commit, and no commit can hold its own id. A walk across commits
        // can still repeat a board, as two boards that mount each other at
        // successive commits do; `walk_mounts` stops there. Here a cycle
        // needs a link, and the hop limit bounds the rest; this key catches
        // a link cycle met through a mount.
        let followed = if trail.visited.insert((board, remaining.clone())) {
            let chains = &mut chains;
            self.walk(&mut tree, remaining, from_link, trail, (pointers, chains))
        } else {
            Err(ResolveError::Cycle {
                path: trail.path.clone(),
            })
        };
        pointers.entered.insert(key, (tree.decoded(), chains));
        followed
    }
}

/// Resolves paths in one snapshot of the working tree: each directory is
/// listed once, however many paths pass through it.
pub struct Resolver<'r, 'k> {
    repositories: &'r Repositories,
    tree: WorkingTree<'r, 'k>,
    pointers: Pointers<'k>,
    pub(crate) chains: Chains<std::path::PathBuf>,
}

/// What a resolver of the working tree listed, hashed and read as
/// pointers, which another resolver of the same snapshot starts from
/// ([`Repositories::snapshot_from`]).
#[derive(Debug, Default)]
pub struct Seen {
    listings: Listings,
    pointers: Pointers<'static>,
    chains: Chains<std::path::PathBuf>,
}

impl Resolver<'_, 'static> {
    /// What this resolver listed, hashed and read as pointers.
    #[must_use]
    pub fn seen(self) -> Seen {
        Seen {
            listings: self.tree.listings(),
            pointers: self.pointers,
            chains: self.chains,
        }
    }
}

impl std::fmt::Debug for Resolver<'_, '_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Resolver")
            .field("repository", &self.repositories.root().path())
            .finish_non_exhaustive()
    }
}

impl<'k> Resolver<'_, 'k> {
    /// This resolver, taking each blob in `plain` to hold no pointer
    /// without reading it, as an index's facts can tell.
    #[must_use]
    pub fn knowing(mut self, plain: &'k BlobSet) -> Self {
        self.pointers = self.pointers.knowing(plain);
        self
    }

    /// This resolver, whose refusal of a path that names nothing names no
    /// entry near it, as a decision reports none: ranking them lists the
    /// directory.
    #[must_use]
    pub fn unranked(mut self) -> Self {
        self.pointers.unranked = true;
        self
    }

    pub(crate) fn repository(&self) -> &Repository {
        self.repositories.root()
    }

    /// How many files this resolver has read to learn what they hold as a
    /// pointer. Work-count tests read it.
    pub fn pointers_read(&self) -> usize {
        self.pointers.read
    }

    /// This resolver, recording into `reads` what each resolution reads of
    /// the working tree ([`crate::reads`]).
    #[must_use]
    pub fn reading(mut self, reads: crate::reads::Reads) -> Self {
        self.tree = self.tree.reading(reads);
        self
    }

    /// Each mount its resolutions crossed or tried since the last call.
    pub fn crossed(&mut self) -> Vec<crate::Crossing> {
        std::mem::take(&mut self.pointers.crossed)
    }

    /// Resolves `path` as [`Repositories::resolve`] does in the working
    /// tree.
    pub fn resolve(&mut self, path: &LogicalPath) -> Result<Location, ResolveError> {
        self.repositories.resolve_tree(
            &mut self.tree,
            path,
            true,
            (&mut self.pointers, &mut self.chains),
        )
    }

    /// The file at the `/`-separated `path` in `board`, whose blob was
    /// `blob` when it was walked, as [`Reader::read`](crate::Reader::read)
    /// reads it, with a symlink in this working tree followed through this
    /// snapshot. A board in the working tree is the root repository's, as a
    /// snapshot has only that one.
    pub fn read(
        &mut self,
        board: &Board,
        path: &str,
        blob: ObjectId,
    ) -> Result<Option<Contents>, GitError> {
        if board.source != Source::WorkingTree {
            return self
                .repositories
                .repository(board)?
                .reader()
                .read(&board.source, path, blob);
        }
        let root = self.repositories.root();
        let snapshot = (&mut self.tree, &mut self.chains);
        root.read_walked(move || Ok(snapshot), Path::new(path), Some(blob))
    }

    /// Resolves `path` as [`Resolver::resolve`] does, except that a pointer
    /// at the end is not followed, as `lstat` does not follow a symlink.
    pub fn resolve_pointer(&mut self, path: &LogicalPath) -> Result<Location, ResolveError> {
        self.repositories.resolve_tree(
            &mut self.tree,
            path,
            false,
            (&mut self.pointers, &mut self.chains),
        )
    }

    /// Resolves `path` as [`Resolver::resolve`] does, except that a mount
    /// at the end that cannot be read is not followed: `path` then names
    /// the mount's own record, so a person can see what to repair. A path
    /// beneath that mount reads through it, and is refused as ever.
    pub fn resolve_record(&mut self, path: &LogicalPath) -> Result<Location, ResolveError> {
        match self.resolve(path) {
            Err(error) if error.is_unread_mount(path) => self.resolve_pointer(path),
            resolved => resolved,
        }
    }

    /// What [`crate::walk::planned_code`] gives `file` in this snapshot.
    pub(crate) fn planned_code(
        &mut self,
        file: &str,
        is_pointer: bool,
    ) -> Result<Option<crate::walk::Planned>, GitError> {
        crate::walk::planned_code(&mut self.tree, file, is_pointer)
    }

    /// The deepest ancestor of `path` that resolves, for a `path` that names
    /// nothing. Any code but `path::not_found`, at an ancestor, is returned
    /// as it is.
    pub fn ancestor(&mut self, path: &LogicalPath) -> Result<Ancestor, ResolveError> {
        let segments: Vec<&str> = path.segments().collect();
        for depth in (0..segments.len()).rev() {
            let ancestor = path.prefix(depth);
            match self.resolve(&ancestor) {
                Ok(location) => {
                    return Ok(Ancestor {
                        location,
                        rest: segments[depth..]
                            .iter()
                            .map(|segment| (*segment).to_owned())
                            .collect(),
                        logical: ancestor,
                    });
                }
                Err(ResolveError::NotFound { .. }) => {}
                Err(error) => return Err(error),
            }
        }
        Err(ResolveError::not_found(path, LogicalPath::root()))
    }
}

/// Resolves paths in one commit: each directory is decoded once, and each
/// symlink followed once, however many paths pass through it.
#[derive(Debug)]
pub struct InCommit<'r> {
    repositories: &'r Repositories,
    tree: CommitTree<'r>,
    pointers: Pointers<'r>,
    pub(crate) chains: Chains<ObjectId>,
}

impl<'r> InCommit<'r> {
    /// This resolver, taking each blob in `plain` to hold no pointer
    /// without reading it, as [`Resolver::knowing`] does.
    #[must_use]
    pub fn knowing(mut self, plain: &'r BlobSet) -> Self {
        self.pointers = self.pointers.knowing(plain);
        self
    }

    /// This resolver, whose refusal of a path that names nothing names no
    /// entry near it, as [`Resolver::unranked`] does.
    #[must_use]
    pub fn unranked(mut self) -> Self {
        self.pointers.unranked = true;
        self
    }

    /// How many files this resolver has read to learn what they hold as a
    /// pointer.
    pub fn pointers_read(&self) -> usize {
        self.pointers.read
    }

    /// Each mount its resolutions crossed or tried since the last call.
    pub fn crossed(&mut self) -> Vec<crate::Crossing> {
        std::mem::take(&mut self.pointers.crossed)
    }

    /// Resolves `path` in the commit.
    pub fn resolve(&mut self, path: &LogicalPath) -> Result<Location, ResolveError> {
        self.repositories.resolve_tree(
            &mut self.tree,
            path,
            true,
            (&mut self.pointers, &mut self.chains),
        )
    }

    /// Resolves `path` as [`InCommit::resolve`] does, except that a mount
    /// at the end that cannot be read is not followed, as
    /// [`Resolver::resolve_record`] does in the working tree.
    pub fn resolve_record(&mut self, path: &LogicalPath) -> Result<Location, ResolveError> {
        match self.resolve(path) {
            Err(error) if error.is_unread_mount(path) => self.repositories.resolve_tree(
                &mut self.tree,
                path,
                false,
                (&mut self.pointers, &mut self.chains),
            ),
            resolved => resolved,
        }
    }

    /// The file at the `/`-separated `path` in `board`, a commit of this
    /// commit's repository or of one its mounts pin, whose blob is `blob`.
    pub fn read(
        &mut self,
        board: &Board,
        path: &str,
        blob: ObjectId,
    ) -> Result<Option<Contents>, GitError> {
        (self.repositories.repository(board)?.reader()).read(&board.source, path, blob)
    }
}

/// What one resolution carries across links and mounts.
pub(crate) struct Trail {
    /// The path being resolved, for errors.
    path: LogicalPath,
    pub(crate) pointers: Vec<Location>,
    /// Each board and path resolution restarted at.
    visited: HashSet<(Board, VecDeque<String>)>,
    /// The display path of the last link followed, and its target.
    pub(crate) link: Option<(LogicalPath, LogicalPath)>,
    /// Whether a pointer at the end is followed.
    follow_last: bool,
}

impl Trail {
    /// Records the last pointer followed as a link to `target`, named by
    /// its display path.
    fn followed_link(&mut self, target: LogicalPath) {
        self.link = Some((self.last_pointer(), target));
    }

    /// The display path of the last pointer followed, or the path being
    /// resolved if it has none.
    fn last_pointer(&self) -> LogicalPath {
        let at = self.pointers.split_last().and_then(|(pointer, before)| {
            Location {
                pointers: before.to_vec(),
                follow: None,
                ..pointer.clone()
            }
            .display_path()
        });
        at.unwrap_or_else(|| self.path.clone())
    }
}

/// The entry `segment` names in `entries`, those of `directory` alike to
/// it, or `None` when it names nothing. A record beside its directory of
/// children is the record when `last`, else the directory, unless it
/// shadows the directory.
fn pick<'e, T: Tree>(
    tree: &mut T,
    directory: &T::Directory,
    entries: &'e [RawEntry<T::Directory>],
    segment: String,
    last: bool,
    path: &LogicalPath,
    pointers: &mut Pointers,
) -> Result<Option<&'e RawEntry<T::Directory>>, ResolveError> {
    match tree.named(directory, entries, &segment, pointers)? {
        Named::Nothing => Ok(None),
        Named::One(entry) => Ok(Some(entry)),
        Named::RecordWithChildren { record, children } => {
            Ok(Some(if last { record } else { children }))
        }
        Named::Shadowed => Err(ResolveError::Shadowed {
            path: path.clone(),
            segment,
        }),
    }
}

/// `entry`, or, for a symlink at the physical path `link` and the place
/// `at`, what it stands for: a file entry for the file it leads to, or
/// itself, a file holding its text, when it leads to a directory. `path` is
/// the path resolved, and `reached` how many of its segments reach the
/// symlink.
fn through<T: Tree>(
    tree: &mut T,
    chains: &mut Chains<T::Directory>,
    at: Node,
    mut entry: RawEntry<T::Directory>,
    link: &[String],
    (path, reached): (&LogicalPath, usize),
) -> Result<(RawEntry<T::Directory>, Node), ResolveError> {
    let Some((end, target)) = chains.follow(tree, at)? else {
        return Ok((entry, at));
    };
    tree.followed_symlink();
    match end {
        End::File { blob, at, .. } => {
            entry.kind = Kind::File(blob);
            return Ok((entry, at));
        }
        End::Directory(_) => {}
        End::Refused(Code::RepoUnreadable) => {
            return Err(ResolveError::Unreadable { path: path.clone() });
        }
        End::Refused(code) => {
            return Err(ResolveError::Symlink {
                path: path.clone(),
                reached,
                link: link.join("/").into(),
                refused: Refused { code, target },
            });
        }
    }
    Ok((entry, at))
}

/// The pointer `entry`, at the physical path `physical`, holds, if it is a
/// file that can hold one ([`board_model::can_hold_pointer`]) whose record
/// is one. Its bytes are the file's at `at`: its own, or a symlink's
/// target's.
fn pointer<T: Tree>(
    tree: &mut T,
    (chains, at): (&Chains<T::Directory>, Node),
    (entry, physical): (&RawEntry<T::Directory>, String),
    path: &LogicalPath,
    pointers: &mut Pointers,
) -> Result<Option<Pointer>, ResolveError> {
    if !matches!(entry.kind, Kind::File(_)) || !board_model::can_hold_pointer(&physical) {
        return Ok(None);
    }
    let parsed = pointers.parse(entry, || chains.read(tree, at))?;
    parsed.map_err(|source| ResolveError::InvalidPointer {
        path: path.clone(),
        pointer: String::from_utf8_lossy(&entry.name).into_owned(),
        source,
    })
}

/// `path` missing where `remaining` of its segments were left after the one
/// that named nothing. Past a link's target, what remains is the end of
/// `path`, so the segments of `path` before those resolved.
fn not_found(path: &LogicalPath, remaining: usize) -> ResolveError {
    let resolved = path.segments().count().saturating_sub(remaining + 1);
    ResolveError::not_found(path, path.prefix(resolved))
}

/// The commit the ref `follow` names now in `mounted`, or
/// `mount::follow_missing` when it is missing, not a valid name, or not
/// peeled to a commit.
fn at_ref(mounted: &Repository, follow: &str) -> Result<ObjectId, Code> {
    let mut reference = mounted
        .git()
        .try_find_reference(follow)
        .ok()
        .flatten()
        .ok_or(Code::MountFollowMissing)?;
    let commit = reference
        .peel_to_commit()
        .map_err(|_| Code::MountFollowMissing)?;
    Ok(crate::git::model_id(&commit.id))
}
