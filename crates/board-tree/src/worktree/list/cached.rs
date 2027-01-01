//! Cached directory listings and raw per-entry metadata reads.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use board_model::Stat;
use gix::bstr::ByteSlice;

use super::{Raw, RawKind};
use crate::worktree::{bytes_of, path_of, stat};

/// One item of a directory as `read_dir` gives it, before any `lstat`: its
/// name as git spells it, and its type, `None` when that cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: Vec<u8>,
    pub file_type: Option<ItemType>,
}

/// What a directory lists an item as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemType {
    Directory,
    Symlink,
    File,
}

impl ItemType {
    fn of(file_type: fs::FileType) -> Option<Self> {
        if file_type.is_dir() {
            Some(Self::Directory)
        } else if file_type.is_symlink() {
            Some(Self::Symlink)
        } else if file_type.is_file() {
            Some(Self::File)
        } else {
            None
        }
    }
}

/// One directory's items as a walk listed them, with the directory's
/// metadata just before, and when that walk began.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryListing {
    pub stat: Stat,
    pub listed_ns: i64,
    pub items: Vec<Item>,
}

/// What a walk listed in each directory, by its path in the working tree.
pub type Directories = HashMap<PathBuf, DirectoryListing>;

impl DirectoryListing {
    /// Whether these items are still the directory's, now that its
    /// metadata is `seen` and the walk began at `now_ns`: the metadata is
    /// unchanged, this listing [lasts](DirectoryListing::lasts), and the
    /// walk that listed it began no later than this one.
    fn holds(&self, seen: &Stat, now_ns: i64) -> bool {
        self.stat == *seen && self.lasts() && self.listed_ns <= now_ns
    }

    /// Whether a later walk may trust this listing: as in git's racy-clean
    /// rule, the directory was modified in an earlier whole second than the
    /// walk that listed it began, so no change in that second can be
    /// missing from it.
    pub fn lasts(&self) -> bool {
        const SECOND: i64 = 1_000_000_000;
        self.stat.modified_ns.div_euclid(SECOND) < self.listed_ns.div_euclid(SECOND)
    }
}

/// The items of `directory` beneath `root`, sorted by name, leaving out
/// `.git` at the root and anything that is not a file, directory or
/// symlink, and how they were listed. When `earlier` holds the directory
/// and still [holds](DirectoryListing::holds) for the walk begun at `now_ns`, its
/// items are read from there; otherwise the directory is listed, and the
/// listing counted in `listings`. `DirEntry::file_type` takes each type
/// from the listing, and calls `lstat` only where the file system does not
/// give it (`DT_UNKNOWN`). The directory's own metadata is read first, so a
/// change while it is listed shows as a change the next time.
pub(in crate::worktree) fn items(
    (root, directory): (&Path, &Path),
    listings: &AtomicUsize,
    (earlier, now_ns): (&Directories, i64),
) -> io::Result<(Vec<Item>, Option<DirectoryListing>)> {
    let absolute = root.join(directory);
    let seen = fs::symlink_metadata(&absolute)
        .ok()
        .map(|found| stat(&found));
    if let (Some(seen), Some(listed)) = (&seen, earlier.get(directory))
        && listed.holds(seen, now_ns)
    {
        return Ok((listed.items.clone(), Some(listed.clone())));
    }
    listings.fetch_add(1, Ordering::Relaxed);
    let mut items = Vec::new();
    for item in fs::read_dir(&absolute)? {
        let item = item?;
        let name = item.file_name();
        let file_type = item.file_type().ok().map(ItemType::of);
        if directory.as_os_str().is_empty() && name == ".git" || file_type == Some(None) {
            continue;
        }
        items.push(Item {
            name: bytes_of(Path::new(&name)).to_vec(),
            file_type: file_type.flatten(),
        });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    let listed = seen.map(|stat| DirectoryListing {
        stat,
        listed_ns: now_ns,
        items: items.clone(),
    });
    Ok((items, listed))
}

/// `item` of the directory at `absolute`, with what it is and its metadata.
pub(in crate::worktree) fn raw(absolute: &Path, item: Item) -> Raw {
    raw_in(absolute, Path::new(""), item, None)
}

/// `item` of `directory` (at `absolute`), checking `earlier` for child
/// directories whose cached listing still holds so `.git` need not be
/// stat'd separately.
pub(super) fn raw_in(
    absolute: &Path,
    directory: &Path,
    item: Item,
    earlier: Option<(&Directories, i64)>,
) -> Raw {
    let name = path_of(item.name.as_bstr());
    let path = &absolute.join(&name);
    let kind = match item.file_type {
        None => RawKind::Unreadable,
        Some(ItemType::Directory) => {
            let (has_git, verified) = match earlier {
                Some((dirs, now_ns)) => {
                    let child_rel = directory.join(&name);
                    if let Some(child_listed) = dirs.get(&child_rel)
                        && let Ok(meta) = fs::symlink_metadata(path)
                        && child_listed.holds(&stat(&meta), now_ns)
                    {
                        let has_dot_git = child_listed
                            .items
                            .binary_search_by(|entry| entry.name.as_slice().cmp(b".git"))
                            .is_ok();
                        let has_git = has_dot_git && path.join(".git").exists();
                        (has_git, true)
                    } else {
                        (path.join(".git").exists(), false)
                    }
                }
                None => (path.join(".git").exists(), false),
            };
            RawKind::Directory { has_git, verified }
        }
        Some(ItemType::Symlink) => match fs::symlink_metadata(path) {
            Ok(metadata) => RawKind::Symlink {
                stat: stat(&metadata),
                target: fs::read_link(path)
                    .ok()
                    .map(|target| bytes_of(&target).to_vec()),
            },
            Err(_) => RawKind::Unreadable,
        },
        Some(_) => match fs::metadata(path) {
            Ok(metadata) => RawKind::File(stat(&metadata)),
            Err(_) => RawKind::Unreadable,
        },
    };
    Raw {
        name: item.name,
        kind,
        logical: None,
    }
}
