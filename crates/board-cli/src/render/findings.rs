//! A plugin's findings as `check` and `plugin findings` list them
//! (docs/plugins.md, Checks).

use board_model::escaped;
use board_ops::Finding;
use crumbkit::help::Leaf;
use crumbkit::{Document, Listing};
use serde_json::json;

use super::kit::{Flagged, Said, Whole};

/// `plugin findings`'s document: each finding of each installed plugin's
/// check, and why each check that failed gave none, with their counts.
pub(super) const FINDINGS: Document<Listing<Flagged, Said>> = Document::new(
    "board",
    "plugin-findings-report",
    1,
    "The findings of the check of each enabled installed plugin, and how many checks failed.",
)
.when_empty("no installed check reports a finding");

pub(super) const LEAF: Leaf = Leaf::new(&["plugin", "findings"]).document(FINDINGS);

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
