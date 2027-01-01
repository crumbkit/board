//! A place in a source that a failure points at.

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};

use super::Excerpt;
use crate::reported;

/// A place in a source, such as a file, that a failure points at.
///
/// Reading a label refuses a `line`, `column` or excerpt `line` of 0, and
/// `null` in any optional field, because the failure schema counts lines and
/// columns from 1 and gives no field a null type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Label {
    /// The byte offset of the start of the span.
    pub offset: u64,
    /// The length of the span in bytes.
    pub length: u64,
    /// The line of the start of the span, from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The column of the start of the span, from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
    /// The name of the source, such as a file's path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What the label says about the span.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The lines the span covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<Excerpt>,
}

/// The label's fields as the wire holds them, before the line checks.
#[derive(Deserialize)]
struct Wire {
    offset: u64,
    length: u64,
    #[serde(default, deserialize_with = "reported::non_null")]
    line: Option<u64>,
    #[serde(default, deserialize_with = "reported::non_null")]
    column: Option<u64>,
    #[serde(default, deserialize_with = "reported::non_null")]
    name: Option<String>,
    #[serde(default, deserialize_with = "reported::non_null")]
    text: Option<String>,
    #[serde(default, deserialize_with = "reported::non_null")]
    excerpt: Option<Excerpt>,
}

impl<'de> Deserialize<'de> for Label {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        if wire.line == Some(0) {
            return Err(de::Error::custom(
                "a label's `line` counts from 1, and it is 0",
            ));
        }
        if wire.column == Some(0) {
            return Err(de::Error::custom(
                "a label's `column` counts from 1, and it is 0",
            ));
        }
        if wire
            .excerpt
            .as_ref()
            .is_some_and(|excerpt| excerpt.line == 0)
        {
            return Err(de::Error::custom(
                "a label's excerpt `line` counts from 1, and it is 0",
            ));
        }
        Ok(Self {
            offset: wire.offset,
            length: wire.length,
            line: wire.line,
            column: wire.column,
            name: wire.name,
            text: wire.text,
            excerpt: wire.excerpt,
        })
    }
}
