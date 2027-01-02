//! Rendering `board sync` reports.

use std::fmt::Write as _;

use board_model::Code;
use board_tree::Synced;
use serde_json::{Value, json};

use super::kit::{Note, Printer};
use super::{SYNC, said};
use crate::report::Output;

/// `sync`: as text, a line for the fetch, the merge, each conflict and pin,
/// the push, where HEAD moved and each file kept as edited, with its hint
/// on stderr.
pub(crate) fn sync(printer: Printer, report: &Synced) -> Output {
    let upstream = &report.upstream;
    let mut text = format!(
        "fetched {}/{} {}\n",
        upstream.remote, upstream.branch, report.fetched
    );
    if report.merged {
        let _ = writeln!(text, "merged into {}", report.new);
    }
    for conflict in &report.conflicts {
        let _ = writeln!(
            text,
            "conflict in {} ({}): the {} version is kept, both are in history, see {}",
            conflict.path,
            conflict.kind.as_str(),
            conflict.kept.as_str(),
            conflict.record
        );
    }
    for pin in &report.pins {
        let _ = writeln!(
            text,
            "pin {} moved by both sides: kept the {} one ({})",
            pin.path,
            pin.taken.as_str(),
            pin.basis.as_str()
        );
    }
    for path in &report.failing {
        let _ = writeln!(text, "{path} fails the remote's schema");
    }
    if report.pushed {
        let after = match report.attempts {
            1 => String::new(),
            attempts => format!(" after {attempts} attempts"),
        };
        let _ = writeln!(text, "pushed {}{after}", report.new);
    }
    let _ = match report.old {
        Some(old) if old != report.new => writeln!(text, "moved HEAD {old} -> {}", report.new),
        Some(_) => writeln!(text, "HEAD is at {} already", report.new),
        None => writeln!(text, "checked out {}", report.new),
    };
    let (mut kept, mut hints) = (Vec::new(), Vec::new());
    for fields in &report.kept {
        let (code, hint) = (Code::SyncKept, Code::SyncKept.hint(fields));
        let path = fields.path.as_ref().map(ToString::to_string);
        let path = path.unwrap_or_default();
        let _ = writeln!(
            text,
            "kept {path} as edited, without the remote's change: {code}"
        );
        hints.push(Note::Text(format!("hint: {path}: {hint}")));
        kept.push(json!({"path": path, "code": code.as_str(), "hint": hint}));
    }
    let conflicts: Vec<Value> = (report.conflicts.iter())
        .map(|conflict| {
            json!({
                "path": conflict.path,
                "kind": conflict.kind.as_str(),
                "kept": conflict.kept.as_str(),
                "record": conflict.record,
            })
        })
        .collect();
    let pins: Vec<Value> = (report.pins.iter())
        .map(|pin| {
            json!({
                "path": pin.path,
                "local": pin.local.to_string(),
                "remote": pin.remote.to_string(),
                "taken": pin.taken.as_str(),
                "basis": pin.basis.as_str(),
            })
        })
        .collect();
    let value = json!({
        "remote": upstream.remote,
        "branch": upstream.branch,
        "fetched": report.fetched.to_string(),
        "old": report.old.map(|old| old.to_string()),
        "new": report.new.to_string(),
        "merged": report.merged,
        "conflicts": conflicts,
        "pins": pins,
        "failing": report.failing,
        "pushed": report.pushed,
        "attempts": report.attempts,
        "kept": kept,
    });
    printer.noted(SYNC, said(value, text), hints)
}
