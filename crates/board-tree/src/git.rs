//! The one module that reads git objects and references.

use std::collections::HashMap;
use std::error::Error;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use board_model::{Code, Fields, LogicalPath, MAX_RECORD_BYTES, ObjectId, Source};
use gix::object::tree::EntryKind;

use crate::lexical::lexical;
use crate::symlink::Refused;
use crate::tree::{Indexed, Kind, RawEntry, Tree};

mod excludes;
pub(crate) use excludes::Excludes;

/// The most threads a walk lists directories and hashes files on unless the
/// repository is set to another number. Measured on an M4 Max: listing a
/// 10,000-record board took 45 ms on one thread, 20 on three and 17 on
/// four; hashing a 10,000-record board of
/// 7 KB files took 398 ms on one thread, 150 ms on four and 125 ms on six,
/// while a board of 90-byte files took 83 ms on three threads, 110 ms on four
/// and 260 ms on eight, because opening small files contends in the kernel.
const MAX_THREADS: usize = 4;

/// The cores available, up to [`MAX_THREADS`], asked of the system once:
/// on Linux the question reads cgroup files.
fn default_threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(MAX_THREADS)
    })
}

/// What tells a repository apart from others (see [`Repository::identity`]).
#[derive(Clone, Debug)]
pub(crate) struct Identity {
    pub(crate) common: Option<PathBuf>,
    pub(crate) origin: Option<String>,
}

impl Identity {
    /// Whether both are one repository: they share a common git directory,
    /// or both have an `origin` and its stored form is the same.
    pub(crate) fn same(&self, other: &Self) -> bool {
        let common = self.common.is_some() && self.common == other.common;
        common || (self.origin.is_some() && self.origin == other.origin)
    }
}

/// The fetch URL of `git`'s `origin` remote, or why it has none, as git
/// says it.
pub(crate) fn remote_url(git: &gix::Repository) -> Result<String, String> {
    match git.try_find_remote("origin") {
        None => Err("error: No such remote 'origin'".to_owned()),
        Some(Err(error)) => Err(format!("error: {error}")),
        Some(Ok(remote)) => match remote.url(gix::remote::Direction::Fetch) {
            Some(url) => Ok(url.to_bstring().to_string()),
            None => Err("error: the remote origin has no url".to_owned()),
        },
    }
}

/// `url` with a relative local path read against `base`, the repository's
/// directory, as git reads it, so that two repositories whose `../upstream`
/// names different directories differ. A URL, an scp-like `host:path`, an
/// absolute path and a `~` path are kept as given.
fn absolute(base: &Path, url: &str) -> String {
    let scp = url
        .find(':')
        .is_some_and(|colon| !url[..colon].contains('/'));
    if url.contains("://") || scp || url.starts_with('~') || Path::new(url).is_absolute() {
        return url.to_owned();
    }
    lexical(&base.join(url)).to_string_lossy().into_owned()
}

/// A git repository opened for reading.
#[derive(Debug)]
pub struct Repository {
    path: PathBuf,
    git: gix::Repository,
    /// How many directories its working-tree views read from disk.
    listed: AtomicUsize,
    /// How many working-tree files it opened to hash or read.
    opened: AtomicUsize,
    /// What it read from the object database, shared by every `Repository`
    /// that [`Repositories`](crate::Repositories) lends for it.
    reads: Arc<ObjectReads>,
    /// The ignore rules of the working tree, built once for each state of
    /// git's index and shared as `reads` is.
    excludes: Arc<Excludes>,
    /// How many threads a walk lists directories and hashes files on.
    threads: AtomicUsize,
}

/// What a repository read from its object database. Work-count tests
/// assert it.
#[derive(Debug, Default)]
pub(crate) struct ObjectReads {
    trees: AtomicUsize,
    sizes: AtomicUsize,
}

/// Which entries of a tree get their size from the object database.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Sizes {
    /// Every file and symlink, as a walk reports them.
    All,
    /// Symlinks only: resolution needs a symlink's size to tell whether to
    /// read its text, and no file's.
    Symlinks,
}

/// A commit's tree, read from the object database. Each directory is
/// decoded once however often it is listed.
#[derive(Debug)]
pub(crate) struct CommitTree<'r> {
    repository: &'r Repository,
    commit: ObjectId,
    root: ObjectId,
    listed: HashMap<ObjectId, Indexed<ObjectId>>,
    sizes: Sizes,
}

impl Repository {
    pub(crate) fn open(path: &Path) -> Result<Self, GitError> {
        let unreadable = |source: Box<dyn Error + Send + Sync>| GitError::Unreadable {
            repository: path.to_path_buf(),
            source,
        };
        let git = gix::open(path).map_err(|error| unreadable(Box::new(error)))?;
        let path = git
            .workdir()
            .unwrap_or_else(|| git.git_dir())
            .canonicalize()
            .map_err(|error| unreadable(Box::new(error)))?;
        Ok(Self::lent(path, git, Arc::default(), Arc::default()))
    }

    /// The repository at the canonical `path` that `git` has open.
    pub(crate) fn lent(
        path: PathBuf,
        git: gix::Repository,
        reads: Arc<ObjectReads>,
        excludes: Arc<Excludes>,
    ) -> Self {
        Self {
            path,
            git,
            listed: AtomicUsize::new(0),
            opened: AtomicUsize::new(0),
            reads,
            excludes,
            threads: AtomicUsize::new(default_threads()),
        }
    }

    /// How many threads a walk of the working tree lists directories and
    /// hashes files on: the cores available, up to four, unless
    /// [`Repository::set_threads`] said otherwise.
    pub(crate) fn threads(&self) -> usize {
        self.threads.load(Ordering::Relaxed)
    }

    /// Makes each walk of the working tree list and hash on `threads`
    /// threads. Determinism tests walk with one thread and with several.
    pub fn set_threads(&self, threads: NonZeroUsize) {
        self.threads.store(threads.get(), Ordering::Relaxed);
    }

    /// The repository's canonical working directory, or its git directory
    /// when it has none.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where `file`, a working-tree path, lands on disk: its deepest
    /// ancestor that exists, as the file system spells it, then the rest as
    /// given. On a case-insensitive file system another spelling of an
    /// existing directory lands in it, and this names that directory. A
    /// path whose ancestor resolves outside the repository is kept as given.
    pub fn landing(&self, file: &str) -> String {
        let mut existing = self.path.join(file);
        let mut rest = Vec::new();
        while existing.starts_with(&self.path) {
            if let Ok(canonical) = existing.canonicalize() {
                let Ok(inside) = canonical.strip_prefix(&self.path) else {
                    break;
                };
                let inside = inside
                    .iter()
                    .map(|part| part.to_string_lossy().into_owned());
                return inside
                    .chain(rest.into_iter().rev())
                    .collect::<Vec<_>>()
                    .join("/");
            }
            let Some(name) = existing.file_name() else {
                break;
            };
            rest.push(name.to_string_lossy().into_owned());
            existing.pop();
        }
        file.to_owned()
    }

    pub(crate) fn git(&self) -> &gix::Repository {
        &self.git
    }

    /// How many files git's index tracks: the entry count in the 12-byte
    /// header of the index git uses for this working tree, which for a
    /// linked worktree lies in its own git directory. An index that is
    /// missing or whose header does not read counts 0. A run asks only when
    /// it found Board's index busy, to choose how long to wait for it, or
    /// held no facts, to note a build from nothing (docs/architecture/index.md).
    pub fn tracked_files(&self) -> u32 {
        let mut header = [0_u8; 12];
        let read = std::fs::File::open(self.git.index_path())
            .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut header));
        match (read, header) {
            (Ok(()), [b'D', b'I', b'R', b'C', _, _, _, _, a, b, c, d]) => {
                u32::from_be_bytes([a, b, c, d])
            }
            _ => 0,
        }
    }

    /// The git directory this repository keeps its objects and branches
    /// in, which its linked worktrees and any folder whose `.git` file
    /// names it share.
    pub fn common_dir(&self) -> &Path {
        self.git.common_dir()
    }

    /// What tells this repository apart from others: its canonical common
    /// git directory, which its linked worktrees share, and the stored form
    /// of its `origin`, which its clones share.
    pub(crate) fn identity(&self) -> Identity {
        Identity {
            common: self.git.common_dir().canonicalize().ok(),
            origin: (remote_url(&self.git).ok())
                .map(|url| board_model::shown_remote(&absolute(&self.path, &url))),
        }
    }

    /// The stored form of this repository's `origin`, as its identity
    /// holds it, with a relative URL made absolute, or none when it has no
    /// origin git can read.
    pub fn remote(&self) -> Option<String> {
        self.identity().origin
    }

    /// How many directories this repository's working-tree views have read
    /// from disk. Work-count tests assert it.
    pub fn directories_listed(&self) -> usize {
        self.listed.load(Ordering::Relaxed)
    }

    /// The count of directories read from disk, for a listing to add to.
    pub(crate) fn listings(&self) -> &AtomicUsize {
        &self.listed
    }

    /// How many working-tree files this repository opened to hash or read.
    /// Work-count tests assert it.
    pub fn files_opened(&self) -> usize {
        self.opened.load(Ordering::Relaxed)
    }

    /// The counts of what was read from the object database, for each
    /// `Repository` lent for this one to add to.
    pub(crate) fn reads(&self) -> Arc<ObjectReads> {
        Arc::clone(&self.reads)
    }

    /// The ignore rules of the working tree that this repository and every
    /// other `Repository` lent for it share.
    pub(crate) fn excludes_kept(&self) -> Arc<Excludes> {
        Arc::clone(&self.excludes)
    }

    /// How many trees this repository decoded from the object database,
    /// through this `Repository` or any other lent for it. Work-count tests
    /// assert it.
    pub fn trees_decoded(&self) -> usize {
        self.reads.trees.load(Ordering::Relaxed)
    }

    /// How many blob sizes this repository read from the object database,
    /// counted as [`Repository::trees_decoded`] is.
    pub fn sizes_read(&self) -> usize {
        self.reads.sizes.load(Ordering::Relaxed)
    }

    /// Counts one working-tree file opened.
    pub(crate) fn opened_one(&self) {
        self.opened_many(1);
    }

    /// Counts `count` working-tree files opened.
    pub(crate) fn opened_many(&self, count: usize) {
        self.opened.fetch_add(count, Ordering::Relaxed);
    }

    /// The commit `HEAD` names, or `None` before the first commit.
    pub fn head(&self) -> Result<Option<ObjectId>, GitError> {
        let unreadable = |source: Box<dyn Error + Send + Sync>| GitError::Unreadable {
            repository: self.path.clone(),
            source,
        };
        let mut head = self.git.head().map_err(|error| unreadable(error.into()))?;
        if head.is_unborn() {
            return Ok(None);
        }
        let id = head
            .try_peel_to_id()
            .map_err(|error| unreadable(error.into()))?;
        Ok(id.map(|id| model_id(&id)))
    }

    /// The tree of `commit`.
    pub(crate) fn commit_tree(&self, commit: ObjectId) -> Result<CommitTree<'_>, GitError> {
        let found = self
            .git
            .find_commit(self.gix_id(commit)?)
            .map_err(|error| self.missing(commit, error))?;
        let tree = found
            .tree_id()
            .map_err(|error| self.missing(commit, error))?;
        Ok(CommitTree {
            repository: self,
            commit,
            root: model_id(&tree),
            listed: HashMap::new(),
            sizes: Sizes::All,
        })
    }

    /// The tree of `commit` as `decoded`, which a tree of the same commit of
    /// this repository decoded, so nothing is looked up again.
    pub(crate) fn resume(&self, commit: ObjectId, decoded: Decoded) -> CommitTree<'_> {
        let Decoded {
            root,
            listed,
            sizes,
        } = decoded;
        CommitTree {
            repository: self,
            commit,
            root,
            listed,
            sizes,
        }
    }

    /// The entries of `tree`, in git's order.
    fn list_tree(&self, tree: ObjectId, sizes: Sizes) -> Result<Vec<RawEntry<ObjectId>>, GitError> {
        Ok(self
            .tree_entries(tree, sizes)?
            .into_iter()
            .map(|(entry, _, _)| entry)
            .collect())
    }

    /// The entries of `tree`, in git's order, each with git's mode and the
    /// object it names, and the size `sizes` asks for.
    pub(crate) fn tree_entries(
        &self,
        tree: ObjectId,
        sizes: Sizes,
    ) -> Result<Vec<(RawEntry<ObjectId>, u32, ObjectId)>, GitError> {
        let found = self
            .git
            .find_tree(self.gix_id(tree)?)
            .map_err(|error| self.missing(tree, error))?;
        let decoded = found.decode().map_err(|error| self.missing(tree, error))?;
        self.reads.trees.fetch_add(1, Ordering::Relaxed);
        Ok(decoded
            .entries
            .iter()
            .map(|entry| {
                let id = model_id(entry.oid);
                let wanted = matches!(
                    (entry.mode.kind(), sizes),
                    (EntryKind::Link, _)
                        | (EntryKind::Blob | EntryKind::BlobExecutable, Sizes::All)
                );
                let size = wanted
                    .then(|| {
                        self.reads.sizes.fetch_add(1, Ordering::Relaxed);
                        self.git
                            .find_header(entry.oid)
                            .ok()
                            .map(|header| header.size())
                    })
                    .flatten();
                let raw = RawEntry {
                    name: entry.filename.to_vec(),
                    kind: match entry.mode.kind() {
                        EntryKind::Tree => Kind::Directory(id),
                        EntryKind::Blob | EntryKind::BlobExecutable => Kind::File(id),
                        EntryKind::Link => Kind::Symlink(id),
                        EntryKind::Commit => Kind::Submodule,
                    },
                    stat: None,
                    size,
                };
                (raw, u32::from(entry.mode.value()), id)
            })
            .collect())
    }

    /// Resolves `rel_path` (empty for root, or `/`-separated segments) inside
    /// `commit`'s tree, without following any git symlink. Returns `Ok(None)`
    /// when any segment is missing or an intermediate segment is not a tree,
    /// and `Ok(Some(TreeEntryKind::Symlink))` if any segment on the path is a
    /// git symlink.
    pub fn commit_subtree(
        &self,
        commit: ObjectId,
        rel_path: &str,
    ) -> Result<Option<TreeEntryKind>, GitError> {
        let found = self
            .git
            .find_commit(self.gix_id(commit)?)
            .map_err(|error| self.missing(commit, error))?;
        let root = model_id(
            &found
                .tree_id()
                .map_err(|error| self.missing(commit, error))?,
        );
        if rel_path.is_empty() {
            return Ok(Some(TreeEntryKind::Directory(root)));
        }
        let mut current = root;
        let mut segments = rel_path.split('/').peekable();
        while let Some(segment) = segments.next() {
            let tree = self
                .git
                .find_tree(self.gix_id(current)?)
                .map_err(|error| self.missing(current, error))?;
            let decoded = tree
                .decode()
                .map_err(|error| self.missing(current, error))?;
            self.reads.trees.fetch_add(1, Ordering::Relaxed);
            let Some(entry) = decoded
                .entries
                .iter()
                .find(|entry| entry.filename == segment.as_bytes())
            else {
                return Ok(None);
            };
            let id = model_id(entry.oid);
            let kind = match entry.mode.kind() {
                EntryKind::Tree => TreeEntryKind::Directory(id),
                EntryKind::Blob | EntryKind::BlobExecutable => TreeEntryKind::File(id),
                EntryKind::Link => return Ok(Some(TreeEntryKind::Symlink)),
                EntryKind::Commit => TreeEntryKind::Other,
            };
            if segments.peek().is_none() {
                return Ok(Some(kind));
            }
            let TreeEntryKind::Directory(next) = kind else {
                return Ok(None);
            };
            current = next;
        }
        Ok(Some(TreeEntryKind::Directory(current)))
    }

    /// Lists immediate entries of git tree `tree` directly from the object
    /// database, preserving git symlink entries so callers can refuse them.
    pub fn list_git_tree(&self, tree: ObjectId) -> Result<Vec<TreeEntry>, GitError> {
        let found = self
            .git
            .find_tree(self.gix_id(tree)?)
            .map_err(|error| self.missing(tree, error))?;
        let decoded = found.decode().map_err(|error| self.missing(tree, error))?;
        self.reads.trees.fetch_add(1, Ordering::Relaxed);
        let mut entries = Vec::with_capacity(decoded.entries.len());
        for entry in decoded.entries {
            let id = model_id(entry.oid);
            let kind = match entry.mode.kind() {
                EntryKind::Tree => TreeEntryKind::Directory(id),
                EntryKind::Blob | EntryKind::BlobExecutable => TreeEntryKind::File(id),
                EntryKind::Link => TreeEntryKind::Symlink,
                EntryKind::Commit => TreeEntryKind::Other,
            };
            let name = match std::str::from_utf8(entry.filename) {
                Ok(name) => name.to_owned(),
                Err(_) if matches!(kind, TreeEntryKind::Symlink | TreeEntryKind::Directory(_)) => {
                    String::from_utf8_lossy(entry.filename).into_owned()
                }
                Err(_) => continue,
            };
            entries.push(TreeEntry { name, kind });
        }
        Ok(entries)
    }

    /// The bytes of blob `id`, or `None` when it holds more than `max_bytes`
    /// (capped at [`MAX_RECORD_BYTES`]); the size is checked before loading.
    pub fn read_git_blob(
        &self,
        id: ObjectId,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, GitError> {
        let limit = max_bytes.min(MAX_RECORD_BYTES) as u64;
        let gix_id = self.gix_id(id)?;
        let header = self
            .git
            .find_header(gix_id)
            .map_err(|error| self.missing(id, error))?;
        if header.size() > limit {
            return Ok(None);
        }
        let blob = self
            .git
            .find_blob(gix_id)
            .map_err(|error| self.missing(id, error))?;
        Ok(Some(blob.data.clone()))
    }

    /// The bytes of blob `id`, or `None` when it holds more than
    /// [`MAX_RECORD_BYTES`]; the size is checked before the blob is loaded.
    pub(crate) fn read_blob(&self, id: ObjectId) -> Result<Option<Vec<u8>>, GitError> {
        self.read_git_blob(id, MAX_RECORD_BYTES)
    }

    pub(crate) fn gix_id(&self, id: ObjectId) -> Result<gix::ObjectId, GitError> {
        gix::ObjectId::try_from(id.as_bytes()).map_err(|error| self.missing(id, error))
    }

    pub(crate) fn missing(
        &self,
        id: ObjectId,
        source: impl Into<Box<dyn Error + Send + Sync>>,
    ) -> GitError {
        GitError::Object {
            repository: self.path.clone(),
            id,
            source: source.into(),
        }
    }
}

impl CommitTree<'_> {
    /// This tree, giving the entries it lists the sizes `sizes` asks for.
    pub(crate) fn sizing(mut self, sizes: Sizes) -> Self {
        self.sizes = sizes;
        self
    }

    /// What this tree has decoded, for [`Repository::resume`] to go on from
    /// in another `Repository` lent for the same one.
    pub(crate) fn decoded(self) -> Decoded {
        Decoded {
            root: self.root,
            listed: self.listed,
            sizes: self.sizes,
        }
    }
}

/// A commit's root tree and the directories a [`CommitTree`] decoded.
#[derive(Debug)]
pub(crate) struct Decoded {
    root: ObjectId,
    listed: HashMap<ObjectId, Indexed<ObjectId>>,
    sizes: Sizes,
}

impl Tree for CommitTree<'_> {
    type Directory = ObjectId;

    fn repository(&self) -> &Path {
        self.repository.path()
    }

    fn source(&self) -> Source {
        Source::Commit(self.commit)
    }

    fn root(&self) -> ObjectId {
        self.root
    }

    fn list(&mut self, directory: &ObjectId) -> Result<Rc<[RawEntry<ObjectId>]>, GitError> {
        if let Some(listed) = self.listed.get(directory) {
            return Ok(Rc::clone(&listed.entries));
        }
        let listed: Rc<[_]> = self.repository.list_tree(*directory, self.sizes)?.into();
        self.listed
            .insert(*directory, Indexed::new(Rc::clone(&listed)));
        Ok(listed)
    }

    fn alike(
        &mut self,
        directory: &ObjectId,
        name: &[u8],
        segment: Option<&str>,
    ) -> Result<Vec<RawEntry<ObjectId>>, GitError> {
        self.list(directory)?;
        Ok(self.listed[directory].alike(name, segment))
    }

    fn read(
        &mut self,
        _directory: &ObjectId,
        entry: &RawEntry<ObjectId>,
    ) -> Result<Option<Vec<u8>>, GitError> {
        match entry.kind {
            Kind::File(id) | Kind::Symlink(id) => self.repository.read_blob(id),
            _ => Ok(None),
        }
    }
}

pub(crate) fn model_id(id: &gix::oid) -> ObjectId {
    let bytes = id.as_bytes();
    match <[u8; 32]>::try_from(bytes) {
        Ok(sha256) => ObjectId::Sha256(sha256),
        Err(_) => ObjectId::Sha1(
            <[u8; 20]>::try_from(bytes)
                .expect("a git object id that is not SHA-256 is SHA-1's 20 bytes"),
        ),
    }
}

/// One entry decoded directly from a git tree object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub name: String,
    pub kind: TreeEntryKind,
}

/// What a git tree entry points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeEntryKind {
    Directory(ObjectId),
    File(ObjectId),
    Symlink,
    Other,
}

/// A file's bytes and the blob they make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contents {
    pub blob: ObjectId,
    pub bytes: Vec<u8>,
}

/// The contents `read` found, taking those of a file that changed since it
/// was walked as they are now.
pub fn latest(read: Result<Option<Contents>, GitError>) -> Result<Option<Contents>, GitError> {
    match read {
        Err(GitError::Changed { contents, .. }) => Ok(Some(contents)),
        read => read,
    }
}

/// A repository or object that could not be read.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("{repository:?} cannot be opened as a git repository")]
    Unreadable {
        repository: PathBuf,
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("{repository:?} has no working tree")]
    NoWorkingTree { repository: PathBuf },
    #[error("{path:?} cannot be read")]
    File {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path:?} changed while it was read; run the command again")]
    Changed { path: PathBuf, contents: Contents },
    /// The working-tree symlink at `path` in the repository leads to no
    /// file.
    #[error("/{} is {refused}", path.display())]
    Symlink { path: PathBuf, refused: Refused },
    #[error("object {id} in {repository:?} cannot be read")]
    Object {
        repository: PathBuf,
        id: ObjectId,
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("{id} names no commit in {repository:?}")]
    NoCommit { repository: PathBuf, id: ObjectId },
}

impl GitError {
    pub fn code(&self) -> Code {
        match self {
            Self::Unreadable { .. }
            | Self::NoWorkingTree { .. }
            | Self::File { .. }
            | Self::Changed { .. }
            | Self::Object { .. } => Code::RepoUnreadable,
            Self::NoCommit { .. } => Code::CommitNotFound,
            Self::Symlink { refused, .. } => refused.code,
        }
    }

    /// A symlink's board path and text, which its hint names.
    pub fn fields(&self) -> Fields {
        match self {
            Self::Symlink { path, refused } => Fields {
                path: LogicalPath::root().join(&path.to_string_lossy()).ok(),
                target: Some(refused.target.clone()),
                ..Fields::default()
            },
            _ => Fields::default(),
        }
    }
}

#[cfg(test)]
mod tests;
