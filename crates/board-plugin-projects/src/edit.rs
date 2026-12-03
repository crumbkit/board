//! `edit`: sets a project's title, status and reason, parent, repositories
//! and root tasks, rewriting only those lines of its frontmatter, so its
//! body keeps every byte.

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose, Ref};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::frontmatter::with_keys;
use crate::read::{find, projects};
use crate::records::{Project, Status};
use crate::write::{parent, put, reason, repositories, root_tasks, text_line};
use crate::{refusal, refused};

/// The project and the fields to set; a field left out keeps its value,
/// and `reason` goes when the status leaves paused or dropped.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "EditInput")]
pub(crate) struct Input {
    /// The project's record in this board's own tree, such as /projects/board.md.
    #[schemars(with = "BoardPath")]
    path: String,
    /// What the project is for, in one line.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    title: Option<String>,
    /// The owner's intent: active, paused, done or dropped.
    status: Option<Status>,
    /// Why it is paused or dropped, which those statuses require.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    reason: Option<String>,
    /// The project it is part of, by its name or record path.
    #[schemars(with = "Option<BoardPath>")]
    parent: Option<String>,
    /// Every repository record it changes, replacing those it names.
    #[schemars(with = "Option<Vec<BoardPath>>")]
    repositories: Option<Vec<String>>,
    /// Every root task, replacing those it lists.
    #[schemars(with = "Option<Vec<BoardPath>>")]
    tasks: Option<Vec<String>>,
}

/// The project and whether the call changed it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "EditOutput")]
pub(crate) struct Output {
    #[schemars(with = "Ref<Project>")]
    path: String,
    changed: bool,
}

pub(crate) fn edit(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input("projects", "edit", input)?;
    let found = projects(host)?;
    let held = find(&found, &given.path)?;
    let path = held.path.clone();
    if held.board != "/" {
        return Err(refusal(
            "projects::project::not_local",
            format!(
                "{path} is a project of the board mounted at {}; edit it there",
                held.board
            ),
            &[("path", &path)],
        ));
    }
    let stored = &held.record;
    let status = given.status.unwrap_or(stored.status);
    let kept = given.reason.clone().or_else(|| {
        (matches!(status, Status::Paused | Status::Dropped)).then(|| stored.reason.clone())?
    });
    let kept = reason(status, kept)?;
    let mut values: Vec<(&str, Option<Value>)> = Vec::new();
    if let Some(title) = &given.title {
        values.push(("title", Some(json!(title))));
    }
    values.push(("status", Some(json!(status))));
    values.push(("reason", kept.map(|reason| json!(reason))));
    if let Some(given_parent) = &given.parent {
        let parent = parent(&found, given_parent, Some(&path))?;
        values.push(("parent", Some(json!(parent))));
    }
    if let Some(repos) = &given.repositories {
        repositories(host, repos)?;
        values.push(("repositories", (!repos.is_empty()).then(|| json!(repos))));
    }
    if let Some(tasks) = &given.tasks {
        root_tasks(host, &found, tasks, Some(&path))?;
        values.push(("tasks", (!tasks.is_empty()).then(|| json!(tasks))));
    }
    let logical: LogicalPath =
        (path.parse()).map_err(|_| refusal("projects::project::not_found", path.clone(), &[]))?;
    let read = (host.get_each(std::slice::from_ref(&logical)))
        .map_err(|error| refused("get", &error.refusal("get")))?;
    let report = (read.into_iter().next())
        .ok_or_else(|| refusal("projects::project::not_found", path.clone(), &[]))?
        .map_err(|error| refused("get", &error.refusal("get")))?;
    let board_model::Object::Blob(blob) = &report.location.object else {
        return Err(refusal("projects::project::not_found", path.clone(), &[]));
    };
    let text = String::from_utf8_lossy(&report.bytes).into_owned();
    let edited = with_keys(&text, &values).ok_or_else(|| {
        refusal(
            "projects::project::invalid",
            format!("{path} has no frontmatter block this call can edit"),
            &[("path", &path)],
        )
    })?;
    let changed = edited != text;
    if changed {
        put(host, &[text_line(&path, Some(&blob.to_string()), &edited)])?;
    }
    Ok(serde_json::to_value(Output { path, changed }).expect("the output is a string and a bool"))
}
