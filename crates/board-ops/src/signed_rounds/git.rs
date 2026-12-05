//! The git directory a board's repository keeps its objects and branches
//! in. A linked worktree of a board, and any folder whose `.git` file
//! names the board's git directory, read and write the same repository as
//! the board, so Board identifies a listed board by that directory as well
//! as by its root. A git directory whose branches or objects are the
//! listed board's, through links or hard links one level down, writes the
//! same branches, so Board compares those folders and files too
//! (docs/architecture/writes/signed-rounds/README.md).

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use board_plugin::descriptor::{self, Unread};

use super::Entry;

/// How long a run waits for the listed boards' roots and git directories
/// before it stops waiting: a path on a volume that does not answer then
/// counts as not checked.
pub const MOST_WAIT: Duration = Duration::from_secs(2);

/// The most bytes a `.git` or `commondir` file may hold for Board to
/// follow it; git writes one line.
const MOST_BYTES: u64 = 4096;

/// The folders and file in a common git directory that hold its branches
/// and objects: a git directory whose own are another's writes that
/// other's branches.
pub const PARTS: [&str; 4] = ["refs", "refs/heads", "packed-refs", "objects"];

/// A repository's common git directory: its canonical path, the device and
/// inode of the folder there, and those of each of its [`PARTS`] there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub path: PathBuf,
    pub device: u64,
    pub inode: u64,
    /// The device and inode each of [`PARTS`] that exists leads to.
    pub parts: Vec<(u64, u64)>,
    /// The first of [`PARTS`] that is a symbolic link, which may lead into
    /// any repository.
    pub linked: Option<&'static str>,
}

impl Shared {
    /// The common git directory at `common`, as the repository Board
    /// opened names it.
    pub fn at(common: &Path) -> Result<Self, String> {
        let path =
            (common.canonicalize()).map_err(|error| format!("{}: {error}", common.display()))?;
        let found =
            descriptor::identity(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut parts = Vec::new();
        let mut linked = None;
        for part in PARTS {
            let at = path.join(part);
            match at.symlink_metadata() {
                Ok(own) if own.file_type().is_symlink() => {
                    linked.get_or_insert(part);
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("{}: {error}", at.display())),
            }
            if let Ok(led) = at.metadata() {
                parts.push((led.dev(), led.ino()));
            }
        }
        Ok(Self {
            path,
            device: found.device,
            inode: found.inode,
            parts,
            linked,
        })
    }

    /// The common git directory of the folder at `root`, found as git
    /// finds it.
    pub fn of(root: &Path) -> Result<Self, String> {
        Self::at(&common_of(root)?)
    }

    /// Whether `other` is the same folder.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        (self.device, self.inode) == (other.device, other.inode)
    }

    /// Whether this git directory writes `other`'s branches or objects: it
    /// is the same folder, or one of its [`PARTS`] leads to one of
    /// `other`'s.
    #[must_use]
    pub fn shares(&self, other: &Self) -> bool {
        self.same(other) || (self.parts.iter()).any(|part| other.parts.contains(part))
    }
}

/// The common git directory of the folder at `root`, found as git finds
/// it: `.git` when it is a folder, or else the folder a `.git` file names
/// after `gitdir: `; then the folder a `commondir` file in that folder
/// names, as a linked worktree's has, or else that folder itself.
fn common_of(root: &Path) -> Result<PathBuf, String> {
    let dot = root.join(".git");
    let git_dir = if dot.is_dir() {
        dot
    } else {
        let bytes = descriptor::read_in(root, ".git", MOST_BYTES)
            .map_err(|unread| format!("{}: {unread}", dot.display()))?;
        let named = (line(&bytes).and_then(|text| text.strip_prefix("gitdir:")))
            .map(str::trim)
            .filter(|named| !named.is_empty())
            .ok_or_else(|| format!("{} names no git directory after `gitdir: `", dot.display()))?;
        root.join(named)
    };
    match descriptor::read_in(&git_dir, "commondir", MOST_BYTES) {
        Ok(bytes) => {
            let named = (line(&bytes).map(str::trim))
                .filter(|named| !named.is_empty())
                .ok_or_else(|| format!("{}/commondir names no folder", git_dir.display()))?;
            Ok(git_dir.join(named))
        }
        Err(Unread::Missing) => Ok(git_dir),
        Err(unread) => Err(format!("{}/commondir: {unread}", git_dir.display())),
    }
}

/// The first line of `bytes`, when they are UTF-8.
fn line(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes).ok()?.lines().next()
}

/// What Board found at one listed board's path.
#[derive(Clone, Debug)]
pub struct Checked {
    /// The device and inode of the folder at the path.
    pub root: Result<(u64, u64), String>,
    /// The common git directory of that folder.
    pub git: Result<Shared, String>,
}

impl Checked {
    /// What is at `entry`'s path now.
    #[must_use]
    pub fn at(entry: &Entry) -> Self {
        let path = Path::new(&entry.path);
        Self {
            root: (descriptor::identity(path))
                .map(|found| (found.device, found.inode))
                .map_err(|error| error.to_string()),
            git: Shared::of(path),
        }
    }

    /// Whether the folder at the path is still the board `entry` lists.
    #[must_use]
    pub fn listed(&self, entry: &Entry) -> bool {
        (self.root.as_ref()).is_ok_and(|root| *root == (entry.device, entry.inode))
    }
}

/// `check` of each of `entries`, made on another thread, so that a path on
/// a volume that does not answer holds the run for at most `wait`: an entry
/// not checked by then has no result. The thread is left to finish on its
/// own; a blocked file system call cannot be stopped.
#[must_use]
pub fn checked(
    entries: &[Entry],
    wait: Duration,
    check: fn(&Entry) -> Checked,
) -> Vec<Option<Checked>> {
    let mut results = vec![None; entries.len()];
    let (send, receive) = mpsc::channel();
    let owned = entries.to_vec();
    let spawned = (std::thread::Builder::new().name("signed-rounds".to_owned())).spawn(move || {
        for (index, entry) in owned.iter().enumerate() {
            if send.send((index, check(entry))).is_err() {
                return;
            }
        }
    });
    if spawned.is_err() {
        return results;
    }
    let deadline = Instant::now() + wait;
    for _ in 0..entries.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok((index, found)) = receive.recv_timeout(left) else {
            break;
        };
        results[index] = Some(found);
    }
    results
}

/// What the listed boards' git directories say of a run whose repository
/// keeps its objects and branches in `git`.
#[derive(Debug)]
pub(super) enum Sharing {
    /// A listed board shares it: which, in words.
    Listed(String),
    /// Board cannot tell: why.
    Doubt(String),
    /// No listed board shares it.
    None,
}

/// Whether a board in `boards` keeps its repository in `git`, checked
/// within [`MOST_WAIT`].
pub(super) fn sharing(boards: &[Entry], git: &Shared) -> Sharing {
    sharing_within(boards, git, MOST_WAIT, Checked::at)
}

/// Whether a board in `boards` keeps its repository in `git`: `git`
/// [`Shared::shares`] a listed board's git directory, or lies directly in a
/// listed board's folder, as a listed board's git directory renamed there
/// does. A listed board still at its path whose git directory Board cannot
/// find, a listed path not checked within `wait`, or a `git` one of whose
/// [`PARTS`] is a link, leaves Board in doubt.
pub(super) fn sharing_within(
    boards: &[Entry],
    git: &Shared,
    wait: Duration,
    check: fn(&Entry) -> Checked,
) -> Sharing {
    if let Some(each) =
        (boards.iter()).find(|each| git.path.parent() == Some(Path::new(&each.path)))
    {
        return Sharing::Listed(format!(
            "the board at {}, whose folder holds this board's git directory {}",
            each.path,
            git.path.display()
        ));
    }
    let found = checked(boards, wait, check);
    let mut doubt = None;
    for (each, found) in boards.iter().zip(found) {
        let Some(found) = found else {
            doubt.get_or_insert_with(|| {
                format!(
                    "Board could not check the listed board at {} within {} seconds, so it \
                     cannot tell whether this board shares that board's git directory",
                    each.path,
                    wait.as_secs_f32()
                )
            });
            continue;
        };
        match &found.git {
            Ok(theirs) if git.shares(theirs) => {
                return Sharing::Listed(format!(
                    "the board at {}, whose git directory {} this board shares",
                    each.path,
                    theirs.path.display()
                ));
            }
            Err(why) if found.listed(each) => {
                doubt.get_or_insert_with(|| {
                    format!(
                        "Board cannot find the git directory of the listed board at {} ({why}), \
                         so it cannot tell whether this board shares it",
                        each.path
                    )
                });
            }
            _ => {}
        }
    }
    if let Some(part) = git.linked {
        doubt.get_or_insert_with(|| {
            format!(
                "this board's git directory {} holds {part} as a symbolic link, which may lead \
                 into a listed board's repository",
                git.path.display()
            )
        });
    }
    doubt.map_or(Sharing::None, Sharing::Doubt)
}
