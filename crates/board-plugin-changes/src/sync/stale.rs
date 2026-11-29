//! The sync that `advance` runs first when the day of the last sync is
//! before today: the same pass as `sync`, with a shorter deadline, that
//! warns in place of refusing.

use board_ops::{Host, PluginError};
use schemars::JsonSchema;
use serde::Serialize;

use super::{
    ADVANCE_SYNC_SECONDS, Deadline, GH_FAILED, NO_PULL_REQUEST, Pass, STALE, open_changes, pass,
};
use crate::Warning;
use crate::board;
use crate::change::{SYNC_COMMAND, last_sync, record_sync, sync_reads, today};

/// A change the sync inside `advance` ended, and the phase it ended in.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub(crate) struct Ended {
    path: String,
    to: String,
}

/// What the sync that `advance` runs first did: the changes it ended,
/// which is none when it ran and ended nothing, and why it left the day of
/// the last sync as it was, when it did.
#[derive(Debug, Default)]
pub(crate) struct Stale {
    pub(crate) ran: bool,
    pub(crate) ended: Vec<Ended>,
    pub(crate) warnings: Vec<Warning>,
}

/// Runs the sync first when the day of the last sync is before today and
/// sync has a change to read, the test `open` warns by, and says what it
/// did. Its gh calls take at most 30 seconds in all. A sync cut short at
/// that deadline writes the moves it made and records no day; one that gh
/// fails, or whose write is refused, writes nothing. Either warns, and
/// never refuses the advance.
pub(crate) fn sync_if_stale(host: &dyn Host) -> Stale {
    if !last_sync(host, true).stale() {
        return Stale::default();
    }
    match stale_sync(host) {
        Ok(stale) => stale,
        Err(error) => Stale {
            ran: true,
            ended: Vec::new(),
            warnings: vec![if error.code == GH_FAILED {
                Warning {
                    code: GH_FAILED,
                    detail: error.message,
                }
            } else {
                Warning {
                    code: STALE,
                    detail: format!(
                        "the sync that advance runs first ended no change, though a task it \
                         closed at merge before then stays closed: {}",
                        error.message
                    ),
                }
            }],
        },
    }
}

/// The sync of [`sync_if_stale`], or why it wrote nothing.
fn stale_sync(host: &dyn Host) -> Result<Stale, PluginError> {
    let open = open_changes(host)?;
    if !(open.iter()).any(|(path, change, _)| sync_reads(path, change)) {
        return Ok(Stale::default());
    }
    let Pass {
        entries,
        lines,
        cut,
    } = pass(host, open, Deadline::after(ADVANCE_SYNC_SECONDS), false)?;
    if !lines.is_empty() {
        board::put(host, &lines)?;
    }
    let mut ended = Vec::new();
    let mut warnings = Vec::new();
    for entry in entries {
        if let Some(to) = entry.to {
            ended.push(Ended {
                path: entry.path,
                to,
            });
        } else if let Some(code) = entry.code.filter(|code| *code != NO_PULL_REQUEST) {
            // Sync left this change as it was for a reason someone must
            // act on, such as an open task on a merged pull request.
            warnings.push(Warning {
                code,
                detail: format!("{}: {}", entry.path, entry.detail),
            });
        }
    }
    if let Some(failed) = cut {
        let count = match ended.len() {
            1 => "1 change".to_owned(),
            count => format!("{count} changes"),
        };
        warnings.push(Warning {
            code: STALE,
            detail: format!(
                "`gh api {}` {}, so the sync that advance runs first ended {count} and did not \
                 read the rest or record today; run `{SYNC_COMMAND}` to finish it",
                failed.endpoint, failed.why
            ),
        });
    } else if let Some(why) = record_sync(host, &today(host).to_string()) {
        warnings.push(Warning {
            code: STALE,
            detail: why,
        });
    }
    Ok(Stale {
        ran: true,
        ended,
        warnings,
    })
}
