//! The name an agent was given, as a capability's `agent` input takes it.

/// The pattern an [`AgentName`] matches: no control character, no format
/// character, no line or paragraph separator, no character that Unicode
/// lists as default-ignorable, such as a Hangul filler, a zero-width joiner
/// or a variation selector, and no white space at the start or the end. It
/// refuses each character that `board_model::is_refused_in_a_name` names.
pub const AGENT_NAME_PATTERN: &str = concat!(
    r"^[^\p{White_Space}\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]",
    r"(?:[^\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]*",
    r"[^\p{White_Space}\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}])?$",
);

/// The most characters an [`AgentName`] holds.
pub const AGENT_NAME_CHARS: usize = 4096;

/// The name an agent was given, such as `nightly scheduler`, as a
/// capability's `agent` input takes it: 1 to 4,096 characters that match
/// `AGENT_NAME_PATTERN`. Only inputs use it. A record keeps the name as
/// `Prose` in its `Actor`.
#[derive(Debug)]
pub enum AgentName {}

board_model::string_schema!(AgentName, "AgentName", {
    "type": "string",
    "minLength": 1,
    "maxLength": AGENT_NAME_CHARS,
    "pattern": AGENT_NAME_PATTERN
});
