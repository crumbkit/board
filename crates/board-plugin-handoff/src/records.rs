//! The record type the plugin ships. Its schema is generated from these
//! structs; the file under `types/` is that schema, committed.

use board_plugin::shape::{Actor, Prose, Record, Ref, Tag, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `handoff/doc/v1`: the frontmatter of a Markdown handoff, research
/// report, retro or role state, whose body is what a session wrote.
///
/// It lives beside its subject, in `handoffs/`, `research/`, `retros/` or
/// `roles/<role>/`, named `<UTC time>-<slug>.md`. `status` says whether it
/// is the record to read: a later handoff or role state for the same kind,
/// subject and role marks it `superseded` and names itself in
/// `superseded_by`. Never put a credential in one.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    // Each `anyOf` says "not this status or kind, or the field it needs is
    // there", which an `if`/`then` would say but the shapes lint reads as a
    // bare string.
    "allOf" = [
        {"anyOf": [{"properties": {"status": {"enum": ["current"]}}}, {"required": ["superseded_by"]}]},
        {"anyOf": [
            {"properties": {"kind": {"enum": ["handoff", "research", "retro"]}}},
            {"required": ["role"]},
        ]},
    ],
))]
pub struct HandoffDoc {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// What the record is about.
    #[schemars(with = "Prose", length(min = 1))]
    pub title: String,
    /// What the record is.
    pub kind: Kind,
    /// The project, change or task it concerns, such as /projects/lead.
    pub subject: Ref,
    /// The role whose state or handoff it holds; required for role state.
    pub role: Option<Role>,
    /// Who wrote it.
    pub by: Actor,
    /// When it was written.
    #[schemars(with = "Timestamp")]
    pub written: String,
    /// `current` while it is the record to read, and `superseded` once a
    /// later one replaced it.
    pub status: Status,
    /// The record that replaced it; required when it is superseded.
    pub superseded_by: Option<Ref<Self>>,
}

impl Record for HandoffDoc {
    const TYPE: &'static str = "handoff/doc/v1";
}

/// What a record is: a handoff, a research report, a retro, or the state a
/// role keeps.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum Kind {
    Handoff,
    Research,
    Retro,
    RoleState,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Handoff, Self::Research, Self::Retro, Self::RoleState];

    /// The name the record holds, such as `role-state`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Handoff => "handoff",
            Self::Research => "research",
            Self::Retro => "retro",
            Self::RoleState => "role-state",
        }
    }

    /// Whether a write of this kind supersedes the current record with the
    /// same kind, subject and role without being told to.
    #[must_use]
    pub const fn supersedes_by_itself(self) -> bool {
        matches!(self, Self::Handoff | Self::RoleState)
    }
}

/// The role whose state or handoff a record holds.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum Role {
    Lead,
    Orchestrator,
    Asker,
    Assistant,
    Worker,
}

impl Role {
    pub const ALL: [Self; 5] = [
        Self::Lead,
        Self::Orchestrator,
        Self::Asker,
        Self::Assistant,
        Self::Worker,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lead => "lead",
            Self::Orchestrator => "orchestrator",
            Self::Asker => "asker",
            Self::Assistant => "assistant",
            Self::Worker => "worker",
        }
    }
}

/// Whether a record is the one to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum Status {
    Current,
    Superseded,
}

impl Status {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Superseded => "superseded",
        }
    }
}
