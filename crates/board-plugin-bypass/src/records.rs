//! The record types the plugin ships. Their schemas are generated from
//! these structs; the files under `types/` are those schemas, committed.

use board_plugin::shape::{
    Accepts, Actor, CodeName, PathKey, Prose, Record, Ref, Summary, Tag, Timestamp,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `bypass/grant/v1`: one bypass of one gate for one scope, at
/// `/bypasses/<id>` in the board the gate runs in, written once. Whether it
/// is pending, active, refused, expired or invalid is derived each time a
/// gate reads it.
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
    /// The session that wrote it: `CLAUDE_CODE_HOST_SESSION_ID` when the
    /// host set it, which `BOARD_SESSION` must then equal, else
    /// `BOARD_SESSION`. Nothing else, such as a person, is a grant's
    /// author. Board cannot prove a session id; no gate reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Actor>,
    /// True when only `BOARD_SESSION` named `by`, so no host session id
    /// checked it and it is the caller's claim.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub claimed: bool,
    /// When it was granted.
    #[schemars(with = "Timestamp")]
    pub at: String,
    /// When it stops counting.
    #[schemars(with = "Timestamp")]
    pub until: String,
    /// The change the bypass serves, which is the change the scope names
    /// when it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<Change>>")]
    pub change: Option<String>,
    /// The question that asks the owner to sign an owner, signing or leak
    /// bypass. An answer to it admits nothing; only the owner's signature
    /// of the grant's pending effect does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<Question>>")]
    pub question: Option<String>,
    /// The gitleaks fingerprint or the boundary finding id a leak bypass
    /// lets through, never the matched text; it equals the pin at the end of
    /// the scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Summary>")]
    pub finding: Option<String>,
}

impl Record for GrantRecord {
    const TYPE: &'static str = "bypass/grant/v1";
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

    /// Whether a bypass needs the owner's signature.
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
