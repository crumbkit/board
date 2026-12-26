//! `board rm`: its arguments and the removal they ask for.

use std::path::Path;
use std::time::Duration;

use board_ops::{Board, Expect, Referrers};

use super::{Given, Prefix};
use crate::render::{self, Printer};
use crate::report::Output;
use crate::values::{expect, message, removing, unmatched};

/// `rm`'s arguments.
#[derive(Debug, clap::Args)]
pub(crate) struct Removal {
    /// The file's logical path, such as /tasks/a, or a from /tasks; a JSON file's leaves out .json.
    path: Given,
    /// The blob the file must hold.
    #[arg(long, value_parser = expect)]
    expect: Option<Expect>,
    /// Remove every file beneath a directory.
    #[arg(short = 'r', long, conflicts_with = "expect")]
    recursive: bool,
    /// Report a path that names nothing as absent.
    #[arg(long)]
    ignore_unmatch: bool,
    /// Remove a record other records name.
    ///
    /// Without this flag, rm refuses with `board::rm::referenced` when a typed reference field
    /// outside the removal names a path it removes. With it, rm removes without looking, and
    /// board check then reports each reference as `board::ref::dangling`.
    #[arg(long)]
    leave_dangling: bool,
    /// The commit message.
    ///
    /// The removal's commit takes this message as written. Without it, the message is
    /// `board rm <PATH>`, or `board rm -r <PATH>` with -r.
    #[arg(short = 'm', long, value_name = "TEXT", value_parser = message)]
    message: Option<String>,
    /// How long to wait for the board's lock, with a unit: 500ms, 30s, 2m or 1h.
    #[arg(long, value_name = "DURATION", value_parser = crumbkit::parse_duration, default_value = "5s")]
    wait: Duration,
}

impl Removal {
    /// The path as given.
    pub(super) fn path(&self) -> &Given {
        &self.path
    }
}

/// Removes what `asked` names, read from `prefix`, and reports it. It
/// finds the records that still name what it removes through the index
/// kept under `cache`.
pub(crate) fn remove(
    board: &Board,
    printer: Printer,
    (prefix, cache): (Option<&Prefix>, Option<&Path>),
    asked: Removal,
) -> Output {
    let Removal {
        path,
        expect,
        recursive,
        ignore_unmatch,
        leave_dangling,
        message,
        wait,
    } = asked;
    let path = match crate::run::file_path(prefix, &path, "rm", recursive) {
        Ok(path) => path,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    let (removing, unmatched) = (removing(recursive, expect), unmatched(ignore_unmatch));
    let referrers = if leave_dangling {
        Referrers::LeaveDangling
    } else {
        Referrers::Check(cache)
    };
    let message = message.as_deref();
    match board.remove_waiting(&path, removing, unmatched, referrers, message, wait) {
        Ok(report) => render::put(printer, &report, None),
        Err(error) => render::refused(printer, error.refusal()),
    }
}
