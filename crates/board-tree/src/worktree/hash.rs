//! Hashing and listing the directories a working-tree walk saw.

use std::path::PathBuf;

use gix::bstr::ByteSlice;

use super::{Directories, Listings, path_of};
use crate::tree::{Kind, RawEntry};

impl Listings {
    /// How the walk listed each directory it listed, or read from what an
    /// earlier walk listed, for a later walk to read in turn.
    pub fn directories(&self) -> &Directories {
        &self.directories
    }

    /// Each directory and submodule git sees in the directories the walk
    /// listed, as its path from the root and whether it is a submodule,
    /// sorted by path. A resolution can reach a directory that holds no
    /// entry, so these name what the entries alone do not.
    pub fn seen_directories(&self) -> Vec<(PathBuf, bool)> {
        let mut seen = Vec::new();
        for (directory, listing) in &self.listed {
            for (item, cell) in listing.items.iter().zip(&listing.seen) {
                let submodule = match cell.get() {
                    Some(Some(RawEntry {
                        kind: Kind::Directory(_),
                        ..
                    })) => false,
                    Some(Some(RawEntry {
                        kind: Kind::Submodule,
                        ..
                    })) => true,
                    _ => continue,
                };
                let name = path_of(item.name.as_bstr());
                seen.push((directory.join(name), submodule));
            }
        }
        seen.sort();
        seen
    }

    /// Feeds [`Listings::seen_directories`] into `fields` in the exact same
    /// order without allocating a `PathBuf` per directory.
    pub fn hash_seen_directories(&self, fields: &mut board_model::FieldHasher) {
        let mut seen: Vec<(&[u8], &[u8], bool)> = Vec::new();
        for (directory, listing) in &self.listed {
            let dir = directory.as_os_str().as_encoded_bytes();
            for (item, cell) in listing.items.iter().zip(&listing.seen) {
                let submodule = match cell.get() {
                    Some(Some(RawEntry {
                        kind: Kind::Directory(_),
                        ..
                    })) => false,
                    Some(Some(RawEntry {
                        kind: Kind::Submodule,
                        ..
                    })) => true,
                    _ => continue,
                };
                seen.push((dir, item.name.as_slice(), submodule));
            }
        }
        seen.sort_unstable_by(|(da, na, sa), (db, nb, sb)| {
            path_parts(da, na)
                .cmp(path_parts(db, nb))
                .then_with(|| sa.cmp(sb))
        });
        fields.field(&(seen.len() as u64).to_le_bytes());
        let mut buf = Vec::new();
        for (dir, name, submodule) in seen {
            buf.clear();
            if !dir.is_empty() {
                buf.extend_from_slice(dir);
                buf.push(b'/');
            }
            buf.extend_from_slice(name);
            fields.field(&buf);
            fields.field(&[u8::from(submodule)]);
        }
    }
}

/// The path components of `dir/name` (or `name` when `dir` is empty),
/// matching `Path::components()` ordering on relative Unix paths.
fn path_parts<'a>(dir: &'a [u8], name: &'a [u8]) -> impl Iterator<Item = &'a [u8]> {
    let head = (!dir.is_empty()).then(|| dir.split(|&byte| byte == b'/'));
    head.into_iter().flatten().chain(std::iter::once(name))
}
