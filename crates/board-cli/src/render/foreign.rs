//! `foreign add`, `foreign list` and `foreign seen`.

use std::fmt::Write as _;

use board_model::{Code, LogicalPath};
use board_ops::foreign::{Added, Listed, Seen};
use crumbkit::help::Leaf;
use crumbkit::{Batch, Document, Line, Listing, Row};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::json;

use super::kit::{Printer, Refused};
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
}

const LIST: Document<Listing<Ref>> = Document::new(
    "board",
    "foreign-list-report",
    2,
    "The foreign refs in the board and its mounts, with the state of each target.",
)
.when_empty("no foreign ref is listed");

/// `foreign list`: a line per foreign ref, in path order.
pub(crate) fn foreign_list(printer: Printer, listed: &[Listed], page: &Page) -> Output {
    let rows = listed.iter().map(Ref::of).collect();
    printer.print(LIST, Ok(page.first_of(rows).described("foreign refs")))
}

/// A foreign ref as `foreign seen` prints it.
#[derive(Serialize, JsonSchema)]
struct Marked {
    /// The foreign ref's path.
    path: String,
    /// Whether the ref was given its target's blob now; false when the
    /// target holds the blob it keeps already.
    wrote: bool,
    #[serde(skip)]
    line: String,
}

impl Row for Marked {
    const COLUMNS: &'static [&'static str] = &["path", "wrote"];
    const LINE: Option<Line<Self>> = Some(Line::new(
        "wrote <PATH> | unchanged <PATH>: ...",
        |row: &Self| Some(row.line.clone()),
    ));
}

const SEEN: Document<Batch<Marked, Refused>> = Document::new(
    "board",
    "foreign-seen-report",
    2,
    "Each foreign ref given its target's blob now, or left as it was, and each path refused.",
);

/// `foreign seen`: per path, `wrote <path>` or `unchanged <path>`, or its
/// refusal. A refused path does not stop the others; the exit code is 1.
pub(crate) fn foreign_seen(printer: Printer, paths: &[LogicalPath], seen: &Seen) -> Output {
    let mut batch = Batch::new(&["foreign", "seen"], "paths", paths);
    for path in paths {
        let refused = (seen.refused.iter()).find(|(refused, _)| refused == path);
        if let Some((_, refusal)) = refused {
            batch.push(Err(Refused::new(refusal.clone())));
            continue;
        }
        let wrote = seen.written.contains(path);
        let line = if wrote {
            format!("wrote {path}")
        } else {
            format!("unchanged {path}: its target holds the blob it keeps")
        };
        batch.push(Ok(Marked {
            path: path.to_string(),
            wrote,
            line,
        }));
    }
    printer.print(SEEN, Ok(batch))
}

pub(super) const ADD_LEAF: Leaf = Leaf::new(&["foreign", "add"]).document(ADD);
pub(super) const LIST_LEAF: Leaf = Leaf::new(&["foreign", "list"]).document(LIST);
pub(super) const SEEN_LEAF: Leaf = Leaf::new(&["foreign", "seen"]).document(SEEN);
