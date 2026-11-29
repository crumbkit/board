//! `board id find`: the paths that hold each record id
//! (docs/architecture/records/ids.md).

use std::path::Path;

use board_model::{RecordId, Source};
use board_ops::Board;
use clap::Subcommand;

use crate::render::{self, Printer};
use crate::report::Output;

/// `board id --help` after its options.
pub(super) const HELP: &str = "\
A record's id is its `$id`: 26 lowercase Crockford base32 characters that
Board gives the record at its first write in a board whose ids are on, and
that it keeps when the record is rewritten, moved in one put --batch or
renamed with git mv. `board get --json` prints it as `id`.

Examples:
  board id find 01h8xgjwbwbkphmq0aqfj1kzy6";

#[derive(Debug, Subcommand)]
pub(crate) enum IdCommand {
    /// Print the path of each record that holds each id.
    #[command(after_help = "\
Finds each id in this board's working tree through the index, so a record
renamed or moved is found at its path now. An id no record holds prints
`<id> not found`, and the run still exits 0. Two paths that hold one id are
both printed, and `board check` reports each as board::id::duplicate.

--json prints board/id-find-report/v2: `found` holds each id asked, in
order and once, with its `paths`.

Examples:
  board id find 01h8xgjwbwbkphmq0aqfj1kzy6
  board id find 01h8xgjwbwbkphmq0aqfj1kzy6 02j4mzq9c3v8t6r1x0b5n7w2ka --json")]
    Find {
        /// Each id to find, such as 01h8xgjwbwbkphmq0aqfj1kzy6.
        #[arg(required = true, value_parser = id)]
        ids: Vec<RecordId>,
    },
}

/// An id argument, or why it is not one.
fn id(text: &str) -> Result<RecordId, String> {
    text.parse()
        .map_err(|error: board_model::IdError| error.to_string())
}

/// Runs `command` against `board`, reading the index kept under `cache`.
pub(super) fn run(
    board: &Board,
    printer: Printer,
    cache: Option<&Path>,
    command: IdCommand,
) -> Output {
    match command {
        IdCommand::Find { ids } => match board.locate_ids(&ids, &Source::WorkingTree, cache) {
            Ok(located) => render::id_find(printer, &located),
            Err(error) => render::refused(printer, error.refusal()),
        },
    }
}
