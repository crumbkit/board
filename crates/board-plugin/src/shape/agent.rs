//! The name an agent was given, as a capability's `agent` input takes it.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

/// The pattern an [`AgentName`] matches: no control character, no format
/// character, no line or paragraph separator, no Hangul filler and neither
/// zero-width joiner (U+200C, U+200D). It refuses each character that
/// `board_model::is_hidden` names, and the two joiners besides, because a
/// name with an invisible joiner reads the same as the name without it.
pub const AGENT_NAME_PATTERN: &str =
    r"^[^\p{Cc}\p{Cf}\p{Zl}\p{Zp}\u115F\u1160\u3164\uFFA0\u200C\u200D]*$";

/// The most characters an [`AgentName`] holds.
pub const AGENT_NAME_CHARS: usize = 4096;

/// The name an agent was given, such as `nightly scheduler`, as a
/// capability's `agent` input takes it: 1 to 4,096 characters, none of them
/// a character that reads as something else or as nothing. Only inputs use
/// it. A record keeps the name as `Prose` in its `Actor`, so a record a
/// person or an older Board wrote stays valid.
#[derive(Debug)]
pub enum AgentName {}

impl JsonSchema for AgentName {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "AgentName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "minLength": 1,
            "maxLength": AGENT_NAME_CHARS,
            "pattern": AGENT_NAME_PATTERN,
        })
    }
}
