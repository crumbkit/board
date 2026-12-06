//! The record types the plugin ships. Their schemas are generated from these
//! structs; the files under `types/` are those schemas, committed.

use schemars::JsonSchema;
use serde::Serialize;

use board_plugin::shape::{Accepts, Actor, Prose, Record, Ref, Tag, Url};

mod v2;
pub use v2::{
    ANSWER_TYPES, AnswerV2Record, AnyQuestion, CONCERNED_TYPES, Concerned, PLAN_TYPE, PlanRevision,
    QUESTION_TYPES, QuestionV2Record, TypedChoice,
};

/// `plans/question/v1`: a question an agent session needs the owner to answer.
///
/// It lives at `/projects/<project>/questions/<id>`, so its path names its
/// project. `<id>` is a sortable UTC time and a short random suffix, such as
/// `20261024T1830Z-k3`. Its answer is a `plans/answer/v1` at
/// `/projects/<project>/answers/<id>`, with the same id. Never put a secret
/// value in a question.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "x-board-folder" = "/projects/{project}/questions/",
    "x-board-goes-with-whole" = true,
    "allOf" = [{"properties": {"by": {"anyOf": [{"required": ["session"]}, {"required": ["person"]}]}}}],
))]
pub struct QuestionRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// What the owner is asked.
    #[schemars(length(min = 1))]
    pub question: String,
    /// Who asked: the asking session, or the person who asked without one,
    /// so the answer can be sent back.
    pub by: Actor,
    /// The other sessions that asked the same question, which `plans.ask`
    /// merged into it, so the answer can be sent to each of them too.
    #[serde(default)]
    pub also_by: Vec<Actor>,
    /// When the question was asked.
    #[schemars(extend("format" = "date-time"))]
    pub asked: String,
    /// `open` while the question stands, and `withdrawn` when it no longer
    /// matters. A question is answered when a `plans/answer/v1` names it in
    /// `question`; its status stays `open`.
    pub status: Status,
    /// Why the question was withdrawn, as `plans.withdraw` records it.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    pub withdrawn_reason: Option<String>,
    /// The mount of the repository the question concerns, such as
    /// `/repos/board`, when there is one.
    pub mount: Option<Ref>,
    /// The answers the owner may choose from.
    #[serde(default)]
    pub options: Vec<Choice>,
    /// The `id` of the option the asker recommends.
    pub recommendation: Option<String>,
    /// Why the asker recommends it.
    pub why: Option<String>,
    /// The change or task that cannot proceed until the question is
    /// answered. `plans.open` puts a question first while this work is
    /// still going.
    pub blocks: Option<Ref<AnyWork>>,
    /// What cannot proceed, in words, when no change names it or the change
    /// needs more detail.
    #[schemars(with = "Option<Prose>")]
    pub blocked_work: Option<String>,
    /// A Markdown file in the board that holds long background.
    pub context_path: Option<Ref>,
    /// What the asker did not know, such as details nobody has written down
    /// yet.
    pub note: Option<String>,
}

impl Record for QuestionRecord {
    const TYPE: &'static str = "plans/question/v1";
}

/// A change of the changes plugin or a task of the tasks plugin, of any
/// version either ships.
#[derive(Debug)]
pub enum AnyWork {}

impl Accepts for AnyWork {
    const TYPES: &'static [&'static str] = &[
        CHANGE_TYPES[0],
        CHANGE_TYPES[1],
        CHANGE_TYPES[2],
        TASK_TYPES[0],
        TASK_TYPES[1],
    ];
}

/// The record types of a change, which the workflow plugin ships.
pub(crate) const CHANGE_TYPES: [&str; 3] = [
    "changes/change/v1",
    "changes/change/v2",
    "changes/change/v3",
];

/// Every task type the tasks plugin ships, which a question's `blocks`
/// names and a query reads.
pub(crate) const TASK_TYPES: [&str; 2] = ["tasks/task/v2", "tasks/task/v3"];

/// Where a question stands.
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Status {
    Open,
    Withdrawn,
}

/// One answer the owner may give. An answer's `choice` and the question's
/// `recommendation` name it by `id`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Option")]
pub struct Choice {
    /// The option's name, unique among the question's options.
    #[schemars(length(min = 1))]
    pub id: String,
    /// What choosing the option means, in words the owner reads.
    #[schemars(length(min = 1))]
    pub text: String,
}

/// `plans/answer/v1`: the owner's answer to a `plans/question/v1`.
///
/// It lives at `/projects/<project>/answers/<id>`, with its question's id, so
/// a question has one answer. Never put a secret value in an answer.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-board-folder" = "/projects/{project}/answers/"))]
pub struct AnswerRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The question this answers.
    pub question: Ref<QuestionRecord>,
    /// The `id` of the option the owner chose; absent when the owner's words
    /// choose no option.
    #[schemars(length(min = 1))]
    pub choice: Option<String>,
    /// The owner's words, verbatim.
    #[schemars(length(min = 1))]
    pub words: String,
    /// When the owner gave them.
    #[schemars(extend("format" = "date-time"))]
    pub answered: String,
    /// Who wrote the record, which may differ from who asked.
    pub by: Option<Actor>,
    /// Where the owner gave the answer.
    pub evidence: Option<Evidence>,
    /// The plugin and hook, or the client and surface, that wrote this
    /// record, such as `plans/pane-answer` or `board-app/phone`, when the
    /// owner answered through it rather than to an agent; absent when an
    /// agent or a person wrote it.
    #[schemars(regex(pattern = r"^[a-z0-9-]+/[a-z0-9-]+$"))]
    pub written_by: Option<String>,
}

impl Record for AnswerRecord {
    const TYPE: &'static str = "plans/answer/v1";
}

/// Where the owner gave an answer. Nothing checks it yet; it is written so
/// that a later check can.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    /// The Claude Code session id of the transcript the owner typed in.
    pub session: String,
    /// The uuid of the turn the owner typed.
    pub entry: String,
    /// The owner's text exactly as it appears in the entry.
    pub quote: String,
}

/// `plans/decision/v1`: a decision a session made, and why.
///
/// Only a stub a hook wrote, which names itself in `written_by`, may leave
/// `why` empty, for the agent to fill in.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "x-board-folder" = "/projects/{project}/decisions/",
    "x-board-goes-with-whole" = true,
    "if" = {"not": {"required": ["written_by"]}},
    "then" = {"properties": {"why": {"minLength": 1}}},
))]
pub struct DecisionRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The decision.
    pub decision: String,
    /// The reason for it.
    pub why: String,
    /// Who decided.
    pub by: Actor,
    /// When it was decided.
    #[schemars(extend("format" = "date-time"))]
    pub decided: String,
    /// What was not chosen.
    #[serde(default)]
    pub alternatives: Vec<String>,
    /// Entries in the board the decision concerns, such as an answer.
    #[serde(default)]
    pub refs: Vec<Ref>,
    /// The one entry in the board the decision decides, such as the plan
    /// revision it approves or the understanding check it signs off; absent
    /// when it decides no single entry. The owner's reply to a question,
    /// such as the one `changes ask` files, is a `plans/answer/v1` that
    /// `plans answer` writes, not a decision.
    pub decides: Option<Ref>,
    /// Web pages the decision concerns, such as a pull request.
    #[serde(default)]
    #[schemars(with = "Vec<Url>")]
    pub urls: Vec<String>,
    /// `wanted` when the owner should look at the decision; absent when no
    /// review is wanted.
    pub review: Option<Review>,
    /// The plugin and hook that wrote this stub without an agent, such as
    /// `runs/pr-create`; absent when an agent or a person wrote it.
    #[schemars(regex(pattern = r"^[a-z0-9-]+/[a-z0-9-]+$"))]
    pub written_by: Option<String>,
}

impl Record for DecisionRecord {
    const TYPE: &'static str = "plans/decision/v1";
}

/// Whether the owner should look at a decision.
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Review {
    Wanted,
}
