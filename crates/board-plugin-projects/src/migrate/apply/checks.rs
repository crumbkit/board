//! The checks each entry passes before anything is written: its task
//! still holds the proposal's blob, its name is free, its status and reason
//! agree, and its parent is a project or an entry that is applied.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::PluginError;

use crate::migrate::output::{EntryRow, State};
use crate::migrate::survey::{ProjectTask, Survey};
use crate::records::proposal::Entry;
use crate::records::{FOLDER, Status};
use crate::refusal;

/// Why `entry` cannot be applied, or none.
pub(super) fn check(
    survey: &Survey,
    tasks: &BTreeMap<&str, &ProjectTask>,
    entry: &Entry,
) -> Option<PluginError> {
    if entry.skip {
        return None;
    }
    let held = tasks.get(entry.task.as_str());
    let Some(task) = held.filter(|task| task.blob == entry.blob) else {
        return Some(changed(
            entry,
            "changed since the proposal read it, or is no longer a v2 project task",
        ));
    };
    // `recorded` is read from the board, never trusted from the proposal:
    // only a project of this name that lists the task's stand-in counts.
    let recorded = survey.recorded(task);
    if entry.recorded != recorded.is_some_and(|name| name == entry.name) {
        return Some(changed(
            entry,
            "has a recorded flag that the board does not bear out: no project of that name \
             lists its stand-in, or one does and the flag is not set",
        ));
    }
    let pointed =
        (survey.pointers.iter()).any(|each| each.path == format!("{FOLDER}{}", entry.name));
    if !entry.recorded && (survey.projects.contains(&entry.name) || pointed) {
        return Some(refusal(
            "projects::name::taken",
            format!("the project name {} is taken", entry.name),
            &[("name", &entry.name)],
        ));
    }
    let needs = matches!(entry.status, Status::Paused | Status::Dropped);
    if needs != entry.reason.is_some() {
        return Some(refusal(
            "projects::status::reason",
            format!(
                "the entry for {} needs a reason exactly when it is paused or dropped",
                entry.task
            ),
            &[("task", &entry.task)],
        ));
    }
    None
}

/// `projects::task::changed` for `entry`, saying `why`.
fn changed(entry: &Entry, why: &str) -> PluginError {
    let mut refused = refusal(
        "projects::task::changed",
        format!("the entry for {} {why}", entry.task),
        &[("task", &entry.task)],
    );
    refused.hint = Some(
        "run `board projects migrate --out <path>` again and edit the new proposal".to_owned(),
    );
    refused
}

/// Refuses each entry whose parent names neither a project of this board
/// nor an entry that is applied, until no more are refused.
pub(super) fn refuse_orphans(survey: &Survey, entries: &[Entry], rows: &mut [EntryRow]) {
    loop {
        let applied: BTreeSet<&str> = (entries.iter().zip(rows.iter()))
            .filter(|(_, row)| matches!(row.state, State::Proposed | State::Recorded))
            .map(|(entry, _)| entry.name.as_str())
            .collect();
        let mut changed = false;
        for (entry, row) in entries.iter().zip(rows.iter_mut()) {
            let Some(parent) = &entry.parent else {
                continue;
            };
            let known = survey.projects.contains(parent) || applied.contains(parent.as_str());
            if row.state == State::Proposed && !known {
                row.refuse(&refusal(
                    "projects::parent::not_found",
                    format!("{parent} is neither a project nor an entry that is applied"),
                    &[("parent", parent)],
                ));
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}
