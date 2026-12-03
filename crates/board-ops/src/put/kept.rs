//! What a put keeps: the board's id, and each file under `bypasses/`, which
//! is written once. A put that would overwrite a file under `bypasses/`, or
//! a removal of one, is refused as `board::put::written_once`, so Board
//! never edits or erases the record of a bypass. It guards writes through
//! Board only: git and a text editor can still change the files, and git
//! history keeps what they held.

use board_model::{Code, ObjectId};

use super::{Prepared, PutError, Removal};
use crate::Board;

/// Refuses, by its index among `prepared` then `removed`, each write that
/// would change the board's id ([`Board::keep_board_id`]) and each that
/// would overwrite or remove a file under [`FOLDER`] ([`once`]).
pub(super) fn refused(
    board: &Board,
    prepared: &[Prepared],
    previous: &[Option<ObjectId>],
    removed: &[Removal],
) -> Result<(), Vec<(usize, PutError)>> {
    board.keep_board_id(prepared, removed)?;
    once(prepared, previous, removed)
}

/// The folder, in the working tree, whose files are written once.
const FOLDER: &str = "bypasses/";

/// Refuses, by its index among `prepared` then `removed`, each write over
/// a file under [`FOLDER`] that `previous` says exists, and each removal of
/// one. It runs under the put's lock, after every expect was compared.
fn once(
    prepared: &[Prepared],
    previous: &[Option<ObjectId>],
    removed: &[Removal],
) -> Result<(), Vec<(usize, PutError)>> {
    let overwrites = (prepared.iter().zip(previous).enumerate())
        .filter(|(_, (item, held))| held.is_some() && item.target.path.starts_with(FOLDER))
        .map(|(at, (item, _))| (at, written_once(&item.path.to_string(), "overwrite")));
    let removals = (removed.iter().enumerate())
        .filter(|(_, removal)| removal.file.starts_with(FOLDER))
        .map(|(at, removal)| {
            (
                prepared.len() + at,
                written_once(&removal.path.to_string(), "remove"),
            )
        });
    let refused: Vec<_> = overwrites.chain(removals).collect();
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused)
    }
}

/// `board::put::written_once` for a write that would `verb` the record at
/// `path`.
fn written_once(path: &str, verb: &str) -> PutError {
    PutError::Line {
        code: Code::PutWrittenOnce,
        reason: format!(
            "{path} is the record of a bypass, which is written once, so this write would \
             {verb} it and nothing is written; a new bypass is a new record"
        ),
    }
}
