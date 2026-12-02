//! The local stand-in task for a far project task: its foreign reference,
//! through `foreign.add`, and a free path under /tasks/ for it.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::{Host, PluginError};
use serde_json::{Value, json};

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
/// alone.
pub(super) fn stand_ins(
    host: &dyn Host,
    survey: &Survey,
    proposal: &Proposal,
    tasks: &BTreeMap<&str, &ProjectTask>,
    rows: &mut [EntryRow],
) -> Result<BTreeMap<String, (String, Option<String>)>, PluginError> {
    let mut found = BTreeMap::new();
    let mut taken = BTreeSet::new();
    for (entry, row) in proposal.projects.iter().zip(rows.iter_mut()) {
        let Some(far) = (tasks.get(entry.task.as_str())).filter(|task| task.repo != "/") else {
            continue;
        };
        if row.state != State::Proposed || entry.recorded {
            continue;
        }
        if let Some(existing) = survey.stand_in(far) {
            found.insert(entry.task.clone(), (existing.to_owned(), None));
            continue;
        }
        match stand_in(host, entry) {
            Ok(foreign) => {
                let path = free_task(host, &entry.name, &mut taken)?;
                found.insert(entry.task.clone(), (path, Some(foreign)));
            }
            Err(error) => row.refuse(&error),
        }
    }
    Ok(found)
}
