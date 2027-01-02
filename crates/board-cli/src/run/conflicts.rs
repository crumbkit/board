//! `board conflicts`: list and clear `board/conflict/v1` receipts under
//! `/conflicts/` (docs/architecture/writes/merging/conflicts.md).

use board_ops::conflicts::Selection;
use board_ops::{Board, LOCK_WAIT, MAX_LIMIT, Prefix};
use clap::{ArgGroup, Subcommand};

use super::{Given, Page, read};
use crate::render::{self, Printer};
use crate::report::Output;
use crate::values::message;

/// `board conflicts --help` after its options.
pub(super) const HELP: &str = "\
Sync writes a board/conflict/v1 record under /conflicts/ when a merge
cannot keep both sides. `conflicts list` shows the records currently on
disk, and `conflicts clear` removes them in one commit.

Examples:
  board conflicts list
  board conflicts list --path repos/notes-personal.json
  board conflicts clear /conflicts/0f14374bc78834904587dfc82bcdfad5b6a13610
  board conflicts clear --path repos/notes-personal.json
  board conflicts clear --all";

#[derive(Debug, Subcommand)]
pub(crate) enum ConflictsCommand {
    /// List sync conflict records under /conflicts/.
    #[command(after_help = "\
Each line is `<PATH> <KIND> kept=<KEPT> <RECORD>`: the conflicted file's
path, the conflict kind, which side was kept, and the conflict record's
logical path. --path filters to records targeting that file.

Examples:
  board conflicts list
  board conflicts list --path repos/notes-personal.json
  board conflicts list --all --json")]
    List {
        /// List only conflict records targeting this file path, such as repos/notes-personal.json.
        #[arg(long, value_name = "PATH")]
        path: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Remove sync conflict records in one commit.
    #[command(
        group = ArgGroup::new("selection")
            .required(true)
            .multiple(false)
            .args(["records", "path", "all"]),
        after_help = "\
Removes the chosen board/conflict/v1 records in one commit through Board's
normal write path, checking each record's blob under the board lock. Pass
one or more conflict record paths, --path for every record targeting a
file, or --all for every conflict record under /conflicts/.

Examples:
  board conflicts clear /conflicts/0f14374bc78834904587dfc82bcdfad5b6a13610
  board conflicts clear --path repos/notes-personal.json
  board conflicts clear --all
  board conflicts clear --all -m 'Clear stale sync conflict receipts'")]
    Clear {
        /// Each conflict record's logical path, such as /conflicts/0f14374bc78834904587dfc82bcdfad5b6a13610.
        #[arg(value_name = "RECORD", num_args = 1..=MAX_LIMIT)]
        records: Vec<Given>,
        /// Clear every conflict record targeting this file path, such as repos/notes-personal.json.
        #[arg(long, value_name = "PATH")]
        path: Option<String>,
        /// Clear every conflict record under /conflicts/.
        #[arg(long)]
        all: bool,
        /// The commit message.
        #[arg(short = 'm', long, value_name = "TEXT", value_parser = message)]
        message: Option<String>,
    },
}

/// Runs `command` against `board`, reading record paths from `prefix`.
pub(super) fn run(
    board: &Board,
    printer: Printer,
    prefix: Option<&Prefix>,
    command: ConflictsCommand,
) -> Output {
    match command {
        ConflictsCommand::List { path, page } => match board.conflicts_list(path.as_deref()) {
            Ok(listed) => render::conflicts_list(printer, &listed, &page),
            Err(error) => render::refused(printer, error.refusal()),
        },
        ConflictsCommand::Clear {
            records,
            path,
            all,
            message,
        } => {
            let selection = if all {
                Selection::All
            } else if let Some(target) = path {
                Selection::Target(target)
            } else {
                let parsed: Result<Vec<_>, _> = (records.iter())
                    .map(|record| read(prefix, record, "conflicts clear"))
                    .collect();
                match parsed {
                    Ok(paths) => Selection::Records(paths),
                    Err(refusal) => return render::refused(printer, *refusal),
                }
            };
            match board.conflicts_clear(&selection, message.as_deref(), LOCK_WAIT) {
                Ok(cleared) => render::conflicts_clear(printer, &cleared),
                Err(error) => render::refused(printer, error.refusal()),
            }
        }
    }
}
