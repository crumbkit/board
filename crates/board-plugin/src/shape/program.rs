//! A program a plugin runs, which a manifest's `programs` names.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;
use std::sync::LazyLock;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;

/// The pattern a [`ProgramName`] matches: a file name with no `/`,
/// whitespace or NUL that is not `.` or `..`, or an absolute path with no
/// whitespace or NUL beyond its leading `/`.
const PATTERN: &str =
    r"^([^/\s\x00.][^/\s\x00]*|\.[^/\s\x00.][^/\s\x00]*|\.\.[^/\s\x00]+|/[^\s\x00]+)$";

static MATCHER: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(PATTERN).expect("the program name pattern compiles"));

/// A program a plugin runs: a bare file name, which `PATH` finds, such as
/// `git`, or an absolute path, such as `/usr/bin/git`. Parsing checks the
/// same pattern its schema gives, so the two never disagree.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct ProgramName(String);

impl ProgramName {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProgramName {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if MATCHER.is_match(&text) {
            Ok(Self(text))
        } else {
            Err(format!(
                "{text:?} is not a program: name a file on PATH, such as git, or an absolute path, such as /usr/bin/git"
            ))
        }
    }
}

impl FromStr for ProgramName {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Self::try_from(text.to_owned())
    }
}

impl fmt::Display for ProgramName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl JsonSchema for ProgramName {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "ProgramName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": PATTERN})
    }
}
