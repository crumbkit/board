//! `put`'s arguments, and how its writes are scanned.

use std::time::Duration;

use board_ops::gitleaks::Gitleaks;
use board_ops::{Credentials, Expect};

use super::Given;
use crate::config::Context;
use crate::values::{expect, var};

/// `put`'s arguments.
#[derive(Debug, clap::Args)]
pub(crate) struct Putting {
    /// Where to write: a logical path that leaves out .json, such as /tasks/a, or a, run in /tasks.
    ///
    /// At a path ending .md, stdin that is a JSON object is a record, and other stdin is the file.
    #[arg(required_unless_present_any = ["batch", "new"])]
    pub(crate) path: Option<Given>,
    /// Write at a new name in the folder PATH names, which ends in /, or in the type's folder
    ///
    /// The name is the put's UTC minute and four random hex digits, such as
    /// 20261030T1405Z-c2e1. The put never overwrites a file, and its report names the path.
    /// With no PATH, the record's schema names the folder in `x-board-folder`.
    #[arg(long, conflicts_with_all = ["expect", "batch", "file"])]
    pub(crate) new: bool,
    /// Fill {name} in the type's folder; repeatable.
    ///
    /// The value fills one path segment, so it holds no /. A later --var of the same name wins.
    #[arg(long, value_name = "NAME=VALUE", requires = "new", conflicts_with_all = ["path", "batch"], value_parser = var)]
    pub(crate) var: Vec<(String, String)>,
    /// The blob the file must hold, or `none` for a new file.
    #[arg(long, value_parser = expect)]
    pub(crate) expect: Option<Expect>,
    /// Read JSON Lines of `{path, expect}` with a record, a text or `remove: true`; apply all or none.
    ///
    /// A line `{new, record}` writes the record in the folder `new` names, as --new does. A record line at `/.board/types/<namespace>/<kind>/v<n>.schema` adds that schema and takes
    /// no expect. Schema lines are checked before the other lines, and a schema the board holds
    /// is committed if HEAD lacks it, unless a symlink holds it. Every line writes in one board: this board, or the board one mount leads to. A
    /// batch through a mount commits in the mounted board and moves the mount's pin.
    #[arg(long, conflicts_with_all = ["path", "expect"])]
    pub(crate) batch: bool,
    /// Mark the batch's commit as a bulk one, ending its message in `Board-Bulk: <REASON>`.
    ///
    /// The reason is one line of 1 to 80 characters, such as `migrate flows`, so a reader of
    /// history can tell a commit that touches many files from an edit.
    #[arg(long, value_name = "REASON", requires = "batch")]
    pub(crate) bulk: Option<String>,
    /// Write stdin as a file at a path that is its whole name, such as /notes/plan.txt.
    ///
    /// A path ending .md needs no --file.
    ///
    /// With a `store` setting, --file uploads bytes over 1 MiB or not UTF-8 under their digest and
    /// writes a board/attachment/v1 record.
    #[arg(long, conflicts_with = "batch")]
    pub(crate) file: bool,
    /// How long to wait for the board's lock, with a unit: 500ms, 30s, 2m or 1h.
    #[arg(long, value_name = "DURATION", value_parser = crumbkit::parse_duration, default_value = "5s")]
    pub(crate) wait: Duration,
    #[command(flatten)]
    pub(crate) checking: Checking,
}

/// How `put` checks a record: as given with `--strict`, after dropping
/// fields and writing what fails a check with a warning, or not at all with
/// `--as-is`.
#[derive(Debug, clap::Args)]
pub(crate) struct Checking {
    /// Drop no field, and refuse what a check would otherwise write with a warning.
    ///
    /// Without it, a field the record's schema does not name is dropped with a warning, and a record that fails its schema or has none is written with a warning and a task. Valid JSON with no `$type` is written with a warning and no task.
    #[arg(long)]
    pub(crate) strict: bool,
    /// Store stdin unchecked at PATH plus .json
    ///
    /// For a data file that is not a record. Board parses nothing, keeps every byte and field, and
    /// files no task, and the put warns with `board::put::unchecked`. Bytes that are not JSON make
    /// `board check` report the file degraded. An object with a `$type` is a record and is
    /// refused. The credential scan, the lock and the size limit still apply, nothing under
    /// `.board/` is stored, and a path through a mount is refused.
    #[arg(long, conflicts_with_all = ["strict", "file", "batch", "new"])]
    pub(crate) as_is: bool,
}

/// How this run's writes are scanned for credentials: with the gitleaks
/// the environment names, which is `board_ops::gitleaks::TRUSTED` on the
/// command line and never one found on `PATH`, in scratch directories
/// under the cache. With no cache directory every scan refuses as
/// unscanned, so nothing is written unscanned. In a test that names no
/// gitleaks, nothing is scanned.
pub(crate) fn credentials(context: &Context) -> Option<Credentials> {
    let environment = &context.environment;
    let program = environment
        .gitleaks
        .as_ref()?
        .to_string_lossy()
        .into_owned();
    let passed = [("PATH", &environment.path), ("HOME", &environment.home)];
    let variables = (passed.into_iter())
        .filter_map(|(name, value)| Some((name.to_owned(), value.clone()?)))
        .collect();
    let gitleaks = match &context.cache {
        Some(cache) => Gitleaks::new(
            program,
            variables,
            cache.join("board").join("gitleaks"),
            Gitleaks::DEADLINE,
        ),
        None => Gitleaks::without_cache(program, variables, Gitleaks::DEADLINE),
    };
    Some(Credentials { gitleaks })
}
