//! Which files a put finds executable in HEAD
//! (docs/architecture/writes/commit.md).

use std::collections::{BTreeSet, HashMap};

use board_model::ObjectId;
use gix::bstr::BString;

use super::Executable;
use crate::git::{GitError, Repository};

/// The executable files of one commit. Each directory is read once, so a
/// batch that writes many files in a large directory does not read it for
/// each.
#[derive(Debug)]
pub struct Executables<'repo> {
    repository: &'repo Repository,
    /// The commit and its tree; `None` before the first commit.
    commit: Option<(ObjectId, gix::Tree<'repo>)>,
    directories: HashMap<String, BTreeSet<BString>>,
}

impl Repository {
    /// The executable files of HEAD, for [`Self::write_file`].
    pub fn head_executables(&self) -> Result<Executables<'_>, GitError> {
        self.executables(self.head()?)
    }

    /// The executable files of `commit`, and none when it is `None`.
    pub(super) fn executables(
        &self,
        commit: Option<ObjectId>,
    ) -> Result<Executables<'_>, GitError> {
        let commit = match commit {
            Some(commit) => {
                let tree = (self.git().find_commit(self.gix_id(commit)?))
                    .and_then(|found| found.tree())
                    .map_err(|error| self.missing(commit, error))?;
                Some((commit, tree))
            }
            None => None,
        };
        Ok(Executables {
            repository: self,
            commit,
            directories: HashMap::new(),
        })
    }
}

impl Executables<'_> {
    /// The executable bit of a put at the `/`-separated `path`: the one the
    /// commit holds there, and none where it holds no regular file. A file or
    /// an index entry that is already there keeps its own.
    pub(super) fn at(&mut self, path: &str) -> Result<Executable, GitError> {
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        if !self.directories.contains_key(directory) {
            let names = match &self.commit {
                Some((commit, root)) => names(root, directory)
                    .map_err(|error| self.repository.missing(*commit, error))?,
                None => BTreeSet::new(),
            };
            self.directories.insert(directory.to_owned(), names);
        }
        Ok(Executable {
            bit: self.directories[directory].contains(&BString::from(name)),
            replaces: false,
        })
    }
}

/// The names of the executable files directly in `directory` of `root`.
fn names(
    root: &gix::Tree<'_>,
    directory: &str,
) -> Result<BTreeSet<BString>, Box<dyn std::error::Error + Send + Sync>> {
    let tree = if directory.is_empty() {
        root.clone()
    } else {
        match root.lookup_entry_by_path(directory)? {
            Some(entry) if entry.mode().is_tree() => entry.object()?.try_into_tree()?,
            _ => return Ok(BTreeSet::new()),
        }
    };
    Ok((tree.decode()?.entries.iter())
        .filter(|entry| entry.mode.is_executable())
        .map(|entry| entry.filename.to_owned())
        .collect())
}
