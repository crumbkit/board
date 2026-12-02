//! The board's root and its repository's common git directory as a reading
//! takes them, and the check after the gates' reads that they are still
//! the folders the reading judged.

use std::path::{Path, PathBuf};

use board_plugin::descriptor::Identity;

use super::{Shared, SignedRounds};

/// The board's root as the reading sees it: the path the host reads the
/// board through, what one descriptor of it gave, or why Board cannot take
/// its identity, and the common git directory the board's repository keeps
/// its objects and branches in, or why Board cannot find it.
#[derive(Clone, Debug)]
pub struct Root {
    pub path: PathBuf,
    pub found: Result<Identity, String>,
    pub git: Result<Shared, String>,
}

/// What [`SignedRounds::moved`] checks again after the reads.
#[derive(Clone, Debug)]
pub(super) struct Before {
    pub(super) path: PathBuf,
    pub(super) device: u64,
    pub(super) inode: u64,
    pub(super) git: Option<Shared>,
}

impl Root {
    /// The root at `path`, the path the host reads the board through, which
    /// Board canonicalised when it opened the board, with the common git
    /// directory found from it as git finds it. Its identity comes from one
    /// descriptor opened without following a link at any component of the
    /// path (`board_plugin::descriptor::identity`). A path that no longer
    /// canonicalises to itself, or holds a link at any component when it is
    /// opened, gives no identity: Board's reads may go through that link to
    /// another folder.
    #[must_use]
    pub fn open(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            found: identity(path),
            git: Shared::of(path),
        }
    }

    /// The root at `path` whose repository, as Board opened it, keeps its
    /// objects and branches in the common git directory `common`.
    #[must_use]
    pub fn opened(path: &Path, common: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            found: identity(path),
            git: Shared::at(common),
        }
    }

    /// The line that lists this root.
    pub(super) fn entry(&self) -> Option<super::Entry> {
        let found = self.found.as_ref().ok()?;
        Some(super::Entry {
            path: self.path.to_string_lossy().into_owned(),
            device: found.device,
            inode: found.inode,
        })
    }
}

/// The identity of the folder at `path`, when `path` still canonicalises to
/// itself and holds no link at any component when it is opened. The
/// canonical check names the link in the reason; the open refuses one put
/// there after it.
fn identity(path: &Path) -> Result<Identity, String> {
    match path.canonicalize() {
        Ok(canonical) if canonical == path => {
            board_plugin::descriptor::identity(path).map_err(|error| error.to_string())
        }
        Ok(canonical) => Err(format!(
            "it resolves through a symbolic link to {}",
            canonical.display()
        )),
        Err(error) => Err(error.to_string()),
    }
}

impl SignedRounds {
    /// Why the root or the git directory changed since the reading, when
    /// the file lists a board and the path the host reads the board through
    /// no longer opens, as a plain folder, to the device and inode the
    /// reading took, or the git directory's path no longer leads to the
    /// folder the reading took. The gates' records may then come from
    /// another folder or repository. A path that resolves to another folder
    /// only between the two checks is not seen: Board's repository layer
    /// opens the board by its path.
    #[must_use]
    pub fn moved(&self) -> Option<String> {
        let Before {
            path,
            device,
            inode,
            git,
        } = self.before.as_ref()?;
        let now = identity(path);
        let same = (now.as_ref()).is_ok_and(|now| (now.device, now.inode) == (*device, *inode));
        if !same {
            let after = match now {
                Ok(now) => format!("device {} and inode {}", now.device, now.inode),
                Err(error) => format!("not a folder Board can check ({error})"),
            };
            return Some(format!(
                "the board's root {} was device {device} and inode {inode} before Board read \
                 the gates' records and is {after} after, so the records may come from another \
                 folder; run the command again",
                path.display()
            ));
        }
        let git = git.as_ref()?;
        let now = Shared::at(&git.path);
        if (now.as_ref()).is_ok_and(|now| now.same(git)) {
            return None;
        }
        let after = match now {
            Ok(now) => format!("device {} and inode {}", now.device, now.inode),
            Err(error) => format!("not a folder Board can check ({error})"),
        };
        Some(format!(
            "the board's git directory {} was device {} and inode {} before Board read the \
             gates' records and is {after} after, so the records may come from another \
             repository; run the command again",
            git.path.display(),
            git.device,
            git.inode
        ))
    }
}
