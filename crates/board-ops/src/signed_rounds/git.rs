//! The git directory a board's repository keeps its objects and branches
//! in. A linked worktree of a board, and any folder whose `.git` file
//! names the board's git directory, read and write the same repository as
//! the board, so Board identifies a listed board by that directory as well
//! as by its root (docs/architecture/writes/signed-rounds/README.md).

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

/// A repository's common git directory: its canonical path, and the device
/// and inode of the folder there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub path: PathBuf,
    pub device: u64,
    pub inode: u64,
}

impl Shared {
    /// The common git directory at `common`, as the repository Board
    /// opened names it.
    pub fn at(common: &Path) -> Result<Self, String> {
        let path =
            (common.canonicalize()).map_err(|error| format!("{}: {error}", common.display()))?;
        let found =
            descriptor::identity(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Self {
            path,
            device: found.device,
            inode: found.inode,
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
pub(super) enum Sharing {
    /// A listed board shares it: which, in words.
    Listed(String),
    /// Board cannot tell: why.
    Doubt(String),
    /// No listed board shares it.
    None,
}

/// Whether a board in `boards` keeps its repository in `git`. A listed
/// board still at its path whose git directory Board cannot find, or a
/// listed path not checked within [`MOST_WAIT`], leaves Board in doubt.
pub(super) fn sharing(boards: &[Entry], git: &Shared) -> Sharing {
    let found = checked(boards, MOST_WAIT, Checked::at);
    let mut doubt = None;
    for (each, found) in boards.iter().zip(found) {
        let Some(found) = found else {
            doubt.get_or_insert_with(|| {
                format!(
                    "Board could not check the listed board at {} within {} seconds, so it \
                     cannot tell whether this board shares that board's git directory",
                    each.path,
                    MOST_WAIT.as_secs()
                )
            });
            continue;
        };
        match &found.git {
            Ok(theirs) if theirs.same(git) => {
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
    doubt.map_or(Sharing::None, Sharing::Doubt)
}
