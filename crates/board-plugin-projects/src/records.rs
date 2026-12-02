//! The record type the plugin ships. Its schema is generated from this
//! struct; the file under `types/` is that schema, committed.

use board_model::REPOSITORY_TYPE;
use board_plugin::shape::{Prose, Record, Tag};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

pub mod proposal;

/// The folder that holds a board's projects, each at `<name>.md`, with its
/// members under `<name>/`.
pub const FOLDER: &str = "/projects/";

/// The type a project's root tasks hold.
pub const TASK_TYPE: &str = "tasks/task/v3";

/// The owner's intent for a project, which Board never computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Status {
    Active,
    Paused,
    Done,
    Dropped,
}

/// `projects/project/v1`: a project, the frontmatter of a Markdown record
/// at `/projects/<name>.md` whose body is its brief. Its members are the
/// records under `/projects/<name>/`. Every reference names a record in
/// the project's own board, so a project never holds a path into another
/// board; a task in another board is tracked through a local task that
/// stands for it.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "x-board-folder" = "/projects/",
    "if" = {"properties": {"status": {"enum": ["paused", "dropped"]}}},
    "then" = {"required": ["reason"]},
    "else" = {"not": {"required": ["reason"]}},
))]
pub struct Project {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// What the project is for, in one line.
    #[schemars(with = "Prose")]
    pub title: String,
    /// The owner's intent: active, paused, done or dropped.
    pub status: Status,
    /// Why the project is paused or dropped, which those statuses require
    /// and the others refuse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    pub reason: Option<String>,
    /// The project this one is part of. A project without one is a realm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "parent")]
    pub parent: Option<String>,
    /// The records of the repositories the project changes, such as
    /// /repositories/crumbkit/board.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(schema_with = "repositories")]
    pub repositories: Vec<String>,
    /// The roots of the project's task trees, each a task in the project's
    /// own board, which may stand for a task in another board.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(schema_with = "tasks")]
    pub tasks: Vec<String>,
}

impl Record for Project {
    const TYPE: &'static str = "projects/project/v1";
}

impl Project {
    /// The project an index row's `body` holds, read without its `$id`, or
    /// none when it is not one.
    pub fn from_body(body: &str) -> Option<Self> {
        let mut value: serde_json::Value = serde_json::from_str(body).ok()?;
        value.as_object_mut()?.remove(board_model::ID_KEY);
        Self::deserialize(value).ok()
    }
}

/// A reference to a record of `kind` in the record's own board, which
/// `x-board-local` makes `board check` hold it to.
fn local(kind: &str) -> Schema {
    json_schema!({
        "type": "string",
        "format": "board-ref",
        "x-board-type": kind,
        "x-board-local": true,
    })
}

/// `parent` names the project this one is part of, which share reads as a
/// whole.
fn parent(_: &mut SchemaGenerator) -> Schema {
    let mut schema = local(Project::TYPE);
    schema.insert("x-board-part-of".into(), true.into());
    schema
}

fn repositories(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "array", "items": local(REPOSITORY_TYPE)})
}

fn tasks(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "array", "items": local(TASK_TYPE)})
}
