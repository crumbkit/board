//! `conflicts list` and `conflicts clear`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use board_model::Version;
use board_ops::conflicts::{Cleared, ListedConflict};
use crumbkit::help::Leaf;
use crumbkit::{Document, Line, Listing, Row};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::json;

use super::kit::{Printer, Said};
use super::{Answer, said};
use crate::report::Output;
use crate::run::Page;

/// One side of a conflict record in JSON output.
#[derive(Serialize, JsonSchema)]
struct SideRow {
    blob: Option<String>,
    commit: String,
    author: String,
}

impl SideRow {
    fn of(version: &Version) -> Self {
        Self {
            blob: version.blob.map(|id| id.to_string()),
            commit: version.commit.to_string(),
            author: version.author.clone(),
        }
    }
}

/// A conflict receipt as `conflicts list` prints it.
#[derive(Serialize, JsonSchema)]
struct ConflictRow {
    /// The conflict record's logical path, such as `/conflicts/<sha>`.
    record: String,
    /// The conflicted file's path in the repository.
    path: String,
    /// How the two sides disagreed: `both_changed`, `edit_delete`, or `file_directory`.
    kind: &'static str,
    /// Which side's content was kept: `local` or `remote`.
    kept: &'static str,
    /// The common ancestor's blob, or null.
    base: Option<String>,
    /// What the local side held.
    local: SideRow,
    /// What the remote side held.
    remote: SideRow,
    #[serde(skip)]
    line: String,
}

impl ConflictRow {
    fn of(item: &ListedConflict) -> Self {
        let conflict = &item.conflict;
        let line = format!(
            "{} {} kept={} {}",
            conflict.path,
            conflict.kind.as_str(),
            conflict.kept.as_str(),
            item.record
        );
        Self {
            record: item.record.to_string(),
            path: conflict.path.clone(),
            kind: conflict.kind.as_str(),
            kept: conflict.kept.as_str(),
            base: conflict.base.map(|id| id.to_string()),
            local: SideRow::of(&conflict.local),
            remote: SideRow::of(&conflict.remote),
            line,
        }
    }
}

impl Row for ConflictRow {
    const COLUMNS: &'static [&'static str] = &["path", "kind", "kept", "record"];
    const LONG_COLUMNS: &'static [&'static str] = &["base", "local", "remote"];
    const WHOLE: bool = true;
    const LINE: Option<Line<Self>> = Some(Line::new(
        "<PATH> <KIND> kept=<KEPT> <RECORD>",
        |row: &Self| Some(row.line.clone()),
    ));
}

const LIST: Document<Listing<ConflictRow, Said>> = Document::new(
    "board",
    "conflicts-list-report",
    2,
    "The sync conflict records under /conflicts/, with their target paths, kinds, kept sides, and per-path counts.",
)
.when_empty("no conflict record is listed");

/// `conflicts list`: a line per conflict record, with a summary counting
/// records and distinct paths.
pub(crate) fn conflicts_list(printer: Printer, listed: &[ListedConflict], page: &Page) -> Output {
    let mut by_path: BTreeMap<String, usize> = BTreeMap::new();
    for item in listed {
        *by_path.entry(item.conflict.path.clone()).or_default() += 1;
    }
    let count = listed.len();
    let paths = by_path.len();
    let text = format!(
        "{count} {} across {paths} {}",
        if count == 1 { "conflict" } else { "conflicts" },
        if paths == 1 { "path" } else { "paths" }
    );
    let summary = Said::new(json!({"conflicts": count, "paths": by_path}), text);
    let rows: Vec<ConflictRow> = listed.iter().map(ConflictRow::of).collect();
    printer.print(
        LIST,
        Ok(page
            .first_of(rows)
            .described("conflict records")
            .summary(summary)),
    )
}

const CLEAR: Document<Answer> = super::prose(
    "conflicts-clear-report",
    "Each conflict record removed by conflicts clear, and the commit that removed them.",
);

/// `conflicts clear`: one line per cleared conflict record, then the commit
/// when one was made.
pub(crate) fn conflicts_clear(printer: Printer, cleared: &Cleared) -> Output {
    let mut text = String::new();
    let mut records = Vec::with_capacity(cleared.cleared.len());
    if cleared.cleared.is_empty() {
        text.push_str("no conflict records matched\n");
    } else {
        for item in &cleared.cleared {
            let _ = writeln!(text, "cleared {} ({})", item.record, item.conflict.path);
            records.push(json!({
                "record": item.record.to_string(),
                "path": item.conflict.path,
                "kind": item.conflict.kind.as_str(),
                "kept": item.conflict.kept.as_str(),
                "blob": item.blob.to_string(),
            }));
        }
        if let Some(commit) = cleared.commit {
            let _ = writeln!(text, "commit {commit}");
        }
    }
    let value = json!({
        "cleared": records,
        "count": cleared.cleared.len(),
        "commit": cleared.commit.map(|commit| commit.to_string()),
    });
    printer.print(CLEAR, Ok(said(value, text)))
}

pub(super) const LIST_LEAF: Leaf = Leaf::new(&["conflicts", "list"]).document(LIST);
pub(super) const CLEAR_LEAF: Leaf = Leaf::new(&["conflicts", "clear"]).document(CLEAR);
