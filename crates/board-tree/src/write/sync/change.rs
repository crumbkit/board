//! One path a checkout changes: what each commit holds there, whether a
//! person edited the file, and the executable bit it gets
//! (docs/architecture/writes/sync/checkout.md).

use board_model::ObjectId;
use gix::object::tree::EntryKind;

use super::super::Executable;
use crate::git::model_id;

/// What a commit holds at a path that is a plain file there.
#[derive(Clone, Copy)]
pub(super) struct File {
    pub(super) blob: ObjectId,
    executable: bool,
}

impl File {
    /// The file `entry` is, or `None` when it is a symlink, a submodule or
    /// nothing.
    pub(super) fn of(entry: Option<&(gix::ObjectId, EntryKind)>) -> Option<Self> {
        let (id, kind) = entry?;
        let executable = match kind {
            EntryKind::Blob => false,
            EntryKind::BlobExecutable => true,
            _ => return None,
        };
        Some(Self {
            blob: model_id(id),
            executable,
        })
    }
}

/// A working-tree file to write or remove: what the old commit and the new
/// one hold there, where `None` is no file.
pub(super) struct Change {
    pub(super) path: String,
    pub(super) was: Option<File>,
    pub(super) now: Option<File>,
    /// What each commit an earlier checkout was moving to holds there.
    pub(super) written: Vec<Option<File>>,
}

impl Change {
    /// Whether a file holding `held` was edited by a person: its bytes are
    /// neither of the blobs in the two commits nor one an earlier checkout
    /// wrote.
    pub(super) fn is_edited(&self, held: Option<ObjectId>) -> bool {
        ([self.was, self.now].iter().chain(&self.written))
            .all(|file| held != file.map(|file| file.blob))
    }

    /// The executable bit to write for `now`, the file in the new commit,
    /// over a file holding `held`. It replaces the one there when the old
    /// commit and the new one differ in it, or when the earlier checkout
    /// that wrote `held` gave it another. Otherwise a bit that is not HEAD's
    /// is a person's uncommitted change, which stays.
    pub(super) fn executable(&self, now: File, held: Option<ObjectId>) -> Executable {
        let differs = |file: &File| file.executable != now.executable;
        let wrote = |file: &File| Some(file.blob) == held && differs(file);
        Executable {
            bit: now.executable,
            replaces: self.was.as_ref().is_none_or(differs)
                || self.written.iter().flatten().any(wrote),
        }
    }
}
