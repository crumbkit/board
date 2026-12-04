//! The change's plan as the gates, `next`, `brief`, `ask` and `changes pr`
//! read it: the text Board holds for a board plan, or for a plan kept in a
//! repository file, that file's text at the change's head.

use board_ops::{Host, PluginError};

use crate::board::get_text;
use crate::change::plan_at;
use crate::plan::file::{self, Unread};
use crate::records::{ChangeRecord, PlanRecord};

/// The text of the change's plan, or none when it names none, nothing is
/// there, or its plan is kept in a file the reader does not read
/// ([`plan_read`]).
pub(crate) fn plan_text(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
) -> Result<Option<String>, PluginError> {
    Ok(plan_read(host, path, change)?.text)
}

/// The change's plan as the gates and `changes pr` read it: its text, the
/// repository file a plan kept in a file is kept in, and why that file's
/// text was not read.
#[derive(Debug, Default)]
pub(crate) struct PlanRead {
    pub(crate) text: Option<String>,
    pub(crate) kept_in: Option<String>,
    pub(crate) unread: Option<Unread>,
}

/// The plan of the change at `path`, as [`read_record`] reads the record
/// it names; nothing when it names no plan Board reads.
pub(crate) fn plan_read(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
) -> Result<PlanRead, PluginError> {
    let Some(plan) = &change.plan else {
        return Ok(PlanRead::default());
    };
    match plan_at(host, plan)? {
        Some((record, _)) => read_record(host, path, change, &record),
        None => Ok(PlanRead::default()),
    }
}

/// The plan `record` of the change at `path`: the text Board holds at its
/// `text`, or for a record that names a file, that file's text at the
/// change's head when the head holds the blob the record names
/// (`plan::file::read`). A record with no file is read as it always was.
pub(crate) fn read_record(
    host: &dyn Host,
    path: &str,
    change: &ChangeRecord,
    record: &PlanRecord,
) -> Result<PlanRead, PluginError> {
    let Some(file) = &record.file else {
        return Ok(PlanRead {
            text: get_text(host, &record.text)?,
            ..PlanRead::default()
        });
    };
    let kept_in = Some(file.path.clone());
    Ok(match file::read(host, path, change, file)? {
        Ok(text) => PlanRead {
            text: Some(text),
            kept_in,
            unread: None,
        },
        Err(unread) => PlanRead {
            text: None,
            kept_in,
            unread: Some(unread),
        },
    })
}
