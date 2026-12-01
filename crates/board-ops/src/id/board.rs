//! A board's own id: drawing it, writing it once into `min_board`, reading
//! it at a board's root, and refusing a write of the configuration that
//! drops or changes it (docs/architecture/records/ids/board.md).

use std::path::Path;

use board_model::{BOARD_ID_KEY, BoardId, Code, LogicalPath, canonical_json, parse_json};
use serde_json::{Map, Value};

use crate::board::{Board, config_file, read_config};
use crate::put::{Expect, Prepared, PutError, Removal};

/// The configuration's path in a board's working tree.
const CONFIG_FILE: &str = ".board/board.json";

/// The configuration's logical path.
const CONFIG_PATH: &str = "/.board/board";

#[cfg(test)]
thread_local! {
    /// Whether this test thread's random source reads as unreadable.
    pub(crate) static RANDOM_UNREADABLE: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// A board id of 128 bits from the system's random source, or `None` when
/// it cannot be read.
pub(crate) fn draw_board_id() -> Option<BoardId> {
    #[cfg(test)]
    if RANDOM_UNREADABLE.get() {
        return None;
    }
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(BoardId::from_bytes(bytes))
}

/// The id of the board whose root is `root`, read from its configuration
/// in the working tree: none when it holds none or is no board.
pub fn board_id_at(root: &Path) -> Option<BoardId> {
    let board = Board::open(root, None).ok()?;
    board.config().board_id().cloned()
}

/// `min_board`, the value `.board/board.json` holds under that key, with
/// `id` added as its `board_id`. A version or a date written as a string
/// becomes the object's `version` or `built`, so the floor it names stays.
pub(crate) fn with_board_id(min_board: Option<&Value>, id: &BoardId) -> Value {
    let mut pair = match min_board {
        Some(Value::Object(pair)) => pair.clone(),
        Some(Value::String(text)) => {
            let key = if text.parse::<crate::version::Version>().is_ok() {
                "version"
            } else {
                "built"
            };
            Map::from_iter([(key.to_owned(), Value::String(text.clone()))])
        }
        _ => Map::new(),
    };
    pair.insert(BOARD_ID_KEY.to_owned(), Value::String(id.to_string()));
    Value::Object(pair)
}

/// The `board_id` the configuration `bytes` gives in its `min_board`, as
/// text, if it gives one.
fn given_board_id(bytes: &[u8]) -> Option<String> {
    let value = parse_json(bytes).ok()?;
    let id = value.get("min_board")?.get(BOARD_ID_KEY)?;
    Some(id.as_str().map_or_else(|| id.to_string(), str::to_owned))
}

/// `board::config::board_id_changed` for a write that gives `given` where
/// the configuration holds `held`.
fn changed(held: &BoardId, given: Option<&str>) -> PutError {
    let what = match given {
        Some(given) => format!("gives {given}"),
        None => "leaves it out".to_owned(),
    };
    PutError::Line {
        code: Code::ConfigBoardIdChanged,
        reason: format!(
            "`.board/board.json` holds the board id {held}, and this write {what}; a board's id never changes, so nothing is written"
        ),
    }
}

/// What `board id show` found or wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardIdReport {
    /// The board's id, if it holds one now.
    pub board_id: Option<BoardId>,
    /// Whether this run wrote it.
    pub written: bool,
}

impl Board {
    /// The board's id as the configuration it opened with holds it.
    pub fn board_id(&self) -> Option<&BoardId> {
        self.config().board_id()
    }

    /// Refuses, by its index among `prepared` then `removed`, each write of
    /// this board's configuration that drops or changes the board id its
    /// working tree holds. It reads the configuration under the put's lock,
    /// so the id it keeps is the one the write would replace, whichever
    /// writer sends it.
    pub(crate) fn keep_board_id(
        &self,
        prepared: &[Prepared],
        removed: &[Removal],
    ) -> Result<(), Vec<(usize, PutError)>> {
        let writes = (prepared.iter().enumerate())
            .filter(|(_, item)| item.target.path == CONFIG_FILE)
            .map(|(at, item)| (at, given_board_id(&item.canonical)));
        let deletions = (removed.iter().enumerate())
            .filter(|(_, removal)| removal.file == CONFIG_FILE)
            .map(|(at, _)| (prepared.len() + at, None));
        let touched: Vec<(usize, Option<String>)> = writes.chain(deletions).collect();
        if touched.is_empty() {
            return Ok(());
        }
        let Some(held) =
            read_config(self.repositories()).and_then(|config| config.board_id().cloned())
        else {
            return Ok(());
        };
        let refused: Vec<(usize, PutError)> = (touched.into_iter())
            .filter(|(_, given)| given.as_deref() != Some(held.as_str()))
            .map(|(at, given)| (at, changed(&held, given.as_deref())))
            .collect();
        if refused.is_empty() {
            Ok(())
        } else {
            Err(refused)
        }
    }

    /// `board id show --apply`: writes a fresh id into the configuration's
    /// `min_board` when it holds none, expecting the blob it read, and
    /// writes nothing when it holds one. It is for repair, such as a board
    /// an older Board made; `board upgrade apply` and `board init` write the
    /// id otherwise.
    pub fn give_board_id(&self) -> Result<BoardIdReport, PutError> {
        let stale = || PutError::Line {
            code: Code::PutStale,
            reason:
                "the board's .board/board.json changed or could not be read; run the command again"
                    .to_owned(),
        };
        let (blob, mut config, read) = config_file(self.repositories()).map_err(|_| stale())?;
        if let Some(held) = read.board_id() {
            return Ok(BoardIdReport {
                board_id: Some(held.clone()),
                written: false,
            });
        }
        let id = draw_board_id().ok_or_else(|| PutError::Line {
            code: Code::PutFailed,
            reason: "the system's random source could not be read, so no board id was drawn"
                .to_owned(),
        })?;
        let fields = config.as_object_mut().ok_or_else(stale)?;
        let min_board = with_board_id(fields.get("min_board"), &id);
        fields.insert("min_board".to_owned(), min_board);
        let path: LogicalPath = CONFIG_PATH.parse().map_err(|_| stale())?;
        self.put(
            &path,
            Expect::Blob(blob),
            canonical_json(&config).as_bytes(),
        )?;
        Ok(BoardIdReport {
            board_id: Some(id),
            written: true,
        })
    }
}
