//! `plans/question/v2` and `plans/answer/v2`: a question whose options say,
//! in typed fields, which plan revision choosing them approves, which UX
//! differences they accept and which records they concern, and the answer
//! that can answer it. Owner checks read what an option means only from
//! these fields, never from its text, so a v1 option approves, clears and
//! concerns nothing.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use board_plugin::shape::{Accepts, Actor, DifferenceRef, Prose, Record, Ref, Tag, Timestamp};

use super::{AnyWork, Evidence, QuestionRecord, Status};

/// `plans/question/v2`: a `plans/question/v1` whose options may carry
/// `approves`, `clears` and `refs`.
///
/// It lives at `/projects/<project>/questions/<id>`, as a v1 question does,
/// and its answer is a `plans/answer/v2` at `/projects/<project>/answers/<id>`.
/// Never put a secret value in a question.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "x-board-folder" = "/projects/{project}/questions/",
    "x-board-goes-with-whole" = true,
    "allOf" = [{"properties": {"by": {"anyOf": [{"required": ["session"]}, {"required": ["person"]}]}}}],
))]
pub struct QuestionV2Record {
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
    /// matters. A question is answered when an answer names it in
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
    pub options: Vec<TypedChoice>,
    /// The `id` of the option the asker recommends.
    pub recommendation: Option<String>,
    /// Why the asker recommends it.
    pub why: Option<String>,
    /// The change or task that cannot proceed until the question is
    /// answered.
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

impl Record for QuestionV2Record {
    const TYPE: &'static str = "plans/question/v2";
}

/// A revision of a change's plan, which an option approves.
#[derive(Debug)]
pub enum PlanRevision {}

impl Accepts for PlanRevision {
    const TYPES: &'static [&'static str] = &[PLAN_TYPE];
}

/// The record a revision of a change's plan is.
pub const PLAN_TYPE: &str = "changes/plan/v1";

/// The records an option's `refs` may name: an understanding check, a flow
/// draft, an eval or a mockup version.
#[derive(Debug)]
pub enum Concerned {}

impl Accepts for Concerned {
    const TYPES: &'static [&'static str] = &CONCERNED_TYPES;
}

/// The types of the records an option's `refs` may name.
pub const CONCERNED_TYPES: [&str; 4] = [
    "changes/understanding/v1",
    "changes/flow/v1",
    "evals/eval/v1",
    "artifacts/version/v1",
];

/// One answer the owner may give, with what choosing it means in typed
/// fields. An answer's `choice` and the question's `recommendation` name
/// it by `id`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "TypedOption")]
pub struct TypedChoice {
    /// The option's name, unique among the question's options.
    #[schemars(length(min = 1))]
    pub id: String,
    /// What choosing the option means, in words the owner reads.
    #[schemars(length(min = 1))]
    pub text: String,
    /// The revision of a change's plan that choosing this option approves;
    /// absent when it approves none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<PlanRevision>>")]
    pub approves: Option<String>,
    /// Each UX difference choosing this option accepts as built; empty when
    /// it clears none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clears: Vec<DifferenceRef>,
    /// The understanding checks, flow drafts, evals and mockup versions the
    /// option concerns, whose content a round binds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<Ref<Concerned>>")]
    pub refs: Vec<String>,
}

/// A question of either version, which an answer names.
#[derive(Debug)]
pub enum AnyQuestion {}

impl Accepts for AnyQuestion {
    const TYPES: &'static [&'static str] = &[QuestionRecord::TYPE, QuestionV2Record::TYPE];
}

/// `plans/answer/v2`: the owner's answer to a `plans/question/v1` or
/// `plans/question/v2`.
///
/// It lives at `/projects/<project>/answers/<id>`, with its question's id, so
/// a question has one current answer. When the owner answers again, the new
/// answer replaces the fields below and the earlier ones move into `earlier`.
/// Never put a secret value in an answer.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-board-folder" = "/projects/{project}/answers/"))]
pub struct AnswerV2Record {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The question this answers.
    pub question: Ref<AnyQuestion>,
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
    /// The answers this one replaced, oldest first; absent when the owner
    /// answered once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<EarlierAnswer>,
}

/// An answer that a later answer to the same question replaced, with the
/// fields it had when it was current.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarlierAnswer {
    /// The `id` of the option the owner chose; absent when the owner's words
    /// chose no option.
    #[schemars(length(min = 1))]
    pub choice: Option<String>,
    /// The owner's words, verbatim.
    #[schemars(with = "Prose", length(min = 1))]
    pub words: String,
    /// When the owner gave them, in UTC.
    #[schemars(with = "Timestamp")]
    pub answered: String,
    /// Who wrote that answer.
    pub by: Option<Actor>,
    /// Where the owner gave that answer.
    pub evidence: Option<Evidence>,
    /// The plugin and hook, or the client and surface, that wrote that
    /// answer.
    #[schemars(regex(pattern = r"^[a-z0-9-]+/[a-z0-9-]+$"))]
    pub written_by: Option<String>,
}

impl Record for AnswerV2Record {
    const TYPE: &'static str = "plans/answer/v2";
}

/// Every question type the plugin ships, which a query reads.
pub const QUESTION_TYPES: [&str; 2] = [QuestionRecord::TYPE, QuestionV2Record::TYPE];
/// Every answer type the plugin ships, which a query reads.
pub const ANSWER_TYPES: [&str; 2] = [super::AnswerRecord::TYPE, AnswerV2Record::TYPE];
