//! Every operation as a typed function that returns its report
//! (docs/architecture.md, Commands). `board-cli` only parses arguments,
//! reads configuration and prints.

mod about;
pub mod agent;
mod alias;
mod attachment;
mod board;
mod call;
mod check;
mod checkout;
mod effects;
mod enable;
mod get_note;
pub mod gitleaks;
mod history;
mod host;
mod id;
mod index;
mod init;
mod known;
mod machine;
mod mount;
mod placing;
mod plugins;
mod put;
mod query;
mod read;
mod refs;
pub mod repo;
mod search;
pub mod signed_rounds;
mod snapshot;
pub mod starlark;
mod sync;
mod trace;
mod types;
mod ui;
mod upgrade;
mod verdict;
mod version;

pub use board_index::{
    Budget, Fallback, Timings, Unmarked, append_timing, kept_reached, read_timings,
    scratch_directory, source_name, stamp_timing, take_unmarked, timing_stamped,
};

pub use crate::about::{ABOUT_ROWS, AboutReport, NEAREST, Resolved, Row, Section, SectionRows};
pub use crate::attachment::{FetchError, MAX_INLINE_BYTES};
pub use crate::board::{Backend, Board, Config, OpenError, StartedIn, Store};
pub use crate::check::{CheckError, CheckReport, Checked, Detail};
pub use crate::checkout::Refused as CheckoutRefused;
pub use crate::effects::{
    AnswerReport, Asker, DecideReport, EffectError, OwnerWriteError, Shown, SignOrderError,
    Signing, VerifyOrderError, answer,
};
pub use crate::enable::{EnableError, EnableReport, Kept};
pub use crate::get_note::{Asked, Beside, GetNote};
pub use crate::history::{At, LogReport};
pub use crate::host::{
    BuiltIn, Elsewhere, Host, Limit, Origin, Plugin, PluginError, Reshaped, Run, Settings,
    Variables, literal,
};
pub use crate::id::{BoardIdReport, IDS_SINCE, IdRefused, Located, board_id_at};
pub use crate::index::{RefreshError, Refreshed};
pub use crate::init::{InitError, InitReport, PERSONAL_PLUGINS, init};
pub use crate::known::{
    KnownBoards, MountsAt, Naming, Prefix, asker, enabling, entered, open, open_at, unopened,
    uri_of,
};
pub use crate::machine::{
    MACHINE_FILE, MACHINE_VARIABLE, machine, machine_in, machine_label, printed_by,
};
pub use crate::mount::{MountError, MountUpdateReport, quoted};
pub use crate::placing::{Placed, WhereError, WhereReport};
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
pub use crate::refs::{Absent, Fielded, Incoming, Missing, Outgoing, RefsError, RefsReport};
pub use crate::search::{
    Cursor, Hit, SEARCH_LIMIT, SEARCH_MAX, SearchReport, Statement, TITLE_CHARS, compile,
};
pub use crate::starlark::{Offered, Shipped, Starlark, run_shipped};
pub use crate::sync::{BeforePush, Conflicted, Guard, Pushing, SyncError, Synced};
pub use crate::trace::{Phase, Trace};
pub use crate::types::TypeError;
pub use crate::ui::{BindingError, Drawn, Failed, Page, PageError};
pub use crate::upgrade::{
    Applied, Applying, BREW_STEP, Behind, MachineState, Note, RELEASE_ROWS, RELEASES_URL, Release,
    ReleaseRow, SchemaState, Step, UpgradeCheck, UpgradeError, newest_release,
};
pub use crate::verdict::{Fault, SchemaFound};
pub use crate::version::{
    MinBoard, Version, declare_build, running_release, take_undated_gate_notes,
};
pub use board_tree::LOCK_WAIT;

#[cfg(test)]
mod tests;
