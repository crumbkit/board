//! The local stand-in task for a far project task: its foreign reference,
//! through `foreign.add`, and a free path under /tasks/ for it.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::{Host, PluginError};
use serde_json::{Value, json};

use super::checks::refuse_orphans;
use crate::migrate::output::{EntryRow, State};
use crate::migrate::survey::{ProjectTask, Survey};
use crate::records::proposal::{Entry, Proposal};

/// The foreign reference that stands for `entry`'s far task, through
/// `foreign.add`, which runs the boundary on its title first.
fn stand_in(host: &dyn Host, entry: &Entry) -> Result<String, PluginError> {
    let call: board_plugin::Target = "foreign.add"
        .parse()
        .expect("foreign.add is <plugin>.<capability>");
    let input = json!({"title": entry.title, "target": entry.task, "name": entry.name});
    let report = host.call(&call, &input).map_err(|refused| {
        let mut fields = serde_json::Map::new();
        fields.insert("cause".to_owned(), json!(refused.code.as_str()));
        fields.insert("task".to_owned(), json!(entry.task));
        PluginError {
            code: "projects::stand_in::refused".to_owned(),
            message: format!(
                "foreign.add refused the stand-in for {}: {}",
                entry.task, refused.message
            ),
            fields,
            hint: refused.hint.clone(),
        }
    })?;
    Ok((report.output.get("path").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned())
}

/// A path under /tasks/ in this board's own tree that holds nothing:
/// `<name>.md`, else `<name>-2.md` and on.
fn free_task(
    host: &dyn Host,
    name: &str,
    taken: &mut BTreeSet<String>,
) -> Result<String, PluginError> {
    let held = crate::write::own_records(
        host,
        &(1..=20)
            .map(|number| task_path(name, number))
            .collect::<Vec<_>>(),
    )?;
    let free = (1..=20)
        .map(|number| task_path(name, number))
        .find(|path| !held.contains_key(path) && !taken.contains(path))
        .unwrap_or_else(|| task_path(name, 21));
    taken.insert(free.clone());
    Ok(free)
}

fn task_path(name: &str, number: usize) -> String {
    if number == 1 {
        format!("/tasks/{name}.md")
    } else {
        format!("/tasks/{name}-{number}.md")
    }
}

/// The stand-in path for each far task of an entry that is applied, by
/// task, with the foreign reference of a stand-in still to write. A far
/// task that a stand-in already stands for reuses it; otherwise
/// `foreign.add` writes the reference, and an entry it refuses is refused
/// alone. Parents go first: an entry waits until no far entry above it is
/// still pending, and each refusal refuses its descendants at once, so
/// `foreign.add` never runs for an entry whose parent will not be written.
pub(super) fn stand_ins(
    host: &dyn Host,
    survey: &Survey,
    proposal: &Proposal,
    tasks: &BTreeMap<&str, &ProjectTask>,
    rows: &mut [EntryRow],
) -> Result<BTreeMap<String, (String, Option<String>)>, PluginError> {
    let entries = &proposal.projects;
    let far = |at: usize| (tasks.get(entries[at].task.as_str())).filter(|task| task.repo != "/");
    let mut pending: BTreeSet<usize> = (0..entries.len())
        .filter(|&at| {
            far(at).is_some() && rows[at].state == State::Proposed && !entries[at].recorded
        })
        .collect();
    let mut found = BTreeMap::new();
    let mut taken = BTreeSet::new();
    let mut forced = false;
    while !pending.is_empty() {
        let ready: Vec<usize> = (pending.iter().copied())
            .filter(|&at| forced || !waits(entries, &pending, at))
            .collect();
        // Parents that name each other in a loop have no first one; take
        // them in proposal order.
        forced = ready.is_empty();
        for at in ready {
            pending.remove(&at);
            let (entry, task) = (&entries[at], far(at).copied());
            let Some(task) = task.filter(|_| rows[at].state == State::Proposed) else {
                continue;
            };
            if let Some(existing) = survey.stand_in(task) {
                found.insert(entry.task.clone(), (existing.to_owned(), None));
                continue;
            }
            match stand_in(host, entry) {
                Ok(foreign) => {
                    let path = free_task(host, &entry.name, &mut taken)?;
                    found.insert(entry.task.clone(), (path, Some(foreign)));
                }
                Err(error) => {
                    rows[at].refuse(&error);
                    refuse_orphans(survey, entries, rows);
                }
            }
        }
    }
    Ok(found)
}

/// Whether the entry at `at` has an ancestor among the entries that is
/// still `pending`.
fn waits(entries: &[Entry], pending: &BTreeSet<usize>, at: usize) -> bool {
    let mut seen = BTreeSet::new();
    let mut parent = entries[at].parent.as_deref();
    while let Some(name) = parent {
        let Some(above) = entries
            .iter()
            .position(|each| each.name == name && !each.skip)
        else {
            return false;
        };
        if pending.contains(&above) {
            return true;
        }
        if !seen.insert(above) {
            return false;
        }
        parent = entries[above].parent.as_deref();
    }
    false
}
