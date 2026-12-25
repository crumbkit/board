//! A plugin's findings as `check` and `plugin findings` list them
//! (docs/plugins.md, Checks).

use std::fmt::Write as _;

use board_model::escaped;
use board_ops::{CheckReport, Finding, MAX_FINDINGS};
use crumbkit::help::Leaf;
use crumbkit::{Document, Listing};
use serde_json::json;

use super::kit::{Flagged, Note, Printer, Said, Whole};
use crate::report::Output;

/// `plugin findings`'s document: each finding of each installed plugin's
/// check, and why each check that failed gave none, with their counts.
const FINDINGS: Document<Listing<Flagged, Said>> = Document::new(
    "board",
    "plugin-findings-report",
    1,
    "The findings of the check of each enabled installed plugin, and how many checks failed.",
)
.when_empty("no installed check reports a finding");

pub(super) const LEAF: Leaf = Leaf::new(&["plugin", "findings"]).document(FINDINGS);

/// `plugin findings`: a line or an object per finding, then a summary that
/// counts the findings and the checks that failed. A finding reports a
/// problem, so the run exits 1.
pub(crate) fn plugin_findings(
    printer: Printer,
    report: &CheckReport,
    page: &crate::run::Page,
) -> Output {
    let shown = page.limit().unwrap_or(usize::MAX);
    let mut hints = Vec::new();
    let rows: Vec<Flagged> = (report.findings.iter().enumerate())
        .map(|(at, finding)| finding_row(finding, at < shown, &mut hints))
        .collect();
    let (findings, failed) = (report.findings.len(), report.plugins_failed());
    let value = json!({"findings": findings, "plugins_failed": failed});
    let mut text = format!(
        "{findings} {}",
        if findings == 1 { "finding" } else { "findings" }
    );
    if failed > 0 {
        let _ = write!(text, ", {failed} failed");
    }
    let listing = (page.first_of(rows).described("findings")).summary(Said::new(value, text));
    let mut notes = super::notes(report.memory, hints);
    notes.extend(dropped(report, "board plugin findings"));
    notes.extend(report.warnings.iter().map(|text| Note::warning(text)));
    printer.noted(FINDINGS, listing, notes)
}

/// The note for each check of `report` that returned more findings than
/// `command` lists.
pub(super) fn dropped<'a>(
    report: &'a CheckReport,
    command: &'a str,
) -> impl Iterator<Item = Note> + 'a {
    (report.dropped.iter()).map(move |(plugin, dropped)| {
        Note::Always(format!(
            "note: the {plugin} plugin's check returned {dropped} more findings after the first {MAX_FINDINGS}, and {command} does not list them"
        ))
    })
}

/// A plugin finding's row, as `finding <code> <path> <says>`, its hint
/// added to `hints` when it is `shown`. What a plugin wrote is escaped, so
/// it cannot hide or reorder what the line says.
pub(super) fn finding_row(finding: &Finding, shown: bool, hints: &mut Vec<String>) -> Flagged {
    if !shown {
        return Flagged(Whole::new(json!({"code": finding.code})));
    }
    let (code, path) = (escaped(&finding.code), escaped(&finding.path));
    let line = format!("finding {code} {path} {}", escaped(&finding.says));
    if let Some(hint) = &finding.hint {
        hints.push(format!("hint: {path}: {}", escaped(hint)));
    }
    let value = json!({
        "kind": "finding",
        "plugin": finding.plugin,
        "code": finding.code,
        "path": finding.path,
        "says": finding.says,
        "hint": finding.hint,
    });
    Flagged(Whole::lined(value, line))
}
