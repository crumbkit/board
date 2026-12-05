//! Test support shared by every module, and tests of the whole lint.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::files::Root;

/// A repository in a temporary directory. Its root is a subdirectory, so a
/// test can also write a file just outside it.
pub(crate) struct Fixture {
    _directory: TempDir,
    root: PathBuf,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        create(&root, None);
        Self {
            _directory: directory,
            root,
        }
    }

    /// Writes `text` to `relative`, which may climb out of the root with `..`.
    pub(crate) fn write(&self, relative: &str, text: &str) -> &Self {
        create(&self.root.join(relative), Some(text));
        self
    }

    pub(crate) fn path(&self) -> &Path {
        &self.root
    }

    pub(crate) fn root(&self) -> Root {
        Root::open(&self.root).unwrap()
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "test fixtures are the one writer of test files"
)]
fn create(path: &Path, text: Option<&str>) {
    match text {
        None => fs::create_dir_all(path).unwrap(),
        Some(text) => {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }
}

#[test]
fn this_repository_passes_its_own_lint() {
    let report = crate::lint(Path::new(crate::ROOT)).unwrap();
    assert!(report.passed(), "{}", crate::report::render(&report));
}
