//! The failure document `<tool>/failure/v1` that a crumbkit tool prints, and
//! one entry of a batch's or a prose document's `failures`, which has the
//! same fields without `schema`.
//!
//! The types moved here from Board's board-types with their fields, field
//! types and derives unchanged, and board-types re-exports them. The
//! readers are stricter than board-types' were: each refuses input that the
//! producer's schema forbids (ADR-0264).
//!
//! - An optional string or number field refuses `null`.
//! - A recovery of a known kind refuses a missing or wrongly typed field,
//!   and an `after` recovery refuses a `then` the schema does not allow
//!   ([`Recovery`]).
//! - A label refuses a `line`, `column` or excerpt `line` of 0 or `null`
//!   ([`Label`]).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::reported;

mod label;
mod recovery;
#[cfg(test)]
mod tests;
mod value;

pub use self::label::Label;
pub use self::recovery::Recovery;
pub use self::value::{Decimal, FieldValue};

/// A `<tool>/failure/v1` document without its `schema`, or one entry of a
/// document's `failures`.
///
/// The arrays and the map are absent when empty, because crumbkit prints
/// them only when they hold something, so an empty one reads the same as
/// an absent one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    /// The key the caller gave for the answer that failed, in a batch.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub key: Option<String>,
    /// The position of `key` among the keys the caller gave, from 0.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub index: Option<u64>,
    /// The failure's code, such as `board::put::not_found`. The readers do
    /// not check it against the schema's pattern `^[!-~]+$`, so an empty
    /// code reads.
    pub code: String,
    /// The message, one sentence.
    pub message: String,
    /// The first cause.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub cause: Option<String>,
    /// The reasons the failure lists side by side, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub causes: Vec<String>,
    /// A fixed sentence that a person reviewed, safe to show to anyone.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub sentence: Option<String>,
    /// The values at fault, by name. crumbkit prints them in the order the
    /// failure gives them; this map orders them by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, FieldValue>,
    /// The places in a source that the failure points at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<Label>,
    /// The related diagnostics.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Related>,
    /// What the caller can do next.
    pub recovery: Recovery,
    /// Other next steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<Recovery>,
    /// A page that explains the failure.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub url: Option<String>,
}

/// The lines of a source that a label's span covers, from `line`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Excerpt {
    /// The first line, from 1.
    pub line: u64,
    /// The lines' text.
    pub text: String,
}

/// A diagnostic related to a failure's, to at most eight levels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Related {
    /// The message.
    pub message: String,
    /// How severe it is.
    pub severity: Severity,
    /// Its code.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub code: Option<String>,
    /// Its cause.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub cause: Option<String>,
    /// Its advice.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub help: Option<String>,
    /// A page that explains it.
    #[serde(
        default,
        deserialize_with = "reported::non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub url: Option<String>,
    /// The places it points at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<Label>,
    /// The diagnostics related to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Related>,
}

/// How severe a related diagnostic is. A severity a later producer adds
/// reads as `Other`, holding it as written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// An error.
    Error,
    /// A warning.
    Warning,
    /// Advice.
    Advice,
    /// A severity this crate does not know.
    #[serde(untagged)]
    Other(String),
}
