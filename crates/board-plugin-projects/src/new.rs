//! `new`: writes a project at `/projects/<name>.md` with a one-line README.md
//! in each of its folders, in one commit, after every check passes.

use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Prose, Ref, Slug};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::frontmatter::record;
use crate::read::projects;
use crate::records::{Project, Status};
use crate::write::{
    PLACEHOLDERS, fields, free, parent, project_path, put, query, repositories, root_tasks,
    text_line,
};

/// The project to write.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NewInput")]
pub(crate) struct Input {
    /// The project's name, the slug of `/projects/<name>.md`, such as `board-app`.
    #[schemars(with = "Slug")]
    name: String,
    /// What the project is for, in one line.
    #[schemars(with = "Prose", length(min = 1))]
    title: String,
    /// The project this one is part of, by its name or record path, such as `home`.
    #[schemars(with = "Option<BoardPath>")]
    parent: Option<String>,
    /// The repository records the project changes, such as /repositories/crumbkit/board.
    #[serde(default)]
    #[schemars(with = "Vec<BoardPath>")]
    repositories: Vec<String>,
    /// The roots of its task trees, each a tasks/task/v3 task in this board's own tree with no parent.
    #[serde(default)]
    #[schemars(with = "Vec<BoardPath>")]
    tasks: Vec<String>,
    /// The project's brief, the record's Markdown body.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    brief: Option<String>,
}

/// The project written and every path the call wrote.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NewOutput")]
pub(crate) struct Output {
    #[schemars(with = "Ref<Project>")]
    path: String,
    #[schemars(with = "Vec<BoardPath>")]
    written: Vec<String>,
}

pub(crate) fn new(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {
        name,
        title,
        parent: given,
        repositories: repos,
        tasks,
        brief,
    } = PluginError::read_input("projects", "new", input)?;
    free(host, &name)?;
    let found = projects(host)?;
    let parent = given
        .as_deref()
        .map(|given| parent(&found, given, None))
        .transpose()?;
    repositories(host, &repos)?;
    root_tasks(host, &found, &tasks, None)?;
    let path = project_path(&name);
    let body = format!(
        "\n{}\n",
        brief.as_deref().unwrap_or(&format!("# {title}")).trim_end()
    );
    let text = record(
        &fields(
            &title,
            Status::Active,
            None,
            parent.as_deref(),
            &repos,
            &tasks,
        ),
        &body,
    );
    let mut lines = vec![text_line(&path, None, &text)];
    let mut written = vec![path.clone()];
    let placeholders: Vec<String> = (PLACEHOLDERS.iter())
        .map(|folder| format!("/projects/{name}/{folder}/README.md"))
        .collect();
    let held = held_files(host, &placeholders)?;
    for (folder, placeholder) in PLACEHOLDERS.iter().zip(&placeholders) {
        if held.contains(placeholder) {
            continue;
        }
        let line = format!("The {folder} of the {name} project.\n");
        lines.push(text_line(placeholder, None, &line));
        written.push(placeholder.clone());
    }
    put(host, &lines)?;
    Ok(serde_json::to_value(Output { path, written }).expect("the output is strings"))
}

/// Which of `paths` hold a file in this board's own tree.
fn held_files(host: &dyn Host, paths: &[String]) -> Result<Vec<String>, PluginError> {
    let listed: Vec<String> = paths.iter().map(|path| board_ops::literal(path)).collect();
    let sql = format!(
        "SELECT logical FROM entries WHERE source = 'worktree' AND logical IN ({})",
        listed.join(", ")
    );
    Ok((query(host, &sql)?.into_iter())
        .filter_map(|row| row.first()?.as_str().map(str::to_owned))
        .collect())
}
