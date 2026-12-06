//! `foreign add`, `foreign list` and `foreign seen`.

use std::fmt::Write as _;

use board_model::{Code, LogicalPath};
use board_ops::foreign::{Added, Listed, Seen};
use crumbkit::help::Leaf;
use crumbkit::{Document, Line, Listing, Problem, Row};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::json;

use super::kit::Printer;
use super::{Answer, said};
use crate::report::Output;
use crate::run::Page;

const ADD: Document<Answer> = super::prose(
    "foreign-add-report",
    "The path a record stores for a target, whether it is a foreign ref's, and whether the ref was written, with its commit.",
);

/// `foreign add`: the path to store, then what was written, or why nothing
/// was.
pub(crate) fn foreign_add(printer: Printer, added: &Added, into: &LogicalPath) -> Output {
    let planned = &added.planned;
    let at = planned.at.as_ref().map(ToString::to_string);
    let mut text = format!("store {}\n", planned.path);
    match (&at, planned.written()) {
        (Some(at), true) => {
            let _ = writeln!(text, "wrote {at}");
        }
        (Some(at), false) => {
            let _ = writeln!(text, "unchanged {at}: the foreign ref is there already");
        }
        (None, _) => {
            let _ = writeln!(
                text,
                "no foreign ref: the target is in the tree that holds {into}"
            );
        }
    }
    if let Some(commit) = added.commit {
        let _ = writeln!(text, "commit {commit}");
    }
    let value = json!({
        "path": planned.path.to_string(),
        "foreign": planned.foreign,
        "at": at,
        "wrote": planned.written(),
        "commit": added.commit.map(|commit| commit.to_string()),
    });
    printer.print(ADD, Ok(said(value, text)))
}

/// A foreign ref as `foreign list` prints it.
#[derive(Serialize, JsonSchema)]
struct Ref {
    /// Where the board names the foreign ref, such as /notes/foreign/board-1a2b3c4d.
    path: String,
    /// The target's board URI.
    target: String,
    /// The target now against the blob the ref keeps: `same`, `changed`,
    /// `missing`, or `unreachable` when no board read is the target's.
    state: &'static str,
    /// The target's path as this board names it, or null when this board
    /// does not reach the target's board.
    at: Option<String>,
    /// When the ref's blob was recorded, in UTC.
    seen: String,
    /// The blob the ref keeps.
    blob: String,
    /// The target's blob now, or null when it has none.
    now: Option<String>,
    /// Board's code for why the target is unreachable, or null.
    why: Option<&'static str>,
    #[serde(skip)]
    line: String,
}

impl Ref {
    /// Whether the target is missing or unreachable; a changed target is
    /// not lost.
    fn lost(&self) -> bool {
        matches!(self.state, "missing" | "unreachable")
    }

    fn of(listed: &Listed) -> Self {
        let reading = &listed.reading;
        let at = reading.at.as_ref().map(ToString::to_string);
        let line = format!(
            "{} {} {} at {} seen {}",
            reading.state.as_str(),
            listed.path,
            listed.record.target(),
            at.as_deref().unwrap_or("-"),
            listed.record.seen()
        );
        Self {
            path: listed.path.to_string(),
            target: listed.record.target().to_string(),
            state: reading.state.as_str(),
            at,
            seen: listed.record.seen().to_owned(),
            blob: listed.record.blob().to_string(),
            now: reading.now.map(|now| now.to_string()),
            why: reading.why.map(Code::as_str),
            line,
        }
    }
}

impl Row for Ref {
    const COLUMNS: &'static [&'static str] = &["state", "path", "target", "at", "seen"];
    const LONG_COLUMNS: &'static [&'static str] = &["blob", "now", "why"];
    const WHOLE: bool = true;
    const LINE: Option<Line<Self>> = Some(Line::new(
        "<STATE> <PATH> <TARGET> at <AT> seen <SEEN>",
        |row: &Self| Some(row.line.clone()),
    ));
    /// A ref whose target is missing or unreachable reports a problem, so
    /// it lists first and the listing exits 1; a changed target does not.
    const PROBLEM: Option<Problem<Self>> = Some(Problem::by("state", Self::lost));
}

const LIST: Document<Listing<Ref>> = Document::new(
    "board",
    "foreign-list-report",
    2,
    "The foreign refs in the board and its mounts, with the state of each target.",
)
.when_empty("no foreign ref is listed");

/// `foreign list`: a line per foreign ref, those whose target is missing
/// or unreachable first (OUTPUT-3), each part in path order.
pub(crate) fn foreign_list(printer: Printer, listed: &[Listed], page: &Page) -> Output {
    let mut rows: Vec<Ref> = listed.iter().map(Ref::of).collect();
    rows.sort_by_key(|row| !row.lost());
    printer.print(LIST, Ok(page.first_of(rows).described("foreign refs")))
}

const SEEN: Document<Answer> = super::prose(
    "foreign-seen-report",
    "Each foreign ref given its target's blob now, or left as it was, and the commit that wrote them.",
);

/// `foreign seen`: per path, `wrote <path>` or `unchanged <path>`, then
/// the commit when one was made.
pub(crate) fn foreign_seen(printer: Printer, paths: &[LogicalPath], seen: &Seen) -> Output {
    let mut text = String::new();
    let mut refs = Vec::new();
    for path in paths {
        let wrote = seen.written.contains(path);
        if wrote {
            let _ = writeln!(text, "wrote {path}");
        } else {
            let _ = writeln!(text, "unchanged {path}: its target holds the blob it keeps");
        }
        refs.push(json!({"path": path.to_string(), "wrote": wrote}));
    }
    if let Some(commit) = seen.commit {
        let _ = writeln!(text, "commit {commit}");
    }
    let value = json!({
        "refs": refs,
        "commit": seen.commit.map(|commit| commit.to_string()),
    });
    printer.print(SEEN, Ok(said(value, text)))
}

pub(super) const ADD_LEAF: Leaf = Leaf::new(&["foreign", "add"]).document(ADD);
pub(super) const LIST_LEAF: Leaf = Leaf::new(&["foreign", "list"]).document(LIST);
pub(super) const SEEN_LEAF: Leaf = Leaf::new(&["foreign", "seen"]).document(SEEN);
