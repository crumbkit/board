//! Which files a put finds executable in the commit it is built on
//! (docs/architecture/writes/commit.md).

use std::collections::{BTreeSet, HashMap};

use gix::bstr::BString;

use super::Executable;

/// The executable files of one tree. Each directory is read once, so a batch
/// that writes many files in a large directory does not read it for each.
pub(super) struct Executables<'repo> {
    root: gix::Tree<'repo>,
    directories: HashMap<String, BTreeSet<BString>>,
}

impl<'repo> Executables<'repo> {
    pub(super) fn of(root: gix::Tree<'repo>) -> Self {
        Self {
            root,
            directories: HashMap::new(),
        }
    }

    /// The executable bit of a put at the `/`-separated `path`: the one the
    /// tree holds there, and none where it holds no regular file. An index
    /// entry that is already there keeps its own.
    pub(super) fn at(
        &mut self,
        path: &str,
    ) -> Result<Executable, Box<dyn std::error::Error + Send + Sync>> {
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        if !self.directories.contains_key(directory) {
            let names = self.names(directory)?;
            self.directories.insert(directory.to_owned(), names);
        }
        Ok(Executable {
            bit: (self.directories[directory]).contains(&BString::from(name)),
            ..Executable::KEPT
        })
    }

    /// The names of the executable files directly in `directory`.
    fn names(
        &self,
        directory: &str,
    ) -> Result<BTreeSet<BString>, Box<dyn std::error::Error + Send + Sync>> {
        let tree = if directory.is_empty() {
            self.root.clone()
        } else {
            match self.root.lookup_entry_by_path(directory)? {
                Some(entry) if entry.mode().is_tree() => entry.object()?.try_into_tree()?,
                _ => return Ok(BTreeSet::new()),
            }
        };
        Ok((tree.decode()?.entries.iter())
            .filter(|entry| entry.mode.is_executable())
            .map(|entry| entry.filename.to_owned())
            .collect())
    }
}
