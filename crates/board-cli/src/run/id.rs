//! `board id find`: the paths that hold each record id
//! (docs/architecture/records/ids.md); and `board id board`: the board's
//! own id (docs/architecture/records/ids/board.md).

use std::path::Path;

use board_model::{RecordId, Source};
use board_ops::{Board, BoardIdReport};
use clap::Subcommand;
use crumbkit::Document;
use serde_json::json;

use crate::render::{self, Answer, Printer};
use crate::report::Output;

/// What `board id board` prints.
pub(crate) const ID_BOARD: Document<Answer> = Document::new(
    "board",
    "id-board-report",
    1,
    "The board's own id, or null when it holds none, and whether this run wrote it.",
);

/// `board id --help` after its options.
pub(super) const HELP: &str = "\
A record's id is its `$id`: 26 lowercase Crockford base32 characters that
Board gives the record at its first write in a board whose ids are on, and
that it keeps when the record is rewritten, moved in one put --batch or
renamed with git mv. `board get --json` prints it as `id`.

A board has its own id too, in `min_board` in .board/board.json, which
`board id board` prints.

Examples:
  board id find 01h8xgjwbwbkphmq0aqfj1kzy6
  board id board";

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
    /// Print this board's own id, or say it holds none.
    #[command(after_help = "\
A board's id is 26 lowercase Crockford base32 characters, held as
`board_id` in `min_board` in .board/board.json. `board init` and
`board upgrade apply` write it, and it never changes: a put that drops or
changes it is refused with board::config::board_id_changed. A board with
no id prints that it has none, and the run still exits 0.

--apply is for repair, such as a board an older Board made: it writes a
fresh id only when the board holds none, in one commit.

--json prints board/id-board-report/v1: `board_id` is the id or null, and
`written` says whether this run wrote it.

Examples:
  board id board
  board id board --apply
  board id board --json")]
    Board {
        /// Write a fresh id when the board holds none; a board that holds one keeps it.
        #[arg(long)]
        apply: bool,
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
        IdCommand::Board { apply: false } => {
            let report = BoardIdReport {
                board_id: board.board_id().cloned(),
                written: false,
            };
            board_report(printer, &report)
        }
        IdCommand::Board { apply: true } => match board.give_board_id() {
            Ok(report) => board_report(printer, &report),
            Err(error) => render::refused(printer, error.refusal()),
        },
    }
}

/// `id board`: the id on a line, or a line saying the board holds none.
fn board_report(printer: Printer, report: &BoardIdReport) -> Output {
    let id = report.board_id.as_ref().map(ToString::to_string);
    let text = match &id {
        Some(id) => format!("{id}\n"),
        None => "this board holds no board id; `board id board --apply` writes one\n".to_owned(),
    };
    let value = json!({"board_id": id, "written": report.written});
    printer.print(ID_BOARD, Ok(render::said(value, text)))
}
