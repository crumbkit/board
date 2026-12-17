//! `put`'s report, which `mount add` and `plugin enable` print
//! too: each write, removal and commit, and a warning for each field a
//! command-line put dropped.

use std::fmt::Write as _;

use board_model::{Code, Mount, controls_escaped};
use board_ops::{MAX_LISTED, PutReport};
use serde_json::json;

use super::kit::{Note, Printer};
use super::{PUT, detail_text, location, said};
use crate::report::Output;

/// `put`: as text, one line per write naming its display path and new
/// blob, and the commit when one was made. Each warning a write carries
/// gets a line on stderr, and so does a write left degraded, in either
/// format; `note` follows as text.
pub(crate) fn put(printer: Printer, report: &PutReport, note: Option<String>) -> Output {
    put_as(printer, report, put_text(report), note)
}

/// `mount add`: put's report, whose text names the mount's repository,
/// the ref it follows and the commit it is read at, then the commit the
/// put made, when it made one.
pub(crate) fn mount_add(printer: Printer, mount: &Mount, report: &PutReport) -> Output {
    let path = report
        .writes
        .first()
        .map(|written| written.display.to_string());
    let mut text = format!(
        "mounted {}: {}, following {}, at {}\n",
        path.unwrap_or_default(),
        mount.repo,
        mount.follow,
        mount.commit
    );
    if let Some(commit) = report.commit {
        let _ = writeln!(text, "commit {commit}");
    }
    put_as(printer, report, text, None)
}

/// Put's report as `text`, with a line on stderr for each warning, and a
/// note for each write left degraded or mounting a temporary directory,
/// then `note` as text.
fn put_as(printer: Printer, report: &PutReport, text: String, note: Option<String>) -> Output {
    let warned = (report.writes.iter())
        .flat_map(|written| &written.warnings)
        .map(|warning| {
            let task =
                (warning.task.as_ref()).map_or_else(String::new, |task| format!(" (task {task})"));
            Note::warning(&format!("{}: {}{task}", warning.code, warning.message))
        });
    let notes = (report.writes.iter()).filter_map(|written| {
        let (code, detail) = written.degraded.as_ref()?;
        let (display, why) = (&written.display, detail_text(detail));
        let note = format!("note: {display} is written but degraded: {code} {display}{why}");
        Some(Note::Always(note))
    });
    let temporary = (report.writes.iter()).filter_map(|written| {
        let repo = written.temporary.as_ref()?;
        Some(Note::Always(format!(
            "note: {} mounts the repository {repo}, which is under a temporary directory; \
             the mount stops working when that directory goes, so keep the clone elsewhere",
            written.display
        )))
    });
    let dropped = report.dropped.iter().map(|dropped| {
        let at = match dropped.line {
            Some(line) => format!("line {line}, {}", dropped.path),
            None => dropped.path.to_string(),
        };
        let near = (dropped.near.as_ref())
            .map_or_else(String::new, |near| format!("; the type has {near}"));
        Note::warning(&format!(
            "{at}: dropped {}, which its type does not name{near}",
            dropped.pointer
        ))
    });
    let answer = said(json!(put_data(report)), text);
    let notes = (dropped.chain(warned).chain(notes).chain(temporary))
        .chain(softly(report).map(|line| Note::warning(&line)))
        .chain(note.map(Note::Text));
    printer.noted(PUT, answer, notes.collect())
}

/// The text of one warning for each referrer that still names a path rm removed, up to
/// [`MAX_LISTED`] for each path, then one that counts the rest.
fn softly(report: &PutReport) -> impl Iterator<Item = String> + '_ {
    let code = Code::RmReferencedSoftly;
    (report.referenced_softly.iter()).flat_map(move |named| {
        let listed = (named.by.iter().take(MAX_LISTED)).map(move |referrer| {
            let at = referrer.at.join(" and ");
            format!(
                "{code}: {} is listed by {} at {at}",
                named.path, referrer.path
            )
        });
        let more = named.by.len().saturating_sub(MAX_LISTED);
        let counted =
            (more > 0).then(|| format!("{code}: {} is listed by {more} more", named.path));
        listed.chain(counted)
    })
}

pub(super) fn put_text(report: &PutReport) -> String {
    let mut text = String::new();
    for written in &report.writes {
        let _ = writeln!(text, "wrote {} {}", written.display, written.blob);
    }
    for removed in &report.removed {
        let _ = writeln!(text, "removed {} {}", removed.path, removed.blob);
    }
    for absent in &report.absent {
        let _ = writeln!(text, "absent {absent}");
    }
    if let Some(commit) = report.commit {
        let _ = writeln!(text, "committed {commit}");
    }
    text
}

/// The pointer of each field `fields` says failed, once each: each fault's,
/// which are in pointer order, or the one pointer of a refusal that lists
/// no faults, each escaped as a refusal's `fields` escapes it.
fn failed(fields: &board_model::Fields) -> Vec<String> {
    if fields.faults.is_empty() {
        return fields
            .pointer
            .as_deref()
            .map(controls_escaped)
            .into_iter()
            .collect();
    }
    let mut failed: Vec<String> = (fields.faults.iter())
        .map(|fault| controls_escaped(&fault.pointer))
        .collect();
    failed.dedup();
    failed
}

/// What a put wrote and its commit, as `put --json` and `plugin enable
/// --json` say it.
pub(super) fn put_data(report: &PutReport) -> board_types::PutReport {
    let write = |written: &board_ops::Written| board_types::Write {
        blob: written.blob.to_string(),
        display: written.display.to_string(),
        location: location(&written.location, &written.display.to_string()),
        previous: written.previous.map(|blob| blob.to_string()),
        warnings: (written.warnings.iter())
            .map(|warning| board_types::WriteWarning {
                code: warning.code.as_str().to_owned(),
                faults: (warning.fields.faults.iter())
                    .map(|fault| board_types::Fault {
                        fix: fault.fix.clone(),
                        pointer: controls_escaped(&fault.pointer),
                    })
                    .collect(),
                fields: failed(&warning.fields),
                message: warning.message.clone(),
                pointer: warning.fields.pointer.as_deref().map(controls_escaped),
                task: warning.task.as_ref().map(ToString::to_string),
            })
            .chain(
                (written.degraded.as_ref()).map(|(code, detail)| board_types::WriteWarning {
                    code: code.as_str().to_owned(),
                    faults: Vec::new(),
                    fields: detail.pointer.iter().cloned().collect(),
                    message: format!(
                        "{} is written but degraded:{}",
                        written.display,
                        detail_text(detail)
                    ),
                    pointer: detail.pointer.clone(),
                    task: None,
                }),
            )
            .collect(),
    };
    let dropped = report.dropped.iter().map(|dropped| board_types::Dropped {
        line: dropped.line.map(|line| line as u64),
        near: dropped.near.clone(),
        path: dropped.path.to_string(),
        pointer: dropped.pointer.clone(),
    });
    board_types::PutReport {
        absent: report.absent.iter().map(ToString::to_string).collect(),
        commit: report.commit.map(|commit| commit.to_string()),
        dropped: dropped.collect(),
        removed: (report.removed.iter())
            .map(|removed| board_types::Removed {
                blob: removed.blob.to_string(),
                path: removed.path.to_string(),
            })
            .collect(),
        warnings: (report.referenced_softly.iter())
            .flat_map(|named| {
                (named.by.iter()).map(|referrer| board_types::Warning {
                    at: referrer.at.clone(),
                    code: Code::RmReferencedSoftly.as_str().to_owned(),
                    path: named.path.to_string(),
                    referrer: referrer.path.clone(),
                })
            })
            .collect(),
        writes: report.writes.iter().map(write).collect(),
    }
}
