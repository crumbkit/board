//! `board foreign`: the foreign ref a record in a mount stores to name a
//! target outside that mount, the state of each target, and marking a
//! target seen (docs/architecture/records/foreign.md).

use std::time::SystemTime;

use board_model::utc_seconds;
use board_ops::{Board, MAX_LIMIT, Prefix};
use clap::Subcommand;

use super::{Given, Page, read};
use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;

/// `board foreign --help` after its options.
pub(super) const HELP: &str = "\
A foreign ref, board/foreign/v1 at /foreign/<slug> in a mount's tree,
keeps a target's URI and blob; a read says same, changed, missing or
unreachable.

Examples:
  board foreign add /projects/board --into /notes/tasks/fix
  board foreign list --changed
  board foreign seen /notes/foreign/board-1a2b3c4d";

#[derive(Debug, Subcommand)]
pub(crate) enum ForeignCommand {
    /// Make a foreign ref to a target outside a record's tree.
    #[command(after_help = "\
Prints the path the record at --into stores for the target: a foreign
ref's path in the record's tree when the record is in a mount and the
target is outside it, or else the target's path as that tree names it.
It writes the foreign ref through put with --expect none, once; when it
is there already, or none is needed, it writes nothing.

Examples:
  board foreign add /projects/board --into /notes/tasks/fix
  board foreign add /notes/plan.md --into /notes/tasks/fix --json")]
    Add {
        /// The record or file referred to, such as /projects/board.
        target: Given,
        /// Where the referring record is, or will be, such as /notes/tasks/fix.
        #[arg(long, value_name = "PATH")]
        into: Given,
    },
    /// List foreign refs and the state of each target.
    #[command(after_help = "\
Each line is `<state> <path> <target> at <path or -> seen <time>`: the
state of the target now, the foreign ref's path, the target's board URI,
the target's path as this board names it, and when the ref's blob was
recorded. --changed lists only the refs whose target changed.

Examples:
  board foreign list
  board foreign list /notes --changed --json")]
    List {
        /// List only the foreign refs under this folder, such as /notes.
        folder: Option<Given>,
        /// List only the foreign refs whose target changed.
        #[arg(long)]
        changed: bool,
        #[command(flatten)]
        page: Page,
    },
    /// Record each target's blob now.
    #[command(after_help = "\
Writes every changed ref in one commit that expects each as it was read.
A ref whose target is unchanged is left as it is. A path that is not a
foreign ref, or whose target is missing or unreachable, is refused and
the others are written; the exit code is then 1.

Examples:
  board foreign seen /notes/foreign/board-1a2b3c4d
  board foreign seen /notes/foreign/board-1a2b3c4d /notes/foreign/plan-9f8e7d6c --json")]
    Seen {
        /// Each foreign ref's path, such as /notes/foreign/board-1a2b3c4d.
        #[arg(required = true, value_name = "PATH", num_args = 1..=MAX_LIMIT)]
        paths: Vec<Given>,
    },
}

/// Runs `command` against `board`, reading each path from `prefix` and
/// finding other boards through the known boards `context` names.
pub(super) fn run(
    board: &Board,
    printer: Printer,
    context: &Context,
    prefix: Option<&Prefix>,
    command: ForeignCommand,
) -> Output {
    let known = match context.known() {
        Ok(known) => known,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    let mut foreign = board.foreign(Some(&known), context.cache.as_deref());
    let now = utc_seconds(SystemTime::now());
    match command {
        ForeignCommand::Add { target, into } => {
            let read_both = read(prefix, &target, "foreign add")
                .and_then(|target| Ok((target, read(prefix, &into, "foreign add")?)));
            let (target, into) = match read_both {
                Ok(both) => both,
                Err(refusal) => return render::refused(printer, *refusal),
            };
            match foreign.add(&target, &into, &now) {
                Ok(added) => render::foreign_add(printer, &added, &into),
                Err(error) => render::refused(printer, error.refusal()),
            }
        }
        ForeignCommand::List {
            folder,
            changed,
            page,
        } => {
            let folder = folder.map(|folder| read(prefix, &folder, "foreign list"));
            let folder = match folder.transpose() {
                Ok(folder) => folder,
                Err(refusal) => return render::refused(printer, *refusal),
            };
            match foreign.list(folder.as_ref(), changed) {
                Ok(listed) => render::foreign_list(printer, &listed, &page),
                Err(error) => render::refused(printer, error.refusal()),
            }
        }
        ForeignCommand::Seen { paths } => {
            let read_all: Result<Vec<_>, _> = (paths.iter())
                .map(|path| read(prefix, path, "foreign seen"))
                .collect();
            let paths = match read_all {
                Ok(paths) => paths,
                Err(refusal) => return render::refused(printer, *refusal),
            };
            match foreign.seen(&paths, &now) {
                Ok(seen) => render::foreign_seen(printer, &paths, &seen),
                Err(error) => render::refused(printer, error.refusal()),
            }
        }
    }
}
