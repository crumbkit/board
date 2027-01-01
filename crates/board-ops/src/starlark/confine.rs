//! Symlink confinement and pinned git-tree reads for dynamic Starlark plugin
//! folders:
//! - [`FolderSource::BoardLocal`] and [`FolderSource::MountedPack`] strictly
//!   reject symlinks on every path component inside the plugin folder.
//! - [`FolderSource::UserGlobal`] allows the user plugins root (e.g.
//!   `~/.config/board/plugins -> ~/Code/dotfiles/board/plugins`) and the plugin
//!   folder itself to be symlinks, then confines every read inside the plugin
//!   folder's canonicalized root.
//! - [`GitFolder`] reads files directly from a pinned git commit's tree via
//!   `board-tree`, never touching any working tree on disk, and refuses any
//!   git symlink entry (`0o120000`) inside the plugin directory.

use std::io::{ErrorKind, Read as _};
use std::path::{Component, Path, PathBuf};

use board_model::{MAX_RECORD_BYTES, ObjectId};
use board_tree::{Repository, TreeEntryKind};

use super::dynamic::{FolderError, FolderSource};

/// Maximum bytes read for a Starlark source file (`main.star` or sibling
/// `*.star`), matching `board_plugin_runtime::Limits::default().source_bytes`.
const MAX_STARLARK_BYTES: usize = 256 << 10;

/// Fail-closed recursion limits for recursive symlink scans inside plugin
/// folders.
const MAX_SCAN_DEPTH: usize = 32;
const MAX_SCAN_ENTRIES: usize = 2048;

/// File-reading interface shared by filesystem ([`Confined`]) and pinned
/// git-tree ([`GitFolder`]) plugin loaders.
pub(super) trait FolderReader {
    fn has_file(&self, rel: &Path) -> Result<bool, FolderError>;
    fn read_bytes(&self, rel: &Path) -> Result<Option<Vec<u8>>, FolderError>;
    fn read_string(&self, rel: &Path) -> Result<Option<String>, FolderError>;
    fn sibling_stars(&self) -> Result<Vec<(String, String)>, FolderError>;
    fn reject_symlinks(&self) -> Result<(), FolderError> {
        Ok(())
    }
}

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
            FolderSource::BoardLocal | FolderSource::MountedPack => {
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
                    FolderSource::BoardLocal | FolderSource::MountedPack => {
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
            FolderSource::BoardLocal | FolderSource::MountedPack => {
                Ok(meta.file_type().is_file().then_some(current))
            }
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

    /// Reads up to `max_bytes` from the confined file at `rel`, checking
    /// file metadata size before reading and capping the stream at
    /// `max_bytes + 1` bytes. Returns `Ok(None)` when absent.
    fn read_limited(&self, rel: &Path, max_bytes: usize) -> Result<Option<Vec<u8>>, FolderError> {
        let Some(path) = self.check_file(rel)? else {
            return Ok(None);
        };
        let file = std::fs::File::open(&path).map_err(|error| FolderError::Read {
            path: path.display().to_string(),
            why: error.to_string(),
        })?;
        let meta = file.metadata().map_err(|error| FolderError::Read {
            path: path.display().to_string(),
            why: error.to_string(),
        })?;
        if meta.len() > max_bytes as u64 {
            return Err(FolderError::Read {
                path: path.display().to_string(),
                why: format!("exceeds {max_bytes} byte limit"),
            });
        }
        let mut bytes = Vec::new();
        file.take(max_bytes as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| FolderError::Read {
                path: path.display().to_string(),
                why: error.to_string(),
            })?;
        if bytes.len() > max_bytes {
            return Err(FolderError::Read {
                path: path.display().to_string(),
                why: format!("exceeds {max_bytes} byte limit"),
            });
        }
        Ok(Some(bytes))
    }

    /// Reads raw bytes (up to [`MAX_RECORD_BYTES`]) from the confined file at
    /// `rel`, or `Ok(None)` when absent.
    pub(super) fn read_bytes(&self, rel: &Path) -> Result<Option<Vec<u8>>, FolderError> {
        self.read_limited(rel, MAX_RECORD_BYTES)
    }

    /// Reads UTF-8 Starlark source (up to [`MAX_STARLARK_BYTES`]) from the
    /// confined file at `rel`, or `Ok(None)` when absent.
    pub(super) fn read_string(&self, rel: &Path) -> Result<Option<String>, FolderError> {
        let Some(bytes) = self.read_limited(rel, MAX_STARLARK_BYTES)? else {
            return Ok(None);
        };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|error| FolderError::Read {
                path: self.root.join(rel).display().to_string(),
                why: error.to_string(),
            })
    }

    /// Reads all sibling `*.star` modules (excluding `main.star`) in sorted name
    /// order, enforcing symlink confinement and [`MAX_STARLARK_BYTES`] on every
    /// entry.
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

    /// Recursively scans a working-tree [`FolderSource::MountedPack`] plugin
    /// folder and fails closed on any symlink or when depth/entry limits are
    /// exceeded, matching [`GitFolder::reject_symlinks`].
    fn reject_symlinks(&self) -> Result<(), FolderError> {
        if self.source != FolderSource::MountedPack {
            return Ok(());
        }
        let mut stack = vec![(self.root.clone(), 0usize)];
        let mut seen = 0usize;
        while let Some((dir, depth)) = stack.pop() {
            let entries = std::fs::read_dir(&dir).map_err(|error| FolderError::Read {
                path: dir.display().to_string(),
                why: error.to_string(),
            })?;
            for entry in entries {
                let entry = entry.map_err(|error| FolderError::Read {
                    path: dir.display().to_string(),
                    why: error.to_string(),
                })?;
                seen += 1;
                if seen > MAX_SCAN_ENTRIES {
                    return Err(FolderError::Read {
                        path: dir.display().to_string(),
                        why: format!("plugin folder exceeds {MAX_SCAN_ENTRIES} entries"),
                    });
                }
                let path = entry.path();
                let ft = entry.file_type().map_err(|error| FolderError::Read {
                    path: path.display().to_string(),
                    why: error.to_string(),
                })?;
                if ft.is_symlink() {
                    return Err(FolderError::Symlink {
                        path: path.display().to_string(),
                    });
                }
                if ft.is_dir() {
                    if depth >= MAX_SCAN_DEPTH {
                        return Err(FolderError::Read {
                            path: path.display().to_string(),
                            why: format!(
                                "plugin folder exceeds {MAX_SCAN_DEPTH} levels of subdirectories"
                            ),
                        });
                    }
                    stack.push((path, depth + 1));
                }
            }
        }
        Ok(())
    }
}

impl FolderReader for Confined {
    fn has_file(&self, rel: &Path) -> Result<bool, FolderError> {
        Self::has_file(self, rel)
    }

    fn read_bytes(&self, rel: &Path) -> Result<Option<Vec<u8>>, FolderError> {
        Self::read_bytes(self, rel)
    }

    fn read_string(&self, rel: &Path) -> Result<Option<String>, FolderError> {
        Self::read_string(self, rel)
    }

    fn sibling_stars(&self) -> Result<Vec<(String, String)>, FolderError> {
        Self::sibling_stars(self)
    }

    fn reject_symlinks(&self) -> Result<(), FolderError> {
        Self::reject_symlinks(self)
    }
}

/// Reads a plugin folder directly from a pinned git commit's tree object,
/// never touching any working tree on disk and refusing every git symlink.
pub(super) struct GitFolder<'r> {
    repo: &'r Repository,
    tree: ObjectId,
    prefix: String,
}

impl<'r> GitFolder<'r> {
    pub(super) fn new(repo: &'r Repository, tree: ObjectId, prefix: String) -> Self {
        Self { repo, tree, prefix }
    }

    fn display(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.prefix.clone()
        } else {
            format!("{}/{rel}", self.prefix)
        }
    }

    /// Walks `rel` inside `self.tree`, refusing any non-normal component or
    /// git symlink entry along the path.
    fn lookup(&self, rel: &Path) -> Result<Option<ObjectId>, FolderError> {
        let mut current = self.tree;
        let mut built = String::new();
        let mut parts = rel.components().peekable();
        while let Some(component) = parts.next() {
            let Component::Normal(part) = component else {
                return Err(FolderError::Symlink {
                    path: self.display(&rel.to_string_lossy()),
                });
            };
            let Some(name) = part.to_str() else {
                return Ok(None);
            };
            if !built.is_empty() {
                built.push('/');
            }
            built.push_str(name);
            let entries = self
                .repo
                .list_git_tree(current)
                .map_err(|error| FolderError::Read {
                    path: self.display(&built),
                    why: error.to_string(),
                })?;
            let Some(entry) = entries.into_iter().find(|entry| entry.name == name) else {
                return Ok(None);
            };
            match entry.kind {
                TreeEntryKind::Symlink => {
                    return Err(FolderError::Symlink {
                        path: self.display(&built),
                    });
                }
                TreeEntryKind::File(blob) if parts.peek().is_none() => return Ok(Some(blob)),
                TreeEntryKind::Directory(next) if parts.peek().is_some() => current = next,
                TreeEntryKind::File(_) | TreeEntryKind::Directory(_) | TreeEntryKind::Other => {
                    return Ok(None);
                }
            }
        }
        Ok(None)
    }

    fn read_blob(
        &self,
        blob: ObjectId,
        rel: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, FolderError> {
        match self.repo.read_git_blob(blob, max_bytes) {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) => Err(FolderError::Read {
                path: self.display(rel),
                why: format!("exceeds {max_bytes} byte limit"),
            }),
            Err(error) => Err(FolderError::Read {
                path: self.display(rel),
                why: error.to_string(),
            }),
        }
    }
}

impl FolderReader for GitFolder<'_> {
    fn has_file(&self, rel: &Path) -> Result<bool, FolderError> {
        Ok(self.lookup(rel)?.is_some())
    }

    fn read_bytes(&self, rel: &Path) -> Result<Option<Vec<u8>>, FolderError> {
        let Some(blob) = self.lookup(rel)? else {
            return Ok(None);
        };
        self.read_blob(blob, &rel.to_string_lossy(), MAX_RECORD_BYTES)
            .map(Some)
    }

    fn read_string(&self, rel: &Path) -> Result<Option<String>, FolderError> {
        let Some(blob) = self.lookup(rel)? else {
            return Ok(None);
        };
        let rel_str = rel.to_string_lossy();
        let bytes = self.read_blob(blob, &rel_str, MAX_STARLARK_BYTES)?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|error| FolderError::Read {
                path: self.display(&rel_str),
                why: error.to_string(),
            })
    }

    fn sibling_stars(&self) -> Result<Vec<(String, String)>, FolderError> {
        let entries = self
            .repo
            .list_git_tree(self.tree)
            .map_err(|error| FolderError::Read {
                path: self.prefix.clone(),
                why: error.to_string(),
            })?;
        let mut stars: Vec<_> = entries
            .into_iter()
            .filter(|entry| {
                entry.name != "main.star"
                    && Path::new(&entry.name)
                        .extension()
                        .is_some_and(|ext| ext == "star")
            })
            .collect();
        stars.sort_by(|a, b| a.name.cmp(&b.name));
        let mut modules = Vec::with_capacity(stars.len());
        for entry in stars {
            match entry.kind {
                TreeEntryKind::Symlink => {
                    return Err(FolderError::Symlink {
                        path: self.display(&entry.name),
                    });
                }
                TreeEntryKind::File(blob) => {
                    let bytes = self.read_blob(blob, &entry.name, MAX_STARLARK_BYTES)?;
                    let text = String::from_utf8(bytes).map_err(|error| FolderError::Read {
                        path: self.display(&entry.name),
                        why: error.to_string(),
                    })?;
                    modules.push((entry.name, text));
                }
                TreeEntryKind::Directory(_) | TreeEntryKind::Other => {}
            }
        }
        Ok(modules)
    }

    fn reject_symlinks(&self) -> Result<(), FolderError> {
        let mut stack = vec![(self.tree, String::new(), 0usize)];
        let mut seen = 0usize;
        while let Some((tree, prefix, depth)) = stack.pop() {
            let entries = self
                .repo
                .list_git_tree(tree)
                .map_err(|error| FolderError::Read {
                    path: self.display(&prefix),
                    why: error.to_string(),
                })?;
            for entry in entries {
                seen += 1;
                if seen > MAX_SCAN_ENTRIES {
                    return Err(FolderError::Read {
                        path: self.display(&prefix),
                        why: format!("plugin folder exceeds {MAX_SCAN_ENTRIES} entries"),
                    });
                }
                let rel = if prefix.is_empty() {
                    entry.name
                } else {
                    format!("{prefix}/{}", entry.name)
                };
                match entry.kind {
                    TreeEntryKind::Symlink => {
                        return Err(FolderError::Symlink {
                            path: self.display(&rel),
                        });
                    }
                    TreeEntryKind::Directory(child) => {
                        if depth >= MAX_SCAN_DEPTH {
                            return Err(FolderError::Read {
                                path: self.display(&rel),
                                why: format!(
                                    "plugin folder exceeds {MAX_SCAN_DEPTH} levels of subdirectories"
                                ),
                            });
                        }
                        stack.push((child, rel, depth + 1));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}
