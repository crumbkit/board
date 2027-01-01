//! Symlink confinement for dynamic Starlark plugin folders:
//! - [`FolderSource::BoardLocal`] strictly rejects symlinks on every path
//!   component inside the board's `/plugins/<name>/` tree.
//! - [`FolderSource::UserGlobal`] allows the user plugins root (e.g.
//!   `~/.config/board/plugins -> ~/Code/dotfiles/board/plugins`) and the plugin
//!   folder itself to be symlinks, then confines every read inside the plugin
//!   folder's canonicalized root.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::dynamic::{FolderError, FolderSource};

/// A validated plugin folder root ready for confined file reads.
pub(super) struct Confined {
    source: FolderSource,
    root: PathBuf,
    canonical_root: Option<PathBuf>,
}

impl Confined {
    /// Opens `directory` for confined reads from `source`. Returns `Ok(None)`
    /// when `directory` is not a directory.
    pub(super) fn open(
        directory: &Path,
        source: FolderSource,
    ) -> Result<Option<Self>, FolderError> {
        match source {
            FolderSource::BoardLocal => {
                let meta = match std::fs::symlink_metadata(directory) {
                    Ok(meta) => meta,
                    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                    Err(error) => {
                        return Err(FolderError::Read {
                            path: directory.display().to_string(),
                            why: error.to_string(),
                        });
                    }
                };
                if meta.file_type().is_symlink() {
                    return Err(FolderError::Symlink {
                        path: directory.display().to_string(),
                    });
                }
                if !meta.file_type().is_dir() {
                    return Ok(None);
                }
                Ok(Some(Self {
                    source,
                    root: directory.to_path_buf(),
                    canonical_root: None,
                }))
            }
            FolderSource::UserGlobal => {
                let canonical = match std::fs::canonicalize(directory) {
                    Ok(path) => path,
                    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                    Err(error) => {
                        return Err(FolderError::Read {
                            path: directory.display().to_string(),
                            why: error.to_string(),
                        });
                    }
                };
                if !canonical.is_dir() {
                    return Ok(None);
                }
                Ok(Some(Self {
                    source,
                    root: directory.to_path_buf(),
                    canonical_root: Some(canonical),
                }))
            }
        }
    }

    /// Validates `rel` beneath `self.root` without escaping the confinement
    /// boundary. Returns `Ok(None)` when the path does not exist or is not a
    /// regular file, and `Err(FolderError::Symlink)` on any disallowed symlink.
    fn check_file(&self, rel: &Path) -> Result<Option<PathBuf>, FolderError> {
        let mut current = self.root.clone();
        let mut last_meta = None;
        for component in rel.components() {
            let Component::Normal(part) = component else {
                return Err(FolderError::Symlink {
                    path: self.root.join(rel).display().to_string(),
                });
            };
            current.push(part);
            let meta = match std::fs::symlink_metadata(&current) {
                Ok(meta) => meta,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                Err(error) => {
                    return Err(FolderError::Read {
                        path: current.display().to_string(),
                        why: error.to_string(),
                    });
                }
            };
            if meta.file_type().is_symlink() {
                match self.source {
                    FolderSource::BoardLocal => {
                        return Err(FolderError::Symlink {
                            path: current.display().to_string(),
                        });
                    }
                    FolderSource::UserGlobal => {
                        let root = self
                            .canonical_root
                            .as_deref()
                            .expect("UserGlobal sets canonical_root");
                        let target =
                            std::fs::canonicalize(&current).map_err(|_| FolderError::Symlink {
                                path: current.display().to_string(),
                            })?;
                        if !target.starts_with(root) {
                            return Err(FolderError::Symlink {
                                path: current.display().to_string(),
                            });
                        }
                    }
                }
            }
            last_meta = Some(meta);
        }
        let Some(meta) = last_meta else {
            return Ok(None);
        };
        match self.source {
            FolderSource::BoardLocal => Ok(meta.file_type().is_file().then_some(current)),
            FolderSource::UserGlobal => {
                let root = self
                    .canonical_root
                    .as_deref()
                    .expect("UserGlobal sets canonical_root");
                let canonical =
                    std::fs::canonicalize(&current).map_err(|error| FolderError::Read {
                        path: current.display().to_string(),
                        why: error.to_string(),
                    })?;
                if !canonical.starts_with(root) {
                    return Err(FolderError::Symlink {
                        path: current.display().to_string(),
                    });
                }
                Ok(canonical.is_file().then_some(canonical))
            }
        }
    }

    /// Whether a confined regular file exists at `rel`.
    pub(super) fn has_file(&self, rel: &Path) -> Result<bool, FolderError> {
        Ok(self.check_file(rel)?.is_some())
    }

    /// Reads raw bytes from the confined file at `rel`, or `Ok(None)` when absent.
    pub(super) fn read_bytes(&self, rel: &Path) -> Result<Option<Vec<u8>>, FolderError> {
        let Some(path) = self.check_file(rel)? else {
            return Ok(None);
        };
        std::fs::read(&path)
            .map(Some)
            .map_err(|error| FolderError::Read {
                path: path.display().to_string(),
                why: error.to_string(),
            })
    }

    /// Reads UTF-8 text from the confined file at `rel`, or `Ok(None)` when absent.
    pub(super) fn read_string(&self, rel: &Path) -> Result<Option<String>, FolderError> {
        let Some(path) = self.check_file(rel)? else {
            return Ok(None);
        };
        std::fs::read_to_string(&path)
            .map(Some)
            .map_err(|error| FolderError::Read {
                path: path.display().to_string(),
                why: error.to_string(),
            })
    }

    /// Reads all sibling `*.star` modules (excluding `main.star`) in sorted name
    /// order, enforcing symlink confinement on every entry.
    pub(super) fn sibling_stars(&self) -> Result<Vec<(String, String)>, FolderError> {
        let mut names: Vec<String> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?.to_owned();
                (name != "main.star" && Path::new(&name).extension().is_some_and(|e| e == "star"))
                    .then_some(name)
            })
            .collect();
        names.sort();
        let mut modules = Vec::with_capacity(names.len());
        for name in names {
            if let Some(text) = self.read_string(Path::new(&name))? {
                modules.push((name, text));
            }
        }
        Ok(modules)
    }
}
