//! Every read of git objects and the working tree, resolution and walking.
//! Only this crate knows that trees, links and mounts exist; everything else
//! takes Locations.

mod address;
mod git;
mod history;
mod lexical;
mod mounts;
pub mod reads;
mod repositories;
mod resolve;
mod symlink;
mod through;
mod transport;
mod tree;
mod trees;
mod walk;
mod worktree;
mod write;

#[cfg(test)]
mod tests;

pub use crate::git::{Contents, GitError, Repository, TreeEntry, TreeEntryKind, latest};
pub use crate::history::{Change, End, History, MAX_WALKED, Walk};
pub use crate::lexical::lexical;
pub use crate::mounts::{
    Cache, Choice, Crossing, Held, Matched, MountPoint, Mounted, Origin, Pin, PinError, Place,
    Probed, Reached, Scopes, head_of, in_scope, origin, within,
};
pub use crate::repositories::{Checkout, Repositories, WriteGate};
pub use crate::resolve::{
    Ancestor, Commit, InCommit, MAX_HOPS, MAX_NEAREST_LISTED, ResolveError, Resolver, Seen,
    TreeResolver, Worktree,
};
pub use crate::symlink::Refused;
pub use crate::through::{Inside, Through};
pub use crate::transport::{Deadline, GIT_DEADLINE, MAINTENANCE_WAIT, Upstream};
pub use crate::trees::{Rows, TreeRow, TreeRows, walk_stored};
pub use crate::walk::{Beneath, Entry, Link, Name, Status};
pub use crate::worktree::{
    Directories, Directory, DirectoryListing, FsMonitorReply, Item, ItemType, Known, Listings,
    Prepare, Reader, Working, discover, is_repository_root, repository_root, uncommitted,
};
pub use crate::write::outside::{store_outside, write_outside};
pub use crate::write::sync::{
    ATTEMPTS, BeforePush, Conflicted, Guard, OutgoingBlob, OutgoingCommit, OutgoingFile, PinBasis,
    PinResolution, Pushing, SyncError, SyncMode, Synced,
};
pub use crate::write::{
    Executables, LOCK_WAIT, Lock, Removes, Staged, Target, WriteError, default_blob_id,
};
