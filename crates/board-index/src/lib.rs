//! The disposable `SQLite` index (docs/architecture/index.md). Only this crate
//! depends on rusqlite. It stores the facts it is given and decides no
//! answer: only when to prune, and which working-tree files a walk need not
//! hash again (git's racy-clean rule). Deleting it changes no answer, only
//! speed.

mod batch;
mod decisions;
mod directories;
mod findings;
mod mark;
mod open;
mod prune;
mod query;
mod resolutions;
mod schema;
mod sets;
mod slots;
mod state;
mod store;
mod values;
mod worktree;

pub use crate::batch::Batching;
pub use crate::decisions::KeptRow;
pub use crate::mark::{Unmarked, take_unmarked};
pub use crate::open::{Fallback, Index, IndexError, Storage, location};
pub use crate::query::{Budget, Clock, Deadline, Rows, Time};
pub use crate::resolutions::{KeptReferences, Reached, kept_reached};
pub use crate::schema::INDEX_VERSION;
pub use crate::sets::Place;
pub use crate::slots::{Input, Slot};
pub use crate::state::{
    append_state, empty_directory, lock_state, remove_scratch, remove_scratch_older, remove_state,
    replace_file, scratch_directory, write_state,
};
pub use crate::store::{
    BlobFact, Decided, RefFact, Resolved, ValidationFact, View, Writer, source_name,
};
pub use crate::values::{cache, cached};
pub use crate::worktree::{StoredFacts, Worktree};
pub use crumbkit_durable::Mode;

#[cfg(test)]
mod tests;
