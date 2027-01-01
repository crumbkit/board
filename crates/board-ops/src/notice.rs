//! The note a run gives when it builds the index from nothing
//! (docs/architecture/index.md, Building from nothing). board-ops never
//! writes stderr: the binary sets the sink that prints the note.

use std::sync::OnceLock;

use crate::board::Board;

/// What gives the note, with the count of tracked files.
static SINK: OnceLock<fn(u32)> = OnceLock::new();

/// Has `sink` give the note, with the count of files git's index tracks.
/// Only the first call sets it; a process that sets none gives no note.
pub fn on_building(sink: fn(u32)) {
    let _ = SINK.set(sink);
}

/// The count to give the note with, when the index is `empty` and
/// `tracked`, read only then, counts at least 7,000 files: about 5 s at the
/// fastest measured rate.
fn building(empty: bool, tracked: impl FnOnce() -> u32) -> Option<u32> {
    empty.then(tracked).filter(|count| *count >= 7_000)
}

impl Board {
    /// Gives the note when `empty` shows that this run builds the index from
    /// nothing.
    pub(crate) fn notice_building(&self, empty: bool) {
        if let Some(sink) = SINK.get()
            && let Some(count) = building(empty, || self.repository().tracked_files())
        {
            sink(count);
        }
    }
}

#[cfg(test)]
mod tests;
