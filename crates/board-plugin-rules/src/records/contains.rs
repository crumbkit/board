//! The contains checker `rules/rule/v2` adds: a file of regular
//! expressions that the files a rule reaches must match, such as the entry
//! that names a gate.

use board_plugin::shape::Ref;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A contains rule: each line of `file` is a regular expression the files
/// the rule reaches must match. With `each` true every file must match
/// every expression; with `each` false, the default, some file must match
/// each one. A rule whose paths reach no file is missing, as an exists
/// rule is.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ContainsChecker")]
pub struct Contains {
    /// The file of regular expressions, one per line.
    #[schemars(with = "Ref")]
    pub file: String,
    /// Whether every file must match every expression; false, when left
    /// out, asks only that some file match each.
    // Left out when the record leaves it out, so an output repeats the rule
    // as the record holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("type" = "boolean"))]
    pub each: Option<bool>,
}

impl Contains {
    /// Whether every file must match every expression.
    pub fn each(&self) -> bool {
        self.each == Some(true)
    }
}
