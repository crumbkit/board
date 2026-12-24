//! `plugin copy`, `check` and `run`: what each did to a plugin's starlark
//! code (docs/plugins/starlark.md, Commands).

use board_ops::starlark::{CodeChecked, CodeRan, Copied, Hosting};
use crumbkit::Document;
use crumbkit::help::Leaf;
use serde_json::json;

use super::kit::{Note, Printer};
use super::{Answer, prose, said};
use crate::report::Output;

const COPY_REPORT: Document<Answer> = prose(
    "plugin-copy-report",
    "Where the copy of a built-in plugin's starlark code was written.",
);
const CHECK_REPORT: Document<Answer> = prose(
    "plugin-check-report",
    "The function of each capability of a plugin's starlark code, each defined.",
);
const RUN_REPORT: Document<Answer> = prose(
    "plugin-run-report",
    "What a capability of a board's own plugin returned.",
);

pub(super) const COPY: Leaf = Leaf::new(&["plugin", "copy"]).document(COPY_REPORT);
pub(super) const CHECK: Leaf = Leaf::new(&["plugin", "check"]).document(CHECK_REPORT);
pub(super) const RUN: Leaf = Leaf::new(&["plugin", "run"]).document(RUN_REPORT);

/// `plugin copy`: the record and source it wrote.
pub(crate) fn plugin_copy(printer: Printer, copied: &Copied) -> Output {
    let value = json!({"name": copied.name, "record": copied.record, "source": copied.source});
    let text = format!(
        "copied {} to {} and {}\n",
        copied.name, copied.record, copied.source
    );
    printer.noted(COPY_REPORT, said(value, text), Vec::new())
}

/// `plugin check`: each function.
pub(crate) fn plugin_check(printer: Printer, checked: &CodeChecked) -> Output {
    let value = json!({"name": checked.name, "functions": checked.functions});
    let text = format!(
        "{} defines {}\n",
        checked.name,
        checked.functions.join(", ")
    );
    printer.noted(CHECK_REPORT, said(value, text), Vec::new())
}

/// `plugin run`: the output, with each warning the run gave on stderr.
pub(crate) fn plugin_run(printer: Printer, ran: &Hosting<CodeRan>) -> Output {
    let returned = &ran.returned;
    let value = json!({
        "name": returned.name,
        "capability": returned.capability,
        "output": returned.output,
    });
    let pretty = serde_json::to_string_pretty(&returned.output).unwrap_or_default();
    let text = format!("{}\n", board_model::json_shown(&pretty));
    let notes = (ran.warnings.iter())
        .map(|line| Note::warning(line))
        .collect();
    printer.noted(RUN_REPORT, said(value, text), notes)
}
