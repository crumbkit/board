//! `query`: the rows a read-only SQL statement returned.

use board_model::{Code, Fields};
use board_ops::{MAX_LIMIT, QueryReport};
use crumbkit::{Document, Listing};
use serde_json::json;

use super::kit::{Printer, Said, Whole};
use super::notes;
use crate::report::Output;

/// `board query -h`'s tables, budget and examples.
pub(crate) const QUERY_EXAMPLES: &str = "\
Tables and views:
  entries   one row per entry: source, path, logical, blob, size, kind, type,
            status, code, change, role, schema, id
  records   entries of kind record, with body, the record as JSON, and id
  refs, links, validations, blobs, trees, worktree, mounts, sources,
  state

Rows stop at 64 MiB of output, even with --all; --json then sets `truncated`
and `cut.code`, board::output::over_budget, and the text notes it. A first
row past 64 MiB is refused with that code.

Examples:
  board query \"SELECT logical, code FROM entries WHERE status = 'degraded'\"
  board query \"SELECT logical FROM records WHERE type = 'tasks/task/v3'\" --limit 20
  board query 'SELECT name, sql FROM sqlite_master'";

/// `query`'s rows: as text, the columns, then one JSON array per row.
pub(crate) fn query(printer: Printer, report: &QueryReport) -> Output {
    let rows: Vec<Whole> = report
        .rows
        .iter()
        .map(|row| Whole::new(json!(row)))
        .collect();
    let listing = Listing::uncounted(rows, report.truncated)
        .bounded(MAX_LIMIT)
        .described("rows");
    let columns = json!(report.columns);
    let mut summary = json!({"columns": columns});
    // Glue: crumbkit cannot tell a cut at the budget, which the index made,
    // from one at the limit, so Board names the budget's code itself.
    let over = Code::OutputOverBudget;
    let mut lines = Vec::new();
    if report.over_budget {
        summary["code"] = json!(over.as_str());
        let hint = over.hint(&Fields::default());
        lines.push(format!(
            "note: the next row would take the output past its budget ({over}); {hint}"
        ));
    }
    let listing = listing.summary(Said::new(summary, columns.to_string()));
    printer.noted(QUERY, listing, notes(report.memory, lines))
}

/// `query`'s document: the rows, with the columns under `summary`.
pub(crate) const QUERY: Document<Listing<Whole, Said>> =
    Document::new("board", "query-report", 2, "The rows a query returned.");
