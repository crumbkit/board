//! The one module that reads the repository's files.

use std::io;
use std::path::{Path, PathBuf};

/// The canonical path of the repository being linted.
#[derive(Debug)]
pub(crate) struct Root(PathBuf);

impl Root {
    pub(crate) fn open(path: &Path) -> Result<Self, FilesError> {
        canonical(path).map(Self)
    }

    /// Every `.rs` file below the root, skipping `target`, hidden
    /// directories and the third-party crates in the root's `vendor`, in
    /// sorted order.
    pub(crate) fn rust_sources(&self) -> Result<Vec<PathBuf>, FilesError> {
        self.sources(|relative| {
            relative.extension().is_some_and(|found| found == "rs")
                && !relative.starts_with("vendor")
        })
    }

    /// Every file below the root whose path relative to it `wanted` admits,
    /// skipping `target`, `node_modules` and hidden directories, in sorted
    /// order.
    pub(crate) fn sources(
        &self,
        wanted: impl Fn(&Path) -> bool,
    ) -> Result<Vec<PathBuf>, FilesError> {
        let mut pending = vec![self.0.clone()];
        let mut sources = Vec::new();
        while let Some(directory) = pending.pop() {
            let unreadable = |source| FilesError::Unreadable {
                path: directory.clone(),
                source,
            };
            for entry in std::fs::read_dir(&directory).map_err(unreadable)? {
                let entry = entry.map_err(unreadable)?;
                let kind = entry.file_type().map_err(unreadable)?;
                let path = entry.path();
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if kind.is_dir()
                    && name != "target"
                    && name != "node_modules"
                    && !name.starts_with('.')
                {
                    pending.push(path);
                } else if kind.is_file() && wanted(self.relative(&path)) {
                    sources.push(path);
                }
            }
        }
        sources.sort();
        Ok(sources)
    }

    /// `path` relative to the root, for reports.
    pub(crate) fn relative<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.0).unwrap_or(path)
    }

    /// `path` relative to the root, as text for reports.
    pub(crate) fn display(&self, path: &Path) -> String {
        self.relative(path).display().to_string()
    }
}

pub(crate) fn read(path: &Path) -> Result<String, FilesError> {
    std::fs::read_to_string(path).map_err(|source| FilesError::Unreadable {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn canonical(path: &Path) -> Result<PathBuf, FilesError> {
    path.canonicalize()
        .map_err(|source| FilesError::Unreadable {
            path: path.to_path_buf(),
            source,
        })
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum FilesError {
    #[error("cannot read {}", .path.display())]
    Unreadable {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl FilesError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Unreadable { .. } => "xtask::files::unreadable",
        }
    }
}
