//! `attach-project` and `detach-project`: write or remove the join of one
//! workspace on this machine to one project, and the project rows `list`
//! prints.

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use board_plugin::shape::{Actor, Person, Prose, Record, SessionId, Slug, Tag};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::attach::{found, no_id};
use crate::board::{self, Held, held, logical, refusal, refused, warning};
use crate::list::{Joined, Status};
use crate::machine;
use crate::mxv::{self, Listing};
use crate::records::{PROJECT_TYPE, WorkspaceProject};

/// The project a workspace works on, and who says so.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AttachProjectInput")]
pub(crate) struct AttachInput {
    /// The project's name, such as board, or its path, such as /projects/board.md.
    #[schemars(length(min = 1))]
    project: String,
    /// The mxv workspace's name; the workspace that holds the caller's directory when left out.
    #[schemars(length(min = 1))]
    workspace: Option<String>,
    /// The session that attaches it, by its local_ id.
    #[schemars(with = "Option<SessionId>")]
    session: Option<String>,
    /// The program that attaches it, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    program: Option<String>,
    /// The person who attaches it, such as ana.
    #[schemars(with = "Option<Person>")]
    person: Option<String>,
    /// The name the agent that attaches it was given.
    #[schemars(with = "Option<Prose>")]
    agent: Option<String>,
}

/// The join after the call: its path, the machine and workspace it names,
/// the project's path and the workspace's id, whether this call wrote it,
/// and whether it replaced a join of an earlier workspace of the same name.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AttachProjectOutput")]
pub(crate) struct AttachOutput {
    path: String,
    machine: String,
    workspace: String,
    project: String,
    workspace_id: String,
    written: bool,
    replaced: bool,
}

/// The project whose join to remove, and the workspace it joins.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DetachProjectInput")]
pub(crate) struct DetachInput {
    /// The project's name, such as board, or its path, such as /projects/board.md.
    #[schemars(length(min = 1))]
    project: String,
    /// The mxv workspace's name, which needs no mxv; the workspace that holds the caller's directory when left out.
    #[schemars(length(min = 1))]
    workspace: Option<String>,
}

/// The join's path, and whether this call removed it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DetachProjectOutput")]
pub(crate) struct DetachOutput {
    path: String,
    removed: bool,
}

/// The project's name from `given`, a slug such as `board` or the path
/// `/projects/board.md`, or `places::call::bad_input`.
pub(crate) fn name(given: &str) -> Result<String, PluginError> {
    let name = (given.strip_prefix("/projects/"))
        .map_or(Some(given), |rest| rest.strip_suffix(".md"))
        .filter(|name| is_slug(name));
    name.map(str::to_owned).ok_or_else(|| {
        refusal(
            "places::call::bad_input",
            format!(
                "{given} names no project: pass its name, such as board, or its path, such as \
                 /projects/board.md"
            ),
            &[("project", given)],
        )
    })
}

/// Whether `name` is a slug, as `Slug` admits: runs of a to z and 0 to 9
/// joined by single hyphens.
fn is_slug(name: &str) -> bool {
    name.split('-').all(|run| {
        !run.is_empty()
            && run
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

/// The project's record path, `/projects/<name>.md`.
pub(crate) fn project_path(name: &str) -> String {
    format!("/projects/{name}.md")
}

/// The join's path, `/places/<machine>/<workspace>/projects/<name>`.
fn join_path(machine: &str, workspace: &str, name: &str) -> Result<LogicalPath, PluginError> {
    logical(&format!("/places/{machine}/{workspace}/projects/{name}"))
}

/// Writes the join at `/places/<machine>/<workspace>/projects/<name>`
/// unless the same join is there.
pub(crate) fn attach_project(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let AttachInput {
        project,
        workspace,
        session,
        program,
        person,
        agent,
    } = PluginError::read_input("places", "attach-project", input)?;
    let name = name(&project)?;
    let machine = machine::read(host)?;
    let workspaces = mxv::list(host, Listing::Live)?;
    let found = found(host, &workspaces, workspace.as_deref())?;
    let Some(id) = found.id.clone() else {
        return Err(no_id(found));
    };
    check_project(host, &name)?;
    let path = join_path(&machine, &found.name, &name)?;
    let record = WorkspaceProject {
        tag: Tag::default(),
        workspace: format!("/places/{machine}/{}", found.name),
        project: project_path(&name),
        workspace_id: id.clone(),
        since: board_model::utc_seconds(host.settings().now),
        by: Actor::of(session, program, person, agent),
    };
    let (written, replaced) = match board::get(host, &path)? {
        Held::Nothing => {
            let line = json!({"path": path.as_str(), "expect": "none", "record": record});
            board::put(host, &[line])?;
            (true, false)
        }
        Held::Other => return Err(unreadable(&path)),
        Held::Record(held, blob) => {
            let held = read_join(&path, &held)?;
            if held.workspace_id == id && held.project == record.project {
                (false, false)
            } else {
                let line = json!({"path": path.as_str(), "expect": blob, "record": record});
                board::put(host, &[line])?;
                (true, held.workspace_id != id)
            }
        }
    };
    let output = AttachOutput {
        path: path.to_string(),
        machine,
        workspace: found.name.clone(),
        project: record.project,
        workspace_id: id,
        written,
        replaced,
    };
    Ok(serde_json::to_value(output).expect("the output is plain strings and booleans"))
}

/// Removes the join at `/places/<machine>/<workspace>/projects/<name>`.
pub(crate) fn detach_project(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let DetachInput { project, workspace } =
        PluginError::read_input("places", "detach-project", input)?;
    let name = name(&project)?;
    let machine = machine::read(host)?;
    let workspace = if let Some(workspace) = workspace {
        workspace
    } else {
        let workspaces = mxv::list(host, Listing::Live)?;
        found(host, &workspaces, None)?.name.clone()
    };
    let path = join_path(&machine, &workspace, &name)?;
    let removed = match board::get(host, &path)? {
        Held::Nothing => false,
        Held::Other => return Err(unreadable(&path)),
        Held::Record(held, blob) => {
            read_join(&path, &held)?;
            let line = json!({
                "path": path.as_str(),
                "expect": blob,
                "remove": true,
                "ignore_unmatch": true,
            });
            board::put(host, &[line])?.absent.is_empty()
        }
    };
    let output = DetachOutput {
        path: path.to_string(),
        removed,
    };
    Ok(serde_json::to_value(output).expect("the output is a string and a boolean"))
}

/// Refuses `name` unless `/projects/<name>.md` is a project record or
/// `/projects/<name>/` is a folder, which a project not yet migrated to a
/// record is.
fn check_project(host: &dyn Host, name: &str) -> Result<(), PluginError> {
    let path = project_path(name);
    let wrong = |what: &str| {
        refusal(
            "places::project::wrong_type",
            format!("{path} is {what}, not a {PROJECT_TYPE} record; fix the record"),
            &[("project", &path)],
        )
    };
    let record = board::get(host, &logical(&path)?)?;
    if let Held::Record(record, _) = &record {
        return if record["$type"] == PROJECT_TYPE {
            Ok(())
        } else {
            let held = record["$type"].as_str().unwrap_or("untyped");
            Err(wrong(&format!("a {held} record")))
        };
    }
    match board::get(host, &logical(&format!("/projects/{name}"))?)? {
        Held::Other => Ok(()),
        _ if matches!(record, Held::Other) => Err(wrong("a file that is not a record")),
        _ => Err(refusal(
            "places::project::not_found",
            format!(
                "no project is at {path} or /projects/{name}/; run `board ls /projects` for the \
                 projects' names"
            ),
            &[("project", &path)],
        )),
    }
}

/// The project join held at `path`, or `places::record::unreadable`.
fn read_join(path: &LogicalPath, held: &Value) -> Result<WorkspaceProject, PluginError> {
    if held["$type"] != WorkspaceProject::TYPE {
        return Err(unreadable(path));
    }
    WorkspaceProject::deserialize(held).map_err(|_| unreadable(path))
}

fn unreadable(path: &LogicalPath) -> PluginError {
    refusal(
        "places::record::unreadable",
        format!(
            "{path} holds no {} record this plugin reads; run `board check {path}` and fix it",
            WorkspaceProject::TYPE
        ),
        &[("path", path.as_str())],
    )
}

/// One project join `list` prints: its path, the machine's label, the
/// workspace's name, the id the join holds, when it was written, its
/// project and the workspace's status.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListedProjectJoin")]
pub(crate) struct Row {
    path: String,
    machine: String,
    workspace: String,
    workspace_id: String,
    since: String,
    project: Listed,
    status: Status,
}

/// The project a join names: its name, its path, and its title and status,
/// each null for a folder project or a project that cannot be read.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListedProject")]
pub(crate) struct Listed {
    name: String,
    path: String,
    title: Option<String>,
    status: Option<String>,
}

/// The rows of `joins`, each project read in one call. A project that is
/// another record type keeps null title and status, with a warning.
pub(crate) fn rows(host: &dyn Host, joins: Vec<(Joined, Status)>) -> Result<Vec<Row>, PluginError> {
    let paths: Vec<Option<LogicalPath>> = (joins.iter())
        .map(|(joined, _)| joined.target.parse().ok())
        .collect();
    let readable: Vec<LogicalPath> = paths.iter().flatten().cloned().collect();
    let mut answers = (host.get_each(&readable))
        .map_err(|error| refused("get", &error.refusal("get")))?
        .into_iter();
    let mut rows = Vec::new();
    for ((joined, status), path) in joins.into_iter().zip(paths) {
        let mut project = Listed {
            name: joined.name.clone(),
            path: joined.target.clone(),
            title: None,
            status: None,
        };
        if path.is_some() {
            match answers.next().map(|answer| answer.map(held)) {
                Some(Ok(Ok(Held::Record(record, _)))) if record["$type"] == PROJECT_TYPE => {
                    project.title = record["title"].as_str().map(str::to_owned);
                    project.status = record["status"].as_str().map(str::to_owned);
                }
                Some(Ok(Ok(Held::Record(record, _)))) => {
                    let held = record["$type"].as_str().unwrap_or("untyped");
                    host.warn(&warning(&refusal(
                        "places::project::wrong_type",
                        format!(
                            "{} is a {held} record, not a {PROJECT_TYPE} record, so list prints \
                             no title or status for it",
                            project.path
                        ),
                        &[("project", &project.path)],
                    )));
                }
                Some(Ok(Err(error))) => host.warn(&warning(&error)),
                // A folder project has no record until it is migrated, and
                // a project not found keeps its row with null fields.
                _ => {}
            }
        }
        rows.push(Row {
            path: joined.path,
            machine: joined.machine,
            workspace: joined.workspace,
            workspace_id: joined.workspace_id,
            since: joined.since,
            project,
            status,
        });
    }
    Ok(rows)
}
