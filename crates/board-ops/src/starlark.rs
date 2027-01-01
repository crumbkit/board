//! A plugin's starlark code (docs/plugins/starlark.md): shipped in the
//! binary by a built-in plugin, such as a shipped folder, or held in a board as a `board/plugin/v1`
//! record at `/plugins/<name>/plugin` beside its source at
//! `/plugins/<name>/main.star`. board-plugin-runtime runs it; this module
//! finds it, gives it a host, and commits what it queued.

mod commands;
mod confine;
mod dynamic;
mod folder;
mod hosting;
mod listed;
mod load;
mod programs;
mod record;
mod run;
mod served;

pub use commands::{CodeChecked, CodeRan, Copied, StarlarkPlugin};
pub use dynamic::{DynamicCode, DynamicFolder, FolderError, FolderSource};
pub(crate) use dynamic::{check_restricted_manifest, load_folder, load_git_folder};
pub use folder::Folder;
pub use hosting::Hosting;
pub use listed::Starlark;
pub(crate) use listed::resolved_codes;
pub use load::{
    Loaded, Origin as CodeOrigin, Shipped, in_board, record_path, shipped_code, source_path, writes,
};
pub(crate) use load::{shipped_blob, unrun_copy};
pub use record::{Capability as CodeCapability, PluginRecord};
pub(crate) use run::MOUNTS;
pub use run::{Offered, Ran, run, run_shipped};
#[cfg(test)]
pub(crate) use served::records_sql;

#[cfg(test)]
mod tests;
