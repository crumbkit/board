//! What the plugin reads of one board: each Markdown file directly under
//! `/preferences/`, as a typed preference or as a file it skips, in one
//! query.

use board_model::ID_KEY;
use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::{Record, TREE_CODES};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::records::PreferenceRecord;
use crate::refused;

/// The code a skipped file has when it is Markdown with no `$type`, such
/// as a preference written before the record type.
pub(crate) const UNTYPED: &str = "preferences::record::untyped";

/// The code a skipped file has when it is a record of another type.
pub(crate) const OTHER_TYPE: &str = "preferences::record::other_type";

/// One typed preference: its logical path, the blob a write expects there,
/// and its record.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub(crate) path: String,
    pub(crate) blob: String,
    pub(crate) record: PreferenceRecord,
}

/// A file under `/preferences/` that is not a preference Board reads, and
/// why: Board's code for it, [`UNTYPED`] or [`OTHER_TYPE`].
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Skipped {
    pub(crate) board: String,
    pub(crate) path: String,
    pub(crate) code: String,
}

/// What one board holds under `/preferences/`.
#[derive(Debug, Default)]
pub(crate) struct Store {
    pub(crate) held: Vec<Held>,
    /// The files that are not typed preferences, with their blob.
    pub(crate) skipped: Vec<(Skipped, String)>,
}

impl Store {
    /// The typed preference named `name`.
    pub(crate) fn named(&self, name: &str) -> Option<&Held> {
        self.held.iter().find(|held| held.record.name == name)
    }

    /// The typed preference at `path`.
    pub(crate) fn at(&self, path: &str) -> Option<&Held> {
        self.held.iter().find(|held| held.path == path)
    }
}

/// Each Markdown file directly under `preferences/` in the board's own
/// working tree, with its blob, type, Board code and frontmatter.
fn sql() -> String {
    format!(
        "SELECT e.logical, e.blob, e.type, e.code, r.body FROM entries AS e \
         LEFT JOIN records AS r ON r.logical = e.logical \
         WHERE e.source = 'worktree' AND e.path GLOB {} AND e.path NOT GLOB {} \
         ORDER BY e.logical",
        literal("preferences/*.md"),
        literal("preferences/*/*"),
    )
}

/// What the board `host` acts on holds under `/preferences/`, naming the
/// board `board` in each skipped row.
pub(crate) fn read(host: &dyn Host, board: &str) -> Result<Store, PluginError> {
    let report =
        (host.query(&sql(), Limit::ALL)).map_err(|error| refused("query", &error.refusal()))?;
    let mut store = Store::default();
    for row in report.rows {
        let text = |at: usize| row.get(at).and_then(Value::as_str).map(str::to_owned);
        let (Some(path), Some(blob)) = (text(0), text(1)) else {
            continue;
        };
        let kind = text(2);
        let code = text(3).filter(|code| !TREE_CODES.contains(&code.as_str()));
        let skip = |code: &str| {
            let skipped = Skipped {
                board: board.to_owned(),
                path: path.clone(),
                code: code.to_owned(),
            };
            (skipped, blob.clone())
        };
        match (kind.as_deref(), code) {
            (None, None) => store.skipped.push(skip(UNTYPED)),
            (_, Some(code)) => store.skipped.push(skip(&code)),
            (Some(kind), None) if kind != PreferenceRecord::TYPE => {
                store.skipped.push(skip(OTHER_TYPE));
            }
            (Some(_), None) => match record(row.get(4)) {
                Some(record) => store.held.push(Held { path, blob, record }),
                None => store.skipped.push(skip("board::record::invalid")),
            },
        }
    }
    Ok(store)
}

/// The frontmatter Board indexed, read as a preference without its `$id`.
fn record(body: Option<&Value>) -> Option<PreferenceRecord> {
    let mut value = match body? {
        Value::String(text) => board_model::parse_json(text.as_bytes()).ok()?,
        other => other.clone(),
    };
    if let Some(object) = value.as_object_mut() {
        object.remove(ID_KEY);
    }
    PreferenceRecord::deserialize(&value).ok()
}
