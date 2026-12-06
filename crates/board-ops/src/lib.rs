//! Every operation as a typed function that returns its report
//! (docs/architecture.md, Commands). `board-cli` only parses arguments,
//! reads configuration and prints.

pub mod agent;
mod alias;
mod attachment;
mod board;
mod call;
mod check;
mod checkout;
mod enable;
pub mod foreign;
mod get_note;
pub mod gitleaks;
mod guard;
mod history;
mod host;
mod id;
mod index;
mod init;
mod known;
mod machine;
mod mount;
mod plugins;
mod put;
mod query;
mod read;
mod refresh;
mod refs;
pub mod repo;
mod search;
mod snapshot;
pub mod starlark;
mod sync;
mod trace;
mod types;
mod verdict;
mod version;

pub use board_index::{
    Budget, Fallback, Unmarked, kept_reached, scratch_directory, source_name, take_unmarked,
};

pub use crate::attachment::{FetchError, MAX_INLINE_BYTES};
pub use crate::board::{Backend, Board, Config, OpenError, StartedIn, Store};
pub use crate::check::{CheckError, CheckReport, Checked, Detail};
pub use crate::checkout::Refused as CheckoutRefused;
pub use crate::enable::{EnableError, EnableReport, Kept};
pub use crate::get_note::{Asked, Beside, GetNote};
pub use crate::guard::{Asker, EffectError};
pub use crate::history::{At, LogReport};
pub use crate::host::{
    BuiltIn, Elsewhere, Host, Limit, Origin, Plugin, PluginError, Reshaped, Run, Settings,
    Variables, literal,
};
pub use crate::id::{IDS_SINCE, IdRefused, Located, board_id_at};
pub use crate::index::{RefreshError, Refreshed};
pub use crate::init::{InitError, InitReport, PERSONAL_PLUGINS, init};
pub use crate::known::{
    KnownBoards, MountsAt, Naming, Prefix, enabling, entered, open, open_at, unopened,
};
pub use crate::machine::{
    MACHINE_FILE, MACHINE_VARIABLE, machine, machine_in, machine_label, printed_by,
};
pub use crate::mount::{MountError, MountUpdateReport, quoted};
pub use crate::plugins::{
    CallFailed, Found, PluginEntry, PluginFindReport, PluginListReport, PluginState, Plugins,
    SchemaProblem,
};
pub use crate::put::{
    Bulk, Credential, Credentials, Derive, Dropped, Expect, Fill, MAX_BATCH_LINES, MAX_LISTED,
    Mended, Mending, Mends, Named, PluginTrailer, PutError, PutReport, Redacted, Referrer,
    Referrers, Refused, Removed, Removing, Unmatched, Vars, With, Written, folder_text,
    shown_output,
};
pub use crate::query::{DEFAULT_LIMIT, MAX_LIMIT, QueryError, QueryReport};
pub use crate::read::{GetReport, Listed, LsReport, ReadError};
pub use crate::refresh::{NEEDED_LISTED, Needed, RefreshFailed};
pub use crate::refs::{Absent, Fielded, Incoming, Missing, Outgoing, RefsError, RefsReport};
pub use crate::search::{
    Cursor, Hit, SEARCH_LIMIT, SEARCH_MAX, SearchReport, Statement, TITLE_CHARS, compile,
};
pub use crate::starlark::{Folder, Offered, Shipped, Starlark, run_shipped};
pub use crate::sync::{BeforePush, Conflicted, Guard, Pushing, SyncError, Synced};
pub use crate::trace::{Phase, Trace};
pub use crate::types::TypeError;
pub use crate::verdict::{Fault, SchemaFound};
pub use crate::version::{
    MinBoard, Version, declare_build, running_release, take_undated_gate_notes,
};
pub use board_tree::LOCK_WAIT;

#[cfg(test)]
mod tests;
