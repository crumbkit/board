//! The record types the plugin ships. Their schemas are generated from
//! these structs; the files under `types/` are those schemas, committed.

use board_plugin::shape::{
    Accepts, Actor, CodeName, Digest, PathKey, Prose, Record, Ref, Summary, Tag, Timestamp,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `bypass/grant/v1`: one bypass of one gate for one scope, at
/// `/bypasses/<id>`, written once. Whether it is pending, active or expired
/// is derived each time a gate reads it.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GrantRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The refusal code the grant bypasses, as the gate printed it.
    #[schemars(with = "CodeName")]
    pub gate: String,
    /// What the grant covers, as the gate printed it in `bypass_scope`: a
    /// logical path, with `#<check id>` for a flow check.
    #[schemars(with = "PathKey")]
    pub scope: String,
    /// Who must approve the bypass, which Board sets from its registry of
    /// gates.
    pub class: Class,
    /// Why the gate is bypassed: what refused, why fixing it or waiting is
    /// worse, and what puts it right.
    #[schemars(with = "Prose")]
    pub reason: String,
    /// Who granted it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Actor>,
    /// When it was granted.
    #[schemars(with = "Timestamp")]
    pub at: String,
    /// When it stops counting.
    #[schemars(with = "Timestamp")]
    pub until: String,
    /// The change the bypass serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<Change>>")]
    pub change: Option<String>,
    /// The question that asks the owner to approve an owner, signing or
    /// leak bypass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<Question>>")]
    pub question: Option<String>,
    /// The gitleaks fingerprint or the boundary finding id a leak bypass
    /// lets through; never the matched text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Summary>")]
    pub finding: Option<String>,
}

impl Record for GrantRecord {
    const TYPE: &'static str = "bypass/grant/v1";
}

/// `bypass/break-glass/v1`: the owner's answer let a grant through without
/// a signature, at `/bypasses/<id>/break-glass`, written once when a gate
/// first admits through it. The use is ratified once the owner signs the
/// effect, and refused once the owner refuses it.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BreakGlassRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The grant the answer approved.
    #[schemars(with = "Ref<GrantRecord>")]
    pub grant: String,
    /// The answer that chose the break-glass option.
    #[schemars(with = "Ref<Answer>")]
    pub answer: String,
    /// The pending effect whose signature ratifies the use.
    #[schemars(with = "Digest")]
    pub effect: String,
    /// When a gate first admitted through it.
    #[schemars(with = "Timestamp")]
    pub at: String,
}

impl Record for BreakGlassRecord {
    const TYPE: &'static str = "bypass/break-glass/v1";
}

/// Who must approve a bypass, as `board_model::BypassClass` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Class {
    Process,
    Owner,
    Signing,
    Leak,
}

impl From<board_model::BypassClass> for Class {
    fn from(class: board_model::BypassClass) -> Self {
        match class {
            board_model::BypassClass::Process => Self::Process,
            board_model::BypassClass::Owner => Self::Owner,
            board_model::BypassClass::Signing => Self::Signing,
            board_model::BypassClass::Leak => Self::Leak,
        }
    }
}

impl Class {
    /// The class as a grant records it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Process => "process",
            Self::Owner => "owner",
            Self::Signing => "signing",
            Self::Leak => "leak",
        }
    }

    /// Whether a bypass needs the owner's signature or break-glass answer.
    pub const fn signed(self) -> bool {
        !matches!(self, Self::Process)
    }
}

/// A change of the changes plugin.
#[derive(Debug)]
pub enum Change {}

impl Accepts for Change {
    const TYPES: &'static [&'static str] = &["changes/change/v1", "changes/change/v2"];
}

/// A question of the plans plugin.
#[derive(Debug)]
pub enum Question {}

impl Accepts for Question {
    const TYPES: &'static [&'static str] = &["plans/question/v1", "plans/question/v2"];
}

/// An answer of the plans plugin.
#[derive(Debug)]
pub enum Answer {}

impl Accepts for Answer {
    const TYPES: &'static [&'static str] = &["plans/answer/v1", "plans/answer/v2"];
}
