//! The degraded entries `leave_out` takes out of `check`'s report
//! (docs/architecture.md, Leaving entries out of check).

use board_model::Source;
use board_tree::Status;

use crate::check::CheckReport;
use crate::{Board, board::listed::listed};

impl Board {
    /// `report` with each degraded root-board entry whose code `leave_out`
    /// lists at its physical path moved to `left_out`, unless it is mixed.
    pub(super) fn leave_out(&self, mut report: CheckReport) -> CheckReport {
        let list = &self.config().leave_out;
        report.entries.retain(|entry| {
            let (Status::Degraded(code), Source::WorkingTree) = (entry.status, &entry.source)
            else {
                return true;
            };
            let mixed = (entry.detail.as_ref()).is_some_and(|detail| detail.mixed);
            let out = !mixed && listed(list, code, &entry.path);
            if out {
                report.left_out.push((entry.path.clone(), code));
            }
            !out
        });
        report
    }
}
