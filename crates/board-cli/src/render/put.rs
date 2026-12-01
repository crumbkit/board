//! `put`'s report, which `mount add`, `type add` and `plugin enable` print
//! too: each write, removal and commit, and a warning for each field a
//! command-line put dropped.

use std::fmt::Write as _;

use board_model::{Code, Mount};
use board_ops::{MAX_LISTED, PutReport};
use serde_json::json;

use super::kit::{Note, Printer};
use super::{PUT, detail_text, location, said};
use crate::report::Output;

/// `put`: as text, one line per write naming its display path and new
/// blob, and the commit when one was made. A write left degraded gets a
/// note on stderr in either format, and `note` follows as text.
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

/// Put's report as `text`, with a note on stderr for each write left
/// degraded or mounting a temporary directory, then `note` as text.
fn put_as(printer: Printer, report: &PutReport, text: String, note: Option<String>) -> Output {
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
    let dropped = (report.mended.iter()).flat_map(|mended| {
        let at = match mended.mends.line {
            Some(line) => format!("line {line}, {}", mended.path),
            None => mended.path.to_string(),
        };
        let unfilled = (mended.mends.unfilled.iter()).map({
            let at = at.clone();
            move |why| format!("warning: {at}: could not fill {why}")
        });
        let dropped = (mended.mends.dropped.iter()).map(move |dropped| {
            let near = (dropped.near.as_ref())
                .map_or_else(String::new, |near| format!("; the type has {near}"));
            format!(
                "warning: {at}: dropped {}, which its type does not name{near}",
                dropped.pointer
            )
        });
        dropped.chain(unfilled).map(Note::Always)
    });
    let answer = said(json!(put_data(report)), text);
    let allowed = (report.allowed.iter()).map(|found| {
        Note::Always(match fingerprint(found) {
            Some(fingerprint) => format!(
                "note: {} stores a credential gitleaks's {} rule finds; autosync refuses to push it until ~/.config/board/autosync/gitleaksignore lists {fingerprint}",
                found.path, found.rule
            ),
            None => format!(
                "note: {} stores a credential gitleaks's {} rule finds on line {}; once it is committed, autosync refuses to push it until ~/.config/board/autosync/gitleaksignore lists <commit>:{}:{}:{}",
                found.path, found.rule, found.line, found.file, found.rule, found.line
            ),
        })
    });
    let kept = (report.kept_asks.iter()).map(|path| {
        Note::Always(format!(
            "warning: the ask record {path} in the personal board could not be removed after the approved write; while it stays, the same put writes again whenever the path holds its earlier content, until the approval lapses, so the owner removes it"
        ))
    });
    let notes = (dropped.chain(notes).chain(temporary))
        .chain(allowed)
        .chain(kept)
        .chain(softly(report).map(Note::Always))
        .chain(note.map(Note::Text));
    printer.noted(PUT, answer, notes.collect())
}

/// The line autosync's fingerprints file needs to push the commit that
/// stores `found`, `<commit>:<file>:<rule>:<line>`, when the put committed.
/// Through a mount, the commit is the mounted repository's, which holds
/// the file, and not the commit that moves the pin.
fn fingerprint(found: &board_ops::Credential) -> Option<String> {
    let commit = found.commit?;
    Some(format!(
        "{commit}:{}:{}:{}",
        found.file, found.rule, found.line
    ))
}

/// One warning for each referrer that still names a path rm removed, up to
/// [`MAX_LISTED`] for each path, then one that counts the rest.
fn softly(report: &PutReport) -> impl Iterator<Item = String> + '_ {
    let code = Code::RmReferencedSoftly;
    (report.referenced_softly.iter()).flat_map(move |named| {
        let listed = (named.by.iter().take(MAX_LISTED)).map(move |referrer| {
            let at = referrer.at.join(" and ");
            format!(
                "warning: {code}: {} is listed by {} at {at}",
                named.path, referrer.path
            )
        });
        let more = named.by.len().saturating_sub(MAX_LISTED);
        let counted =
            (more > 0).then(|| format!("warning: {code}: {} is listed by {more} more", named.path));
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

/// What a put wrote and its commit, as `put --json` and `plugin enable
/// --json` say it.
pub(super) fn put_data(report: &PutReport) -> board_types::PutReport {
    let write = |written: &board_ops::Written| board_types::Write {
        blob: written.blob.to_string(),
        degraded: (written.degraded.as_ref()).map(|(code, detail)| board_types::Degraded {
            code: code.as_str().to_owned(),
            failures: detail.failures,
            pointer: detail.pointer.clone(),
            reason: detail.reason.clone(),
        }),
        display: written.display.to_string(),
        location: location(&written.location, &written.display.to_string()),
        previous: written.previous.map(|blob| blob.to_string()),
    };
    let line = |mended: &board_ops::Mended| mended.mends.line.map(|line| line as u64);
    let filled = (report.mended.iter()).flat_map(|mended| {
        (mended.mends.filled.iter()).map(move |pointer| board_types::Filled {
            line: line(mended),
            path: mended.path.to_string(),
            pointer: pointer.clone(),
        })
    });
    let dropped = (report.mended.iter()).flat_map(|mended| {
        (mended.mends.dropped.iter()).map(move |dropped| board_types::Dropped {
            line: line(mended),
            near: dropped.near.clone(),
            path: mended.path.to_string(),
            pointer: dropped.pointer.clone(),
        })
    });
    let allowed = (report.allowed.iter()).map(|found| board_types::Allowed {
        file: found.file.clone(),
        fingerprint: fingerprint(found),
        line: found.line,
        path: found.path.to_string(),
        pointer: found.pointer.clone(),
        rule: found.rule.clone(),
    });
    board_types::PutReport {
        absent: report.absent.iter().map(ToString::to_string).collect(),
        allowed: allowed.collect(),
        commit: report.commit.map(|commit| commit.to_string()),
        dropped: dropped.collect(),
        filled: filled.collect(),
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
