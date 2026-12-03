//! The record types the plugin ships. Their schemas are generated from
//! these structs; the files under `types/` are those schemas, committed.
//! The v1 types keep the bytes the Python plugin shipped, so a board that
//! still holds v1 records reads them until `github migrate --apply`
//! rewrites them as v2. `$type` comes last, as it did, so `required` keeps
//! its order.
//!
//! [`Named`] reads a v2 record, and is the one place a reader derives a
//! pull request's or issue's repository, path and page from it.

use board_model::{REPOSITORIES, REPOSITORY_TYPE};
use board_plugin::shape::{
    Accepts, Actor, Digest, ObjectId, Prose, Record, Ref, RepoFile, Tag, Timestamp, Url,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A repository's record, which a v2 record names.
#[derive(Debug)]
pub enum Repository {}

impl Accepts for Repository {
    const TYPES: &'static [&'static str] = &[REPOSITORY_TYPE];
}

/// `github/pull/v2`: one pull request, at `/gh/<owner>/<repo>/pulls/<number>`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PullRecord {
    /// The record of the repository it belongs to, such as /repositories/octo/widgets.
    pub repository: Ref<Repository>,
    /// The number GitHub gave it in the repository.
    #[schemars(range(min = 1))]
    pub number: u64,
    /// Its title when the record was written; later edits on GitHub leave it as is.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    pub title: Option<String>,
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
}

impl Record for PullRecord {
    const TYPE: &'static str = "github/pull/v2";
}

/// `github/issue/v2`: one issue, at `/gh/<owner>/<repo>/issues/<number>`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueRecord {
    /// The record of the repository it belongs to, such as /repositories/octo/widgets.
    pub repository: Ref<Repository>,
    /// The number GitHub gave it in the repository.
    #[schemars(range(min = 1))]
    pub number: u64,
    /// Its title when the record was written; later edits on GitHub leave it as is.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    pub title: Option<String>,
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
}

impl Record for IssueRecord {
    const TYPE: &'static str = "github/issue/v2";
}

/// `github/review/v1`: one pull-request review Board posted, at
/// `/gh/<owner>/<repo>/reviews/<review_id>`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewRecord {
    /// The record of the pull request reviewed.
    #[schemars(with = "Ref<PullRecord>")]
    pub pull: String,
    /// The id GitHub gave the review.
    #[schemars(range(min = 1))]
    pub review_id: u64,
    /// The review's page on GitHub.
    #[schemars(with = "Url")]
    pub url: String,
    /// The commit the reviewer read, which GitHub pinned the review to.
    #[schemars(with = "ObjectId")]
    pub head: String,
    /// The pull request's head when Board read it, just before the post.
    #[schemars(with = "ObjectId")]
    pub pull_head: String,
    /// Whether a comment or request-changes review was posted on a commit
    /// older than the pull request's head; always false for an approval.
    pub stale: bool,
    /// What the review asks of the pull request.
    pub verdict: Verdict,
    /// The review's body, in Markdown; left out when it had none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>", length(min = 1))]
    pub body: Option<String>,
    /// Each comment on a line or a range of lines, in the order sent.
    pub comments: Vec<LineComment>,
    /// The boundary crossing that passed the review, in the personal board.
    #[schemars(with = "Ref<Crossing>")]
    pub crossing: String,
    /// The digest of the content the boundary checked.
    #[schemars(with = "Digest")]
    pub digest: String,
    /// Who sent the review.
    pub by: Actor,
    /// When GitHub took the review.
    #[schemars(with = "Timestamp")]
    pub sent: String,
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
}

impl Record for ReviewRecord {
    const TYPE: &'static str = "github/review/v1";
}

/// What a review asks of a pull request: `comment` only comments,
/// `request-changes` asks for changes before it merges, and `approve`
/// approves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum Verdict {
    Comment,
    RequestChanges,
    Approve,
}

impl Verdict {
    /// The event GitHub's create-review call takes for it.
    pub const fn event(self) -> &'static str {
        match self {
            Self::Comment => "COMMENT",
            Self::RequestChanges => "REQUEST_CHANGES",
            Self::Approve => "APPROVE",
        }
    }
}

/// One comment of a review on a line, or on the lines `start_line` to
/// `line`, of one file in the pull request's diff.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineComment {
    /// The file, from the repository's root, such as src/main.rs.
    #[schemars(with = "RepoFile")]
    pub path: String,
    /// The first line of a range; left out for a comment on one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub start_line: Option<u64>,
    /// The line, or the last line of the range.
    #[schemars(range(min = 1))]
    pub line: u64,
    /// The side of the diff the lines are on: LEFT for the old file, RIGHT
    /// for the new one.
    #[serde(default)]
    pub side: Side,
    /// The comment, in Markdown.
    #[schemars(with = "Prose", length(min = 1))]
    pub body: String,
}

/// The side of a diff a comment's lines are on: `LEFT` for the file before
/// the change, `RIGHT` for the file after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
#[schemars(inline)]
pub enum Side {
    Left,
    #[default]
    Right,
}

/// A boundary crossing's record, which a review names.
#[derive(Debug)]
pub enum Crossing {}

impl Accepts for Crossing {
    const TYPES: &'static [&'static str] = &["boundary/crossing/v1"];
}

/// `github/pull/v1`: one pull request, at `/gh/<owner>/<repo>/pulls/<number>`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PullRecord")]
pub struct PullRecordV1 {
    /// The repository's owner, a user or organisation, in lower case, such as octo.
    #[schemars(regex(pattern = "^[^A-Z]+$"))]
    pub owner: String,
    /// The repository's name, in lower case, such as widgets.
    #[schemars(regex(pattern = "^[^A-Z]+$"))]
    pub repo: String,
    /// The number GitHub gave it in the repository.
    #[schemars(range(min = 1))]
    pub number: u64,
    /// Its page on GitHub.
    #[schemars(regex(pattern = "^https://"))]
    pub url: String,
    /// Its title when the record was written; later edits on GitHub leave it as is.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    pub title: Option<String>,
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
}

impl Record for PullRecordV1 {
    const TYPE: &'static str = "github/pull/v1";
}

/// `github/issue/v1`: one issue, at `/gh/<owner>/<repo>/issues/<number>`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "IssueRecord")]
pub struct IssueRecordV1 {
    /// The repository's owner, a user or organisation, in lower case, such as octo.
    #[schemars(regex(pattern = "^[^A-Z]+$"))]
    pub owner: String,
    /// The repository's name, in lower case, such as widgets.
    #[schemars(regex(pattern = "^[^A-Z]+$"))]
    pub repo: String,
    /// The number GitHub gave it in the repository.
    #[schemars(range(min = 1))]
    pub number: u64,
    /// Its page on GitHub.
    #[schemars(regex(pattern = "^https://"))]
    pub url: String,
    /// Its title when the record was written; later edits on GitHub leave it as is.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    pub title: Option<String>,
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
}

impl Record for IssueRecordV1 {
    const TYPE: &'static str = "github/issue/v1";
}

/// Each v1 type and the v2 type that replaces it.
pub const REPLACED: [(&str, &str); 2] = [
    (PullRecordV1::TYPE, PullRecord::TYPE),
    (IssueRecordV1::TYPE, IssueRecord::TYPE),
];

/// A pull request or issue as its v2 record names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// The repository's owner, in lower case.
    pub owner: String,
    /// The repository's name, in lower case.
    pub repo: String,
    /// Its number.
    pub number: u64,
    /// Whether it is a pull request rather than an issue.
    pub pull: bool,
}

/// Why a record does not read as a v2 pull or issue record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unnamed {
    /// Its `$type` is a v1 type, which `github migrate --apply` replaces.
    OldVersion,
    /// Its `$type` is no pull or issue type, or a field is missing.
    Unread,
    /// Its `repository` is not the record of a GitHub repository.
    NotGithub { repository: String },
}

impl Named {
    /// The pull request or issue the v2 record `record` names.
    pub fn of(record: &Value) -> Result<Self, Unnamed> {
        let pull = match record.get("$type").and_then(Value::as_str) {
            Some(PullRecord::TYPE) => true,
            Some(IssueRecord::TYPE) => false,
            Some(PullRecordV1::TYPE | IssueRecordV1::TYPE) => return Err(Unnamed::OldVersion),
            _ => return Err(Unnamed::Unread),
        };
        let repository =
            (record.get("repository").and_then(Value::as_str)).ok_or(Unnamed::Unread)?;
        let number = (record.get("number").and_then(Value::as_u64)).ok_or(Unnamed::Unread)?;
        let (owner, repo) = github(repository).ok_or_else(|| Unnamed::NotGithub {
            repository: repository.to_owned(),
        })?;
        Ok(Self {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            number,
            pull,
        })
    }

    /// The folder under `/gh/<owner>/<repo>/` that holds its kind, as
    /// GitHub names it in its API.
    pub const fn folder(&self) -> &'static str {
        if self.pull { "pulls" } else { "issues" }
    }

    /// The logical path its record belongs at.
    pub fn path(&self) -> String {
        let Self {
            owner,
            repo,
            number,
            ..
        } = self;
        format!("/gh/{owner}/{repo}/{}/{number}", self.folder())
    }

    /// Its page on GitHub.
    pub fn url(&self) -> String {
        let Self {
            owner,
            repo,
            number,
            pull,
        } = self;
        let page = if *pull { "pull" } else { "issues" };
        format!("https://github.com/{owner}/{repo}/{page}/{number}")
    }
}

/// The path of the record of the GitHub repository `owner/repo`.
pub fn repository_path(owner: &str, repo: &str) -> String {
    format!("{REPOSITORIES}/{owner}/{repo}")
}

/// The owner and name of the GitHub repository whose record is at
/// `repository`, `/repositories/<owner>/<repo>`; none for any other path.
/// A repository on another host has a first segment with a dot, such as
/// `/repositories/gitlab.com/example-org/app`.
fn github(repository: &str) -> Option<(&str, &str)> {
    let rest = repository.strip_prefix(REPOSITORIES)?.strip_prefix('/')?;
    let (owner, repo) = rest.split_once('/')?;
    let plain = |segment: &str| !segment.is_empty() && !segment.contains('/');
    (plain(owner) && plain(repo) && !owner.contains('.')).then_some((owner, repo))
}
