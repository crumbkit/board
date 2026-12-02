//! `check`: lists what stands between this board and a project record for
//! every project, and writes nothing. It is refused, so it exits 1, when
//! it lists anything.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::{Host, PluginError, literal};
use board_plugin::shape::BoardPath;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::read::{Found, projects};
use crate::records::FOLDER;
use crate::write::query;

/// No input.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckInput")]
pub(crate) struct Input {}

/// A clean board: `clean` is true and every list is empty. A board with a
/// problem is refused with `projects::check::found`, whose fields hold
/// these lists.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckOutput")]
pub(crate) struct Output {
    clean: bool,
    /// Folders under /projects/ in this board's own tree that hold a
    /// record and have no project record.
    #[schemars(with = "Vec<BoardPath>")]
    folders: Vec<String>,
    /// tasks/task/v2 tasks whose kind is project.
    #[schemars(with = "Vec<BoardPath>")]
    project_tasks: Vec<String>,
    /// Root tasks a project lists that have a parent.
    parented: Vec<Listed>,
    /// Tasks that two or more projects list.
    shared: Vec<Shared>,
    /// Projects whose parents lead back to themselves.
    #[schemars(with = "Vec<BoardPath>")]
    cycles: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Listed {
    #[schemars(with = "BoardPath")]
    project: String,
    #[schemars(with = "BoardPath")]
    task: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Shared {
    #[schemars(with = "BoardPath")]
    task: String,
    #[schemars(with = "Vec<BoardPath>")]
    projects: Vec<String>,
}

pub(crate) fn check(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {} = PluginError::read_input("projects", "check", input)?;
    let found = projects(host)?;
    let mut listing: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for held in found.projects.values() {
        for task in &held.record.tasks {
            (listing.entry(held.logical(task)).or_default()).push(held.path.clone());
        }
    }
    let parented_tasks = with_parent(host, &listing.keys().cloned().collect::<Vec<_>>())?;
    let parented = (listing.iter())
        .filter(|(task, _)| parented_tasks.contains(*task))
        .flat_map(|(task, projects)| {
            projects.iter().map(|project| Listed {
                project: project.clone(),
                task: task.clone(),
            })
        })
        .collect();
    let shared = (listing.iter())
        .filter(|(_, projects)| projects.len() > 1)
        .map(|(task, projects)| Shared {
            task: task.clone(),
            projects: projects.clone(),
        })
        .collect();
    let output = Output {
        folders: folders(host, &found)?,
        project_tasks: project_tasks(host)?,
        parented,
        shared,
        cycles: cycles(&found),
        clean: false,
    };
    let clean = output.folders.is_empty()
        && output.project_tasks.is_empty()
        && output.parented.is_empty()
        && output.shared.is_empty()
        && output.cycles.is_empty();
    let output = Output { clean, ..output };
    let value = serde_json::to_value(&output).expect("the output is strings and lists");
    if clean {
        return Ok(value);
    }
    let mut fields: Map<String, Value> = value.as_object().cloned().unwrap_or_default();
    fields.remove("clean");
    let counts: Vec<String> = (fields.iter())
        .filter_map(|(name, list)| {
            let count = list.as_array().map_or(0, Vec::len);
            (count > 0).then(|| format!("{count} {}", name.replace('_', " ")))
        })
        .collect();
    Err(PluginError {
        code: "projects::check::found".to_owned(),
        message: format!("the projects check found {}", counts.join(", ")),
        fields,
        hint: Some(
            "run `board projects migrate` for project tasks and folders, and `board projects \
             edit` for a project's parent or tasks"
                .to_owned(),
        ),
    })
}

/// The folders under /projects/ in this board's own tree that hold a
/// record and have no project record and no pointer.
fn folders(host: &dyn Host, found: &Found) -> Result<Vec<String>, PluginError> {
    let sql = "SELECT DISTINCT logical FROM records WHERE source = 'worktree' \
               AND logical GLOB '/projects/*/*'";
    let pointers = "SELECT path FROM entries WHERE source = 'worktree' \
                    AND path GLOB 'projects/*.json'";
    let pointed: BTreeSet<String> = (query(host, pointers)?.into_iter())
        .filter_map(|row| row.first()?.as_str().map(str::to_owned))
        .filter_map(|path| {
            Some(
                path.strip_suffix(".json")?
                    .strip_prefix("projects/")?
                    .to_owned(),
            )
        })
        .collect();
    let named: BTreeSet<String> = (query(host, sql)?.into_iter())
        .filter_map(|row| row.first()?.as_str().map(str::to_owned))
        .filter_map(|logical| Some(logical.strip_prefix(FOLDER)?.split('/').next()?.to_owned()))
        .collect();
    Ok((named.into_iter())
        .filter(|name| !pointed.contains(name))
        .filter(|name| !found.projects.contains_key(&format!("{FOLDER}{name}.md")))
        .map(|name| format!("{FOLDER}{name}"))
        .collect())
}

/// The tasks/task/v2 tasks whose kind is project, by path.
pub(crate) fn project_tasks(host: &dyn Host) -> Result<Vec<String>, PluginError> {
    let sql = "SELECT logical FROM records WHERE type = 'tasks/task/v2' \
               AND logical IS NOT NULL AND json_extract(body, '$.kind') = 'project' \
               ORDER BY logical";
    Ok((query(host, sql)?.into_iter())
        .filter_map(|row| row.first()?.as_str().map(str::to_owned))
        .collect())
}

/// Which of `tasks` hold a `parent`.
fn with_parent(host: &dyn Host, tasks: &[String]) -> Result<BTreeSet<String>, PluginError> {
    if tasks.is_empty() {
        return Ok(BTreeSet::new());
    }
    let listed: Vec<String> = tasks.iter().map(|task| literal(task)).collect();
    let sql = format!(
        "SELECT logical FROM records WHERE logical IN ({}) \
         AND json_extract(body, '$.parent') IS NOT NULL",
        listed.join(", ")
    );
    Ok((query(host, &sql)?.into_iter())
        .filter_map(|row| row.first()?.as_str().map(str::to_owned))
        .collect())
}

/// The projects whose chain of parents comes back to themselves.
fn cycles(found: &Found) -> Vec<String> {
    (found.projects.values())
        .filter(|held| {
            let mut seen = BTreeSet::new();
            let mut at = held.parent();
            while let Some(parent) = at {
                if parent == held.path {
                    return true;
                }
                if !seen.insert(parent.clone()) {
                    return false;
                }
                at = found
                    .projects
                    .get(&parent)
                    .and_then(crate::read::Held::parent);
            }
            false
        })
        .map(|held| held.path.clone())
        .collect()
}
