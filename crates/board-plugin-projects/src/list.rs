//! `list`: each project in this board and the boards it mounts, with its
//! board, status and reason, parent, realm, repositories, counts and last
//! activity.

use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose, Ref, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::members::{last_activity, members};
use crate::read::{Held, Unreadable, projects, questions_under, waiting};
use crate::records::{Project, Status};
use crate::show::tasks::{listed_roots, tally, trees};

/// No input.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListInput")]
pub(crate) struct Input {}

/// Each project by path, and each record of the project type that cannot
/// be listed, with Board's code for it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListOutput")]
pub(crate) struct Output {
    projects: Vec<Row>,
    unreadable: Vec<Unreadable>,
}

/// What a project holds that the counts read: its children, the root
/// tasks it lists, the open and done tasks in their trees (null when
/// `tasks.tree` cannot answer), the questions waiting in its folder (null
/// when `plans.open` cannot answer), its decisions, its answers, and every
/// other record or Markdown file in its folder.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Counts {
    pub(crate) children: usize,
    pub(crate) tasks: usize,
    pub(crate) tasks_open: Option<usize>,
    pub(crate) tasks_done: Option<usize>,
    pub(crate) questions: Option<usize>,
    pub(crate) decisions: usize,
    pub(crate) answers: usize,
    pub(crate) records: usize,
}

/// One project. `board` is the mount of the board that holds it, `/` for
/// this board; `parent`, `realm` and `repositories` are logical paths in
/// this board; `reason` says why it is paused or dropped; and
/// `last_activity` is the latest time a plans record in its folder states,
/// or null.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Row {
    #[schemars(with = "Ref<Project>")]
    path: String,
    name: String,
    #[schemars(with = "BoardPath")]
    board: String,
    #[schemars(with = "Prose")]
    title: String,
    status: Status,
    #[schemars(with = "Option<Prose>")]
    reason: Option<String>,
    #[schemars(with = "Option<Ref<Project>>")]
    parent: Option<String>,
    #[schemars(with = "Ref<Project>")]
    realm: String,
    #[schemars(with = "Vec<Ref>")]
    repositories: Vec<String>,
    counts: Counts,
    #[schemars(with = "Option<Timestamp>")]
    last_activity: Option<String>,
}

pub(crate) fn list(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {} = PluginError::read_input("projects", "list", input)?;
    let found = projects(host)?;
    let folders: Vec<&str> = found.projects.values().map(Held::folder).collect();
    let mut members = members(host, &folders)?;
    let questions = waiting(host, "/").ok();
    let rows = (found.projects.values())
        .map(|held| {
            let folder = held.folder();
            let held_members = members.remove(folder).unwrap_or_default();
            let questions = (questions.as_deref()).map(|waiting| questions_under(waiting, folder));
            let decisions = held_members
                .iter()
                .filter(|each| each.is_decision())
                .count();
            let answers = held_members.iter().filter(|each| each.is_answer()).count();
            let records =
                (held_members.len()).saturating_sub(decisions + answers + questions.unwrap_or(0));
            let tallied = trees(host, &listed_roots(held))
                .ok()
                .map(|rows| tally(&rows));
            Row {
                path: held.path.clone(),
                name: held.name.clone(),
                board: held.board.clone(),
                title: held.record.title.clone(),
                status: held.record.status,
                reason: held.record.reason.clone(),
                parent: held.parent(),
                realm: found.lineage(&held.path).1,
                repositories: (held.record.repositories.iter())
                    .map(|stored| held.logical(stored))
                    .collect(),
                counts: Counts {
                    children: found.children(&held.path).len(),
                    tasks: held.record.tasks.len(),
                    tasks_open: tallied.map(|(open, _)| open),
                    tasks_done: tallied.map(|(_, done)| done),
                    questions,
                    decisions,
                    answers,
                    records,
                },
                last_activity: last_activity(&held_members),
            }
        })
        .collect();
    let output = Output {
        projects: rows,
        unreadable: found.unreadable,
    };
    Ok(serde_json::to_value(output).expect("a listed project is strings and numbers"))
}
