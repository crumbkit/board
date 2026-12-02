//! `projects/proposal/v1`: what `migrate` proposes, which the owner edits
//! before `migrate --plan <path> --yes` applies it.

use board_plugin::shape::{ObjectId, PathKey, Prose, Record, Slug, Tag, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Status;

/// `projects/proposal/v1`: the frontmatter of a Markdown record that
/// proposes a project record for each `tasks/task/v2` project task this
/// board and the notes repositories it mounts directly hold, and what
/// becomes of each `/projects/<name>` pointer. Its paths are logical paths
/// in this board, typed as path keys because they cross mounts and
/// applying the proposal deletes some of them, so `board check` must not
/// follow them.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// When the board was read.
    #[schemars(with = "Timestamp")]
    pub made: String,
    /// One entry for each project task.
    #[serde(default)]
    pub projects: Vec<Entry>,
    /// One entry for each pointer under /projects/.
    #[serde(default)]
    pub pointers: Vec<Pointer>,
}

impl Record for Proposal {
    const TYPE: &'static str = "projects/proposal/v1";
}

/// The project record one project task becomes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The project's name, the slug of `/projects/<name>.md`.
    #[schemars(with = "Slug")]
    pub name: String,
    /// The project's title, the task's.
    #[schemars(with = "Prose")]
    pub title: String,
    /// The project's status: active for an open task, and done or dropped
    /// as the task's.
    pub status: Status,
    /// Why the project is paused or dropped, which those statuses require.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    pub reason: Option<String>,
    /// Leave this entry out of the run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip: bool,
    /// Another entry's or project's name, the project this one is part of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Slug>")]
    pub parent: Option<String>,
    /// The `tasks/task/v2` project task.
    #[schemars(with = "PathKey")]
    pub task: String,
    /// The task's blob when it was read; a task that no longer holds it
    /// refuses the entry.
    #[schemars(with = "ObjectId")]
    pub blob: String,
    /// Keep the task as the project's root task, because a record whose
    /// reference cannot move to the project names it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_task: bool,
    /// The /projects/ folder the task pairs with, whose records become the
    /// project's members.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<PathKey>")]
    pub folder: Option<String>,
    /// The folders the task has evidence for that it does not pair with,
    /// because another task claims them too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<PathKey>")]
    pub candidates: Vec<String>,
    /// Each record whose typed reference pairs the task with a folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
    /// The records whose references force `keep_task`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<PathKey>")]
    pub blocking: Vec<String>,
    /// The project and its stand-in task are already written, after a run
    /// that stopped before the notes repository's commit, so applying the
    /// entry rewrites only the far task.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recorded: bool,
}

/// A record whose typed reference pairs a task with a folder.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    /// Which typed reference pairs them.
    pub kind: EvidenceKind,
    /// The record that makes the reference.
    #[schemars(with = "PathKey")]
    pub record: String,
}

/// Which typed reference pairs them: a decision's `refs`, a question's
/// `blocks`, or the keeper map's `projects[].task` and `tasks`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum EvidenceKind {
    DecisionRefs,
    QuestionBlocks,
    KeeperMap,
}

/// A pointer at `/projects/<name>` into another board, the records whose
/// typed references pass through it, and whether to delete it: rewrite
/// those references to its target and name the `board rm` that removes
/// it, which only the owner may run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pointer {
    /// The pointer's path.
    #[schemars(with = "PathKey")]
    pub path: String,
    /// Where the pointer leads.
    #[schemars(with = "PathKey")]
    pub target: String,
    /// The records whose typed references pass through the pointer.
    #[serde(default)]
    #[schemars(with = "Vec<PathKey>")]
    pub refs: Vec<String>,
    /// Rewrite those references to the target and name the `board rm`
    /// that removes the pointer.
    pub delete: bool,
}
