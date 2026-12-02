//! `here`: this machine, the workspace that holds the caller's directory,
//! and the joins of that workspace. A caller outside every workspace gets
//! a null workspace, not a refusal, so a plugin can ask without knowing.

use board_ops::{Host, PluginError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::list::{Joined, Kind, joins};
use crate::machine;
use crate::mxv::{self, Listing};

/// `here` takes nothing; the caller's directory says where it is.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "HereInput")]
pub(crate) struct Input {}

/// This machine's label, the workspace that holds the caller's directory
/// and its id, each null outside every workspace, and the joins that hold
/// the workspace's id. A workspace mxv prints with no id has no joins
/// here, since none can be told from an earlier workspace's.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "HereOutput")]
pub(crate) struct Output {
    machine: String,
    workspace: Option<String>,
    workspace_id: Option<String>,
    changes: Vec<ChangeJoin>,
    projects: Vec<ProjectJoin>,
}

/// A change join: its path and the change it names.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "HereChange")]
struct ChangeJoin {
    path: String,
    change: String,
}

/// A project join: its path, the project's name and the project's path.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "HereProject")]
struct ProjectJoin {
    path: String,
    name: String,
    project: String,
}

/// The workspace holding the caller's directory and its joins.
pub(crate) fn here(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {} = PluginError::read_input("places", "here", input)?;
    let machine = machine::read(host)?;
    let workspaces = mxv::list(host, Listing::Live)?;
    let holding =
        (host.settings().caller.as_deref()).and_then(|caller| mxv::holding(&workspaces, caller));
    let mut output = Output {
        machine,
        workspace: None,
        workspace_id: None,
        changes: Vec::new(),
        projects: Vec::new(),
    };
    if let Some(workspace) = holding {
        let prefix = format!("/places/{}/{}/", output.machine, workspace.name);
        let id = workspace.id.as_deref();
        let own = |joined: &Joined| {
            joined.workspace == workspace.name && Some(joined.workspace_id.as_str()) == id
        };
        output.changes = (joins(host, Kind::Change, &prefix)?.into_iter())
            .filter(own)
            .map(|joined| ChangeJoin {
                path: joined.path,
                change: joined.target,
            })
            .collect();
        output.projects = (joins(host, Kind::Project, &prefix)?.into_iter())
            .filter(own)
            .map(|joined| ProjectJoin {
                path: joined.path,
                name: joined.name,
                project: joined.target,
            })
            .collect();
        output.workspace = Some(workspace.name.clone());
        output.workspace_id.clone_from(&workspace.id);
    }
    Ok(serde_json::to_value(output).expect("the output is plain strings and lists"))
}
