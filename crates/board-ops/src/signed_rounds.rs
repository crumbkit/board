//! Whether a board's owner checks need signed approval rounds: on only for
//! a board the owner lists in one file outside every board,
//! `.config/board/signed-rounds.json` in the home the passwd entry names,
//! beside the allowed signers file (docs/architecture/writes/signed-rounds/README.md).
//!
//! Board never writes the file and never caches what it reads. board-cli's
//! config module derives the file's path as it derives the allowed signers
//! file's, so `HOME` and the XDG variables never move it, and a variable
//! that makes the dynamic loader load other code into Board reads every
//! board on ([`SignedRoundsFile::loaded_by`]).
//!
//! A board is listed by its root folder, and so is every folder that shares
//! its repository's common git directory: a linked worktree of it, or a
//! folder whose `.git` file names its git directory ([`Shared`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use git::{Checked, MOST_WAIT, PARTS, Shared, checked};
use git::{Sharing, sharing};
use root::Before;
pub use root::Root;

/// The `$type` the file's one object holds.
pub const FILE_TYPE: &str = "changes/signed-rounds/v1";
/// The most bytes the file may hold; a longer one reads every board on.
pub const MOST_BYTES: u64 = 64 * 1024;
/// The most boards the file may list; a longer list reads every board on.
pub const MOST_BOARDS: usize = 1_000;
/// The file systems a board's root may be on and read off: local ones,
/// whose device and inode stay put.
pub const LOCAL: [&str; 7] = ["apfs", "hfs", "ext4", "xfs", "btrfs", "zfs", "tmpfs"];

/// Where the host says the owner's file is.
#[derive(Clone, Debug, Default)]
pub enum Named {
    /// The host names no file, as a host that is not Board's own may not:
    /// every board reads on, so a host that forgets the file fails closed.
    #[default]
    Unnamed,
    /// Board found no owner's home in the passwd entry: every board reads
    /// on, because a process can make the lookup fail for itself, as under
    /// `sandbox-exec`. Such a run has no signer either, so its owner checks
    /// stay unmet and fail closed.
    NoOwnerHome,
    /// The file's path.
    At(PathBuf),
    /// Board's environment sets this variable, which makes the dynamic
    /// loader load other code into Board, and that code could answer the
    /// passwd lookup with another home: every board reads on.
    Loader(String),
}

/// The owner's file as a host names it, and the board's root as the host
/// found it when it was made for the plugin call, before the call read any
/// record.
#[derive(Clone, Debug, Default)]
pub struct SignedRoundsFile {
    pub named: Named,
    pub opened: Option<Root>,
}

/// One board the file lists: its canonical root when listed, and the
/// device and inode of that root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub device: u64,
    pub inode: u64,
}

/// What the file says.
#[derive(Clone, Debug)]
pub enum Listed {
    /// No file, or no folder: every board is off. Why, in words.
    Missing(String),
    /// A file Board cannot trust: every board is on. Why, in words.
    Doubtful(String),
    /// The boards it lists.
    Boards(Vec<Entry>),
}

/// Whether one board needs signed rounds, and why.
#[derive(Clone, Debug, Default)]
pub struct SignedRounds {
    /// Whether the board's owner checks need signed rounds.
    pub on: bool,
    /// Why, in one sentence.
    pub why: String,
    /// What Board could not read or check when it reads on for that
    /// reason.
    pub doubt: Option<String>,
    /// Whether that doubt is that the owner's file or the board's root
    /// cannot be read, which the changes plugin names with its
    /// `changes::signed_rounds::unreadable` code.
    pub unreadable: bool,
    /// The line that lists this board, which the owner adds to the file
    /// to turn it on; none when its root could not be opened.
    pub entry: Option<Entry>,
    /// Whether the file lists any board, so that the root is checked again
    /// after the reads ([`SignedRounds::moved`]).
    pub listed: bool,
    /// Every board the file lists.
    pub boards: Vec<Entry>,
    /// The root of the board that holds the change, for a change reached
    /// through a mount ([`SignedRounds::through_mount`]).
    pub holder: Option<String>,
    /// The root the reading opened, and its device and inode then, and
    /// the repository's common git directory then.
    before: Option<Before>,
}

impl SignedRounds {
    /// The reading of the board whose root is at `root`, the path the host
    /// reads the board through: the file read once through a descriptor of
    /// its folder, and the root's identity as the host took it when it was
    /// made for the plugin call ([`SignedRoundsFile::opened_at`]), or taken
    /// now when the host took none.
    #[must_use]
    pub fn read(file: &SignedRoundsFile, root: &Path) -> Self {
        let opened = (file.opened.as_ref()).filter(|opened| opened.path == root);
        let root = opened.cloned().unwrap_or_else(|| Root::open(root));
        Self::judge(file, file::listed(file), &root)
    }

    /// The reading of a host that names no board root: on, since Board
    /// cannot tell which board the run is in.
    #[must_use]
    pub fn rootless(file: &SignedRoundsFile) -> Self {
        let doubt = format!(
            "the host names no board root, so Board cannot check this board against the \
             owner's file {}",
            file.shown()
        );
        Self::doubtful(doubt, None, true, Vec::new(), None)
    }

    /// The reading of a board whose file says `listed` and whose root is
    /// `root`. Any doubt reads on; only a readable file that does not list
    /// the board reads off.
    #[must_use]
    pub fn judge(file: &SignedRoundsFile, listed: Listed, root: &Root) -> Self {
        let shown = file.shown();
        let entry = root.entry();
        let boards = match listed {
            Listed::Missing(why) => return Self::off(why, entry),
            Listed::Doubtful(why) => {
                let doubt = format!("the owner's file {shown} {why}");
                return Self::doubtful(doubt, entry, true, Vec::new(), None);
            }
            Listed::Boards(boards) if boards.is_empty() => {
                let why = format!("the owner's file {shown} lists no board");
                return Self::off(why, entry);
            }
            Listed::Boards(boards) => boards,
        };
        let canonical = root.path.to_string_lossy();
        let found = match &root.found {
            Ok(found) => found,
            Err(why) => {
                let doubt = format!(
                    "Board cannot take the identity of the board's root {canonical} ({why}), \
                     and the owner's file {shown} lists boards"
                );
                return Self::doubtful(doubt, entry, true, boards, None);
            }
        };
        let before = Some(Before {
            path: root.path.clone(),
            device: found.device,
            inode: found.inode,
            git: root.git.as_ref().ok().cloned(),
        });
        let by_identity = |each: &&Entry| each.device == found.device && each.inode == found.inode;
        let matched = (boards
            .iter()
            .find(by_identity)
            .map(|_| "its device and inode"))
        .or_else(|| (boards.iter().any(|each| each.path == canonical)).then_some("its path"));
        if let Some(how) = matched {
            let why = format!("the owner's file {shown} lists this board by {how}");
            return Self::listed_on(why, entry, boards, before);
        }
        let git = match &root.git {
            Ok(git) => git,
            Err(why) => {
                let doubt = format!(
                    "Board cannot find the git directory of the board's root {canonical} \
                     ({why}), and the owner's file {shown} lists boards"
                );
                return Self::doubtful(doubt, entry, true, boards, before);
            }
        };
        match sharing(&boards, git) {
            Sharing::Listed(why) => {
                let why = format!("the owner's file {shown} lists {why}");
                return Self::listed_on(why, entry, boards, before);
            }
            Sharing::Doubt(why) => return Self::doubtful(why, entry, false, boards, before),
            Sharing::None => {}
        }
        if !LOCAL.contains(&found.file_system.as_str()) {
            let doubt = format!(
                "the board's root {canonical} is on a {} file system, whose device and inode \
                 Board cannot trust, and the owner's file {shown} lists boards",
                found.file_system
            );
            return Self::doubtful(doubt, entry, false, boards, before);
        }
        Self {
            on: false,
            why: format!(
                "the owner's file {shown} lists {} and not this one",
                counted(boards.len())
            ),
            doubt: None,
            unreadable: false,
            entry,
            listed: true,
            boards,
            holder: None,
            before,
        }
    }

    /// The reading of a change reached through a mount, held by the board
    /// at `holder`: on while the file lists any board or cannot be read,
    /// since Board checks only the run's own root against the file.
    #[must_use]
    pub fn through_mount(file: &SignedRoundsFile, holder: &str) -> Self {
        let shown = file.shown();
        let reading = match file::listed(file) {
            Listed::Missing(why) => Self::off(why, None),
            Listed::Boards(boards) if boards.is_empty() => {
                Self::off(format!("the owner's file {shown} lists no board"), None)
            }
            Listed::Doubtful(why) => {
                let doubt = format!("the owner's file {shown} {why}");
                Self::doubtful(doubt, None, true, Vec::new(), None)
            }
            Listed::Boards(boards) => {
                let doubt = format!(
                    "the change is held by the board at {holder}, reached through a mount, \
                     and Board checks only the board a command runs in against the owner's \
                     file; run `board -C {holder}` to read that board's own state"
                );
                Self::doubtful(doubt, None, false, boards, None)
            }
        };
        Self {
            holder: Some(holder.to_owned()),
            ..reading
        }
    }

    /// Each listed board whose path no longer opens to its device and
    /// inode: a board copied, cloned or moved to another volume, or one
    /// that is gone. A path not checked within [`MOST_WAIT`], as on a
    /// network volume that does not answer, counts as stale.
    #[must_use]
    pub fn stale(&self) -> Vec<Entry> {
        let found = checked(&self.boards, MOST_WAIT, Checked::at);
        (self.boards.iter().zip(found))
            .filter(|(each, found)| !found.as_ref().is_some_and(|found| found.listed(each)))
            .map(|(each, _)| each.clone())
            .collect()
    }

    /// A reading that is on because the file lists the board, for `why`.
    fn listed_on(
        why: String,
        entry: Option<Entry>,
        boards: Vec<Entry>,
        before: Option<Before>,
    ) -> Self {
        Self {
            on: true,
            why,
            doubt: None,
            unreadable: false,
            entry,
            listed: true,
            boards,
            holder: None,
            before,
        }
    }

    fn off(why: String, entry: Option<Entry>) -> Self {
        Self {
            on: false,
            why,
            entry,
            ..Self::default()
        }
    }

    /// A reading that is on because of `doubt`: one about the file or the
    /// root when `unreadable`. Every doubtful reading checks the root again
    /// after the reads when it opened one.
    fn doubtful(
        doubt: String,
        entry: Option<Entry>,
        unreadable: bool,
        boards: Vec<Entry>,
        before: Option<Before>,
    ) -> Self {
        Self {
            on: true,
            why: format!("Board reads it on because {doubt}"),
            doubt: Some(doubt),
            unreadable,
            entry,
            listed: true,
            boards,
            holder: None,
            before,
        }
    }
}

impl SignedRoundsFile {
    /// The file at `path`, or none when Board found no owner's home.
    #[must_use]
    pub fn at(path: Option<PathBuf>) -> Self {
        Self {
            named: path.map_or(Named::NoOwnerHome, Named::At),
            opened: None,
        }
    }

    /// This file with the identities of the board's root at `root` and of
    /// its repository's common git directory at `common` taken now, which a
    /// host does when it is made for a plugin call, before the call reads
    /// any record.
    #[must_use]
    pub fn opened_at(&self, root: &Path, common: &Path) -> Self {
        Self {
            named: self.named.clone(),
            opened: Some(Root::opened(root, common)),
        }
    }

    /// This file, untrusted when one of `names`, the variables of Board's
    /// environment, makes the dynamic loader load other code into Board:
    /// every `DYLD_` variable, and `LD_PRELOAD`, `LD_AUDIT` and
    /// `LD_LIBRARY_PATH`. Such code could answer the passwd lookup with
    /// another home, and so another file, so every board reads on. Code that
    /// removes its variable before Board reads the environment, or a Board
    /// built by someone else, is beyond what a check inside Board can see.
    #[must_use]
    pub fn loaded_by<'a>(self, names: impl IntoIterator<Item = &'a str>) -> Self {
        let loads = |name: &&str| {
            name.starts_with("DYLD_")
                || matches!(*name, "LD_PRELOAD" | "LD_AUDIT" | "LD_LIBRARY_PATH")
        };
        match names.into_iter().find(loads) {
            Some(name) => Self {
                named: Named::Loader(name.to_owned()),
                ..self
            },
            None => self,
        }
    }

    /// The file's path as a reading names it.
    fn shown(&self) -> String {
        match &self.named {
            Named::Unnamed => "(unnamed)".to_owned(),
            Named::NoOwnerHome => "(no owner's home)".to_owned(),
            Named::At(path) => path.display().to_string(),
            Named::Loader(_) => "in the owner's home".to_owned(),
        }
    }
}

/// `count` boards, in words.
fn counted(count: usize) -> String {
    if count == 1 {
        "1 board".to_owned()
    } else {
        format!("{count} boards")
    }
}

mod file;
mod git;
mod root;

#[cfg(test)]
mod tests;
