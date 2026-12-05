//! The checks each entry passes before anything is written: its task
//! still holds the proposal's blob, a far task shares its name or title
//! with no project of the owner's, its name is free, its status and reason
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
    // only a project that holds the task's name, title and body as its
    // brief, and lists no root task, counts.
    if entry.recorded.then_some(entry.name.as_str()) != survey.recorded(task) {
        return Some(changed(
            entry,
            "does not match the board: a run of migrate already wrote this task's project \
             under another name or with the flag unset, or no project of this name holds its \
             name, title and body",
        ));
    }
    if let Some(project) = survey.collides(task) {
        let mut refused = refusal(
            "projects::project::collides",
            format!(
                "{} shares its name or title with {FOLDER}{project}.md, a project migrate did \
                 not write for it",
                entry.task
            ),
            &[
                ("task", &entry.task),
                ("project", &format!("{FOLDER}{project}.md")),
            ],
        );
        // A project an interrupted run wrote from an entry the owner edited
        // no longer has the task's name or title, so it collides; renaming
        // it apart would leave it as a duplicate.
        refused.hint = Some(format!(
            "if a run of migrate wrote {FOLDER}{project}.md from an edited entry and stopped, \
             the project counts as recorded only when its name is the task's file-name slug, \
             alone or with a `-<n>` suffix: rename the project to such a name if it has another, \
             give the project the task's title or the task the project's title, and run migrate \
             again; otherwise set `skip: true` to leave {task} as it is, or rename or retitle \
             {FOLDER}{project}.md or the task so they share neither, and run migrate again",
            task = entry.task
        ));
        return Some(refused);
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

/// Refuses, as `projects::name::taken`, each entry that would apply after
/// an earlier one with the same name, so two entries never write one
/// project.
pub(super) fn refuse_repeated(entries: &[Entry], rows: &mut [EntryRow]) {
    let mut seen = BTreeSet::new();
    for (entry, row) in entries.iter().zip(rows.iter_mut()) {
        if row.state == State::Proposed && !seen.insert(entry.name.as_str()) {
            row.refuse(&refusal(
                "projects::name::taken",
                format!(
                    "another entry in the proposal is already named {}",
                    entry.name
                ),
                &[("name", &entry.name)],
            ));
        }
    }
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
