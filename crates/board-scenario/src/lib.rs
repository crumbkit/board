//! The scenario builder: real git repositories in temporary directories,
//! written with gix so that no test runs `git`. Test support only: every
//! crate uses it as a dev-dependency, and a broken fixture fails the test.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::missing_panics_doc,
    reason = "test support: a fixture that cannot be built fails the test"
)]

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use board_model::ObjectId;
use gix::bstr::BStr;
use gix::object::tree::EntryKind;
use tempfile::TempDir;

pub mod credentials;
pub mod generated;
pub mod seed;

#[cfg(test)]
mod tests;

/// What a scenario puts at one path of a commit's tree.
#[derive(Clone, Copy, Debug)]
pub enum Item<'a> {
    /// A file last modified an hour ago, so that the index's racy-clean
    /// rule (docs/architecture/index.md) trusts its metadata.
    File(&'a str),
    /// A file modified just now, as an editor leaves it.
    Fresh(&'a str),
    /// A file whose modification time is an hour ahead, so it is newer than
    /// any refresh that has begun, however slow.
    Ahead(&'a str),
    /// A file last modified at the given time, so files can share one time
    /// or be ordered by it.
    Dated(&'a str, SystemTime),
    /// A file holding any bytes, UTF-8 or not.
    Bytes(&'a [u8]),
    Symlink(&'a str),
    /// A symlink whose text is any bytes, UTF-8 or not.
    LinkBytes(&'a [u8]),
    /// A submodule pinned to an arbitrary commit id.
    Submodule,
    /// A top-level directory whose tree object is absent from the repository.
    MissingTree,
    /// A top-level file whose blob object is absent from the repository.
    MissingBlob,
    /// A top-level directory whose tree is empty, which git's own commands
    /// never commit.
    EmptyTree,
    /// Text added to the end of the file at the path, such as a section of
    /// `.git/config`.
    Appended(&'a str),
    /// Nothing: the file or directory at the path is deleted; working tree
    /// only.
    Deleted,
    /// A file the walk's user cannot read (mode 000); working tree only.
    Unreadable(&'a str),
    /// A directory, made if absent, that the walk's user cannot list (mode
    /// 000); working tree only. The scenario unlocks it when dropped, so its
    /// temporary directory can be removed.
    Locked,
    /// A directory, made if absent, that the walk's user can pass through
    /// but not list (mode 111); working tree only. Unlocked like `Locked`.
    Searchable,
    /// A directory, made if absent, that can be listed and passed through
    /// but not written (mode 555); working tree only. Unlocked like `Locked`.
    ReadOnly,
    /// A file anyone may run (mode 755), such as a fixture plugin.
    Executable(&'a str),
    /// A FIFO, whose opener waits until another process opens its other
    /// end; working tree only.
    Fifo,
}

/// One repository in its own temporary directory.
#[derive(Debug)]
pub struct Scenario {
    _directory: TempDir,
    git: gix::Repository,
    locked: RefCell<Vec<PathBuf>>,
}

impl Drop for Scenario {
    fn drop(&mut self) {
        // An inner directory locked before its parent is unlocked after it.
        for path in self.locked.take().into_iter().rev() {
            // A directory deleted since it was locked has nothing to unlock.
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
        }
    }
}

impl Default for Scenario {
    fn default() -> Self {
        Self::new()
    }
}

impl Scenario {
    pub fn new() -> Self {
        Self::init(tempfile::tempdir().unwrap())
    }

    /// A repository whose `.board/board.json` holds the bare config.
    pub fn board() -> Self {
        let board = Self::new();
        board.write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1"}"#),
        );
        board
    }

    /// A repository in a directory inside `parent`'s working tree.
    pub fn within(parent: &Self) -> Self {
        Self::init(tempfile::tempdir_in(parent.workdir()).unwrap())
    }

    fn init(directory: TempDir) -> Self {
        let git = gix::init(directory.path()).unwrap();
        Self {
            _directory: directory,
            git,
            locked: RefCell::default(),
        }
    }

    /// The working directory, as a mount's `repo` names it.
    pub fn path(&self) -> String {
        self.git.workdir().unwrap().to_str().unwrap().to_owned()
    }

    /// The working directory.
    pub fn workdir(&self) -> &Path {
        self.git.workdir().unwrap()
    }

    /// Runs `during` while a writer waits to open the FIFO at the
    /// `/`-separated `path` and close it at once, so code that opens the FIFO
    /// to read it reads an empty file instead of waiting forever.
    #[expect(
        clippy::disallowed_methods,
        reason = "the scenario builder is the one writer of test files, and opens a FIFO's write end"
    )]
    pub fn feeding<T>(&self, path: &str, during: impl FnOnce() -> T) -> T {
        let path = self.git.workdir().unwrap().join(path);
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| fs::File::options().write(true).open(&path).map(drop));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(during));
            // Opening both ends does not wait on Linux or macOS, and lets a
            // writer that no reader met finish.
            let both = fs::File::options().read(true).write(true).open(&path);
            writer.join().unwrap().unwrap();
            drop(both);
            result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    }

    /// Writes `item` at the `/`-separated `path` in the working tree, creating
    /// its directories. Every file but a fresh one is dated an hour ago. A submodule is written as a nested repository: a
    /// directory holding a `.git` file.
    #[expect(
        clippy::disallowed_methods,
        reason = "the scenario builder is the one writer of test files, and runs mkfifo, which std cannot do safely"
    )]
    pub fn write(&self, path: &str, item: Item<'_>) -> &Self {
        let path = self.git.workdir().unwrap().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let modified = |path: &Path, time: SystemTime| {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        let backdate = |path: &Path| modified(path, SystemTime::now() - Duration::from_hours(1));
        match item {
            Item::Fresh(text) => fs::write(path, text).unwrap(),
            Item::Ahead(text) => {
                fs::write(&path, text).unwrap();
                modified(&path, SystemTime::now() + Duration::from_hours(1));
            }
            Item::Dated(text, time) => {
                fs::write(&path, text).unwrap();
                modified(&path, time);
            }
            Item::File(text) => {
                fs::write(&path, text).unwrap();
                backdate(&path);
            }
            Item::Bytes(bytes) => {
                fs::write(&path, bytes).unwrap();
                backdate(&path);
            }
            Item::Symlink(target) => std::os::unix::fs::symlink(target, path).unwrap(),
            Item::LinkBytes(text) => {
                use std::os::unix::ffi::OsStrExt;
                std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(text), path).unwrap();
            }
            Item::Deleted if path.is_dir() => fs::remove_dir_all(path).unwrap(),
            Item::Deleted => fs::remove_file(path).unwrap(),
            Item::Appended(text) => {
                use std::io::Write;
                fs::File::options()
                    .append(true)
                    .create(true)
                    .open(&path)
                    .unwrap()
                    .write_all(text.as_bytes())
                    .unwrap();
            }
            Item::Submodule => {
                fs::create_dir_all(&path).unwrap();
                fs::write(path.join(".git"), "gitdir: elsewhere").unwrap();
            }
            Item::Unreadable(text) => {
                fs::write(&path, text).unwrap();
                backdate(&path);
                fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
            }
            Item::Locked | Item::Searchable | Item::ReadOnly => {
                let mode = match item {
                    Item::Locked => 0o000,
                    Item::Searchable => 0o111,
                    _ => 0o555,
                };
                fs::create_dir_all(&path).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
                self.locked.borrow_mut().push(path);
            }
            Item::Executable(text) => {
                fs::write(&path, text).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            Item::Fifo => {
                let made = std::process::Command::new("mkfifo").arg(&path).status();
                assert!(made.unwrap().success(), "mkfifo {}", path.display());
            }
            Item::MissingTree | Item::MissingBlob | Item::EmptyTree => {
                panic!("a working tree cannot hold a missing object or an empty tree")
            }
        }
        self
    }

    /// Dates every directory of the working tree, outside `.git`, an hour
    /// ago, as directories nothing has changed in for a while are, so that
    /// a walk can trust what it listed in them.
    pub fn settle_directories(&self) -> &Self {
        let hour_ago = SystemTime::now() - Duration::from_hours(1);
        let mut pending = vec![self.workdir().to_path_buf()];
        while let Some(directory) = pending.pop() {
            for item in fs::read_dir(&directory).unwrap() {
                let item = item.unwrap();
                if item.file_type().unwrap().is_dir() && item.file_name() != ".git" {
                    pending.push(item.path());
                }
            }
            fs::File::open(&directory)
                .unwrap()
                .set_modified(hour_ago)
                .unwrap();
        }
        self
    }

    /// Gives the repository a git identity, so that a put can commit.
    pub fn identified(&self) -> &Self {
        self.write(
            ".git/config",
            Item::Appended("[user]\n\tname = Board Test\n\temail = board@example.com\n"),
        )
    }

    /// Lets `git push` move the branch this working tree has checked out,
    /// so the repository can stand in for a bare remote.
    pub fn accepting_pushes(&self) -> &Self {
        self.write(
            ".git/config",
            Item::Appended("[receive]\n\tdenyCurrentBranch = ignore\n"),
        )
    }

    /// A clone of `remote`, as `git clone` makes one: its objects copied,
    /// `main` and `origin/main` at `remote`'s HEAD, which `main` follows,
    /// and HEAD's files written and tracked. `remote` must have a commit.
    pub fn clone_of(remote: &Self) -> Self {
        let clone = Self::new();
        let head = remote.head().unwrap();
        let objects = remote.workdir().join(".git/objects");
        for shard in fs::read_dir(&objects).unwrap().map(|entry| entry.unwrap()) {
            if !shard.file_type().unwrap().is_dir() || shard.file_name().len() != 2 {
                continue;
            }
            for object in fs::read_dir(shard.path())
                .unwrap()
                .map(|entry| entry.unwrap())
            {
                let at = format!(
                    ".git/objects/{}/{}",
                    shard.file_name().to_str().unwrap(),
                    object.file_name().to_str().unwrap()
                );
                clone.write(&at, Item::Bytes(&fs::read(object.path()).unwrap()));
            }
        }
        let config = format!(
            "[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
             [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n",
            remote.path()
        );
        clone
            .write(".git/config", Item::Appended(&config))
            .write(
                ".git/refs/heads/main",
                Item::File(&format!("{}\n", head.id)),
            )
            .write(
                ".git/refs/remotes/origin/main",
                Item::File(&format!("{}\n", head.id)),
            );
        for (path, bytes) in &head.files {
            clone.write(path, Item::Bytes(bytes));
        }
        clone.track(head.id);
        for path in clone.executables() {
            let mode = fs::Permissions::from_mode(0o755);
            fs::set_permissions(clone.workdir().join(path), mode).unwrap();
        }
        clone
    }

    /// Points `origin` at a path that holds no repository.
    pub fn unreachable_origin(&self) -> &Self {
        let config = self.workdir().join(".git/config");
        let text = fs::read_to_string(&config).unwrap();
        let (before, after) = text.split_once("\turl = ").unwrap();
        let (_, after) = after.split_once('\n').unwrap();
        let text = format!("{before}\turl = /nowhere/at/all\n{after}");
        self.write(".git/config", Item::File(&text))
    }

    /// Points `origin` at the same remote over ssh, through a stand-in for
    /// ssh that waits `delay` seconds before it runs git there, so a fetch
    /// can be made to stall as a hung remote does.
    pub fn delayed_origin(&self, delay: u32) -> &Self {
        let config = self.workdir().join(".git/config");
        let text = fs::read_to_string(&config).unwrap();
        let (before, after) = text.split_once("\turl = ").unwrap();
        let (url, after) = after.split_once('\n').unwrap();
        let ssh = self.workdir().join(".git/delayed-ssh");
        let text = format!(
            "{before}\turl = ssh://board.invalid{url}\n{after}\
             [core]\n\tsshCommand = {}\n[ssh]\n\tvariant = simple\n",
            ssh.display()
        );
        let script =
            format!("#!/bin/sh\nsleep {delay}\nfor last; do :; done\nexec sh -c \"$last\"\n");
        self.write(".git/delayed-ssh", Item::Executable(&script))
            .write(".git/config", Item::File(&text))
    }

    /// Makes the index hold the tree of `commit`, so its files are tracked.
    pub fn track(&self, commit: ObjectId) -> &Self {
        let commit = gix::ObjectId::try_from(commit.as_bytes()).unwrap();
        let tree = self.git.find_commit(commit).unwrap().tree_id().unwrap();
        let mut index = self.git.index_from_tree(&tree).unwrap();
        index.write(gix::index::write::Options::default()).unwrap();
        self
    }

    /// The id of a blob holding `text`.
    pub fn blob(&self, text: &str) -> ObjectId {
        self.blob_of(text.as_bytes())
    }

    /// The id of a blob holding `bytes`.
    pub fn blob_of(&self, bytes: &[u8]) -> ObjectId {
        model(self.git.write_blob(bytes).unwrap().detach())
    }

    /// The bytes of the blob `id` in the object store, or `None` when the
    /// store does not hold it.
    pub fn stored(&self, id: ObjectId) -> Option<Vec<u8>> {
        let id = gix::ObjectId::try_from(id.as_bytes()).unwrap();
        let blob = self.git.find_blob(id).ok()?;
        Some(blob.data.clone())
    }

    /// Commits a tree of text files at `/`-separated paths.
    pub fn commit(&self, files: &[(&str, &str)]) -> ObjectId {
        let items: Vec<(&[u8], Item<'_>)> = files
            .iter()
            .map(|(path, text)| (path.as_bytes(), Item::File(text)))
            .collect();
        self.commit_items(&items)
    }

    /// Commits a tree holding each item at its path, which may be any bytes.
    pub fn commit_items(&self, items: &[(&[u8], Item<'_>)]) -> ObjectId {
        let tree = self.tree_of(items);
        let signature = gix::actor::SignatureRef {
            name: "scenario".into(),
            email: "scenario@example.com".into(),
            time: "0 +0000",
        };
        let parents: Vec<gix::ObjectId> = self
            .git
            .head_id()
            .ok()
            .map(gix::Id::detach)
            .into_iter()
            .collect();
        let commit = self
            .git
            .commit_as(signature, signature, "HEAD", "scenario", tree, parents)
            .unwrap();
        model(commit.detach())
    }

    /// Commits a tree of text files at `/`-separated paths with `parents`,
    /// the committer time `time` in seconds since the epoch and `message`,
    /// and moves HEAD's branch to it, whatever it held before. A history
    /// test gives each commit its own time, so the order of a walk is fixed.
    pub fn commit_at(
        &self,
        files: &[(&str, &str)],
        parents: &[ObjectId],
        time: i64,
        message: &str,
    ) -> ObjectId {
        let items: Vec<(&[u8], Item<'_>)> = files
            .iter()
            .map(|(path, text)| (path.as_bytes(), Item::File(text)))
            .collect();
        self.commit_items_at(&items, parents, time, message)
    }

    /// [`Scenario::commit_at`] of a tree holding each item at its path, such
    /// as a symlink.
    pub fn commit_items_at(
        &self,
        items: &[(&[u8], Item<'_>)],
        parents: &[ObjectId],
        time: i64,
        message: &str,
    ) -> ObjectId {
        let signature = gix::actor::Signature {
            name: "scenario".into(),
            email: "scenario@example.com".into(),
            time: gix::date::Time::new(time, 0),
        };
        let commit = gix::objs::Commit {
            tree: self.tree_of(items),
            parents: parents
                .iter()
                .map(|parent| gix::ObjectId::try_from(parent.as_bytes()).unwrap())
                .collect(),
            author: signature.clone(),
            committer: signature.clone(),
            encoding: None,
            message: message.into(),
            extra_headers: Vec::new(),
        };
        let id = self.git.write_object(&commit).unwrap().detach();
        let edit = gix::refs::transaction::RefEdit {
            change: gix::refs::transaction::Change::Update {
                log: gix::refs::transaction::LogChange::default(),
                expected: gix::refs::transaction::PreviousValue::Any,
                new: gix::refs::Target::Object(id),
            },
            name: "HEAD".try_into().unwrap(),
            deref: true,
        };
        // The reflog entry names the scenario's signature, as the commit does,
        // so moving HEAD needs no git identity on the machine.
        let mut time = gix::date::parse::TimeBuf::default();
        self.git
            .edit_references_as([edit], Some(signature.to_ref(&mut time)))
            .unwrap();
        model(id)
    }

    /// The tree holding each item at its path, written to the object store.
    fn tree_of(&self, items: &[(&[u8], Item<'_>)]) -> gix::ObjectId {
        let empty = gix::ObjectId::empty_tree(self.git.object_hash());
        let mut editor = self.git.edit_tree(empty).unwrap();
        for (path, item) in items {
            let (kind, id) = match item {
                Item::File(text) | Item::Fresh(text) | Item::Ahead(text) | Item::Dated(text, _) => {
                    (EntryKind::Blob, self.git.write_blob(text).unwrap().detach())
                }
                Item::Bytes(bytes) => (
                    EntryKind::Blob,
                    self.git.write_blob(bytes).unwrap().detach(),
                ),
                Item::Symlink(target) => (
                    EntryKind::Link,
                    self.git.write_blob(target).unwrap().detach(),
                ),
                Item::LinkBytes(text) => {
                    (EntryKind::Link, self.git.write_blob(text).unwrap().detach())
                }
                Item::MissingTree | Item::MissingBlob | Item::EmptyTree => continue,
                Item::Unreadable(_) => panic!("a commit cannot hold an unreadable file"),
                Item::Locked | Item::Searchable | Item::ReadOnly => {
                    panic!("a commit cannot hold a locked directory")
                }
                Item::Executable(text) => (
                    EntryKind::BlobExecutable,
                    self.git.write_blob(text).unwrap().detach(),
                ),
                Item::Fifo => panic!("git cannot hold a FIFO"),
                Item::Deleted | Item::Appended(_) => {
                    panic!("a commit is built from whole files")
                }
                Item::Submodule => (
                    EntryKind::Commit,
                    gix::ObjectId::from_hex(&[b'1'; 40]).unwrap(),
                ),
            };
            editor.upsert(BStr::new(path), kind, id).unwrap();
        }
        let mut tree = editor.write().unwrap().detach();
        // The editor refuses an object it cannot find and leaves out an
        // empty tree, so these are added to the root tree object directly.
        let absent = |digit| gix::ObjectId::from_hex(&[digit; 40]).unwrap();
        let missing: Vec<(&[u8], EntryKind, gix::ObjectId)> = items
            .iter()
            .filter_map(|(path, item)| match item {
                Item::MissingTree => Some((*path, EntryKind::Tree, absent(b'2'))),
                Item::MissingBlob => Some((*path, EntryKind::Blob, absent(b'3'))),
                Item::EmptyTree => Some((*path, EntryKind::Tree, empty)),
                _ => None,
            })
            .collect();
        if !missing.is_empty() {
            let root = self.git.find_tree(tree).unwrap();
            let mut root: gix::objs::Tree = root.decode().unwrap().into();
            for (name, kind, oid) in missing {
                root.entries.push(gix::objs::tree::Entry {
                    mode: kind.into(),
                    filename: name.into(),
                    oid,
                });
            }
            root.entries.sort();
            tree = self.git.write_object(&root).unwrap().detach();
        }
        tree
    }
}

impl Scenario {
    /// `(commit, subject)` of every commit reachable from HEAD, newest first.
    pub fn history(&self) -> Vec<(ObjectId, String)> {
        let head = self.git.head_id().unwrap().detach();
        self.git
            .rev_walk([head])
            .all()
            .unwrap()
            .map(|info| {
                let id = info.unwrap().id;
                let commit = self.git.find_commit(id).unwrap();
                let message = commit.message_raw_sloppy().to_string();
                (model(id), message.lines().next().unwrap_or("").to_owned())
            })
            .collect()
    }

    /// Takes an exclusive `flock` on the file at `path`, as a running
    /// process does, and holds it until the file is dropped.
    #[expect(
        clippy::disallowed_methods,
        reason = "a test holds a lock as another process holds it, on the file it is given"
    )]
    pub fn flocked(&self, path: &str) -> fs::File {
        self.write(path, Item::File(""));
        let file = fs::File::open(self.workdir().join(path)).unwrap();
        file.try_lock().unwrap();
        file
    }
}

/// The commit HEAD names, as a test reads it.
#[derive(Debug)]
pub struct HeadCommit {
    pub id: ObjectId,
    pub message: String,
    pub parents: Vec<ObjectId>,
    /// Every file in its tree, by `/`-separated path.
    pub files: std::collections::BTreeMap<String, Vec<u8>>,
    /// The paths of `files` that the commit holds as executable files.
    pub executables: Vec<String>,
}

impl Scenario {
    /// The commit HEAD names now, read afresh, or `None` before the first.
    pub fn head(&self) -> Option<HeadCommit> {
        let git = gix::open(self.workdir()).unwrap();
        let id = git.head_id().ok()?.detach();
        let commit = git.find_commit(id).unwrap();
        let mut files = std::collections::BTreeMap::new();
        let mut executables = Vec::new();
        let mut pending = vec![(String::new(), commit.tree_id().unwrap().detach())];
        while let Some((prefix, tree)) = pending.pop() {
            for entry in git.find_tree(tree).unwrap().decode().unwrap().entries {
                let path = format!("{prefix}{}", entry.filename);
                if entry.mode.is_tree() {
                    pending.push((format!("{path}/"), entry.oid.to_owned()));
                } else {
                    if entry.mode.is_executable() {
                        executables.push(path.clone());
                    }
                    files.insert(path, git.find_blob(entry.oid).unwrap().data.clone());
                }
            }
        }
        Some(HeadCommit {
            id: model(id),
            message: commit.message_raw_sloppy().to_string(),
            parents: commit
                .parent_ids()
                .map(|parent| model(parent.detach()))
                .collect(),
            files,
            executables,
        })
    }

    /// The paths git's index holds, each with its blob.
    pub fn index(&self) -> std::collections::BTreeMap<String, ObjectId> {
        let git = gix::open(self.workdir()).unwrap();
        let index = git.index_or_empty().unwrap();
        index
            .entries()
            .iter()
            .map(|entry| (entry.path(&index).to_string(), model(entry.id)))
            .collect()
    }

    /// The paths git's index holds as executable files.
    pub fn executables(&self) -> Vec<String> {
        let git = gix::open(self.workdir()).unwrap();
        let index = git.index_or_empty().unwrap();
        (index.entries().iter())
            .filter(|entry| entry.mode == gix::index::entry::Mode::FILE_EXECUTABLE)
            .map(|entry| entry.path(&index).to_string())
            .collect()
    }
}

fn model(id: gix::ObjectId) -> ObjectId {
    ObjectId::Sha1(id.as_bytes().try_into().unwrap())
}
