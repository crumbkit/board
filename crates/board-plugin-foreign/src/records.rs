//! The record type the plugin ships. Its schema is generated from this
//! struct; the file under `types/` is that schema, committed.

use board_model::REPOSITORY_TYPE;
use board_plugin::shape::{Prose, Record, RecordId, Summary, Tag, Url};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// The folder that holds a board's foreign references.
pub const FOLDER: &str = "/foreign/";

/// `foreign/ref/v1`: a local record that stands for something outside this
/// board, so local records can name it with a typed reference. It names a
/// record in another board by that board's repository and the record's
/// stable id, a page by its URL, or neither for a thing that is only
/// named. It holds no path into another board and no copy of the far
/// record's title or status; `foreign.resolve` reads those live.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "x-board-folder" = "/foreign/",
    "dependentRequired" = {"board": ["id"], "id": ["board"]},
))]
pub struct ForeignRef {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// What the far thing is, in the creator's words.
    #[schemars(with = "Summary")]
    pub title: String,
    /// More about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>", length(min = 1))]
    pub description: Option<String>,
    /// The record of the repository of the board that holds the far
    /// record, such as /repositories/octo/notes. It names a record in this
    /// board's own tree, so a reference never crosses into another board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "repository")]
    pub board: Option<String>,
    /// The far record's stable id, which `board` requires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<RecordId>")]
    pub id: Option<String>,
    /// A page about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Url>")]
    pub url: Option<String>,
}

impl Record for ForeignRef {
    const TYPE: &'static str = "foreign/ref/v1";
}

impl ForeignRef {
    /// The reference an index row's `body` holds, read without its `$id`,
    /// or none when it is not one.
    pub fn from_body(body: &str) -> Option<Self> {
        let mut value: serde_json::Value = serde_json::from_str(body).ok()?;
        value.as_object_mut()?.remove("$id");
        Self::deserialize(value).ok()
    }

    /// Whether `other` holds the same fields.
    pub fn same(&self, other: &Self) -> bool {
        (
            &self.title,
            &self.description,
            &self.board,
            &self.id,
            &self.url,
        ) == (
            &other.title,
            &other.description,
            &other.board,
            &other.id,
            &other.url,
        )
    }
}

/// `board` names a repository record in the board's own tree, which
/// `x-board-local` makes `board check` hold it to.
fn repository(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "format": "board-ref",
        "x-board-type": REPOSITORY_TYPE,
        "x-board-local": true,
    })
}
