//! What the caller of a failed command can do next.

use std::collections::BTreeMap;

use serde::Serialize;
use serde::de::{self, Deserialize, Deserializer};

use super::FieldValue;

/// What the caller can do next, tagged by `kind`.
///
/// Reading a recovery reads its `kind` first.
///
/// - A known kind is read strictly: a missing field, a wrongly typed field
///   or a `null` `all` is an error. A key the kind does not have is dropped,
///   so only `Other` writes back every key it read.
/// - An `after` recovery's `then` must be a `run`, `terminal` or `retry`
///   recovery, or one of a kind this crate does not know, as the failure
///   schema says. A missing or `null` `then`, and a `then` with no `kind`,
///   are errors.
/// - Any other kind reads as `Other`, which keeps every field, including a
///   number with a fraction, and writes back the same JSON.
///
/// The enum is exhaustive, so a `match` on it needs an arm for `Other`, and
/// a new known kind is a breaking release of this crate. A module that
/// matches on `Recovery` can turn on `clippy::wildcard_enum_match_arm`, so
/// a `_` arm does not hide a kind.
///
/// ```
/// use board_types::failure::Recovery;
///
/// let run: Recovery = serde_json::from_str(r#"{"kind":"run","call":"board ls"}"#).unwrap();
/// assert_eq!(run, Recovery::Run { call: "board ls".to_owned(), all: None });
/// assert!(serde_json::from_str::<Recovery>(r#"{"kind":"run"}"#).is_err());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Recovery {
    /// Run `call`; with `all`, once for each value of the field `all` names.
    Run {
        /// The command line of the tool.
        call: String,
        /// The field whose values the call runs once for each.
        #[serde(skip_serializing_if = "Option::is_none")]
        all: Option<String>,
    },
    /// A person must run `call` in a terminal, so a program hands the step
    /// to a person.
    Terminal {
        /// The command line of the tool.
        call: String,
    },
    /// Run this command of another program: `run` is the quoted command line
    /// that the text output prints.
    Program {
        /// The program.
        program: String,
        /// Its arguments.
        args: Vec<String>,
        /// The quoted command line.
        run: String,
    },
    /// Run the same command again later.
    Retry,
    /// Make the repair `repair`, then take the step `then`.
    After {
        /// The repair, one sentence.
        repair: String,
        /// The step after the repair.
        then: Box<Self>,
    },
    /// Follow this advice.
    Hint {
        /// The advice.
        text: String,
    },
    /// There is no next step, for this reason.
    None {
        /// Why there is no next step.
        reason: String,
    },
    /// A kind this crate does not know: its `kind` and its other fields.
    #[serde(untagged)]
    Other {
        /// The kind.
        kind: String,
        /// The other fields.
        #[serde(flatten)]
        fields: BTreeMap<String, FieldValue>,
    },
}

impl Recovery {
    /// The kinds this crate reads into their own variants.
    pub const KNOWN_KINDS: [&'static str; 7] = [
        "run", "terminal", "program", "retry", "after", "hint", "none",
    ];
}

impl<'de> Deserialize<'de> for Recovery {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = BTreeMap::<String, FieldValue>::deserialize(deserializer)?;
        from_fields(fields, false).map_err(de::Error::custom)
    }
}

/// Returns the recovery that `fields` hold. With `then`, the recovery is an
/// `after` recovery's `then`, which may only be `run`, `terminal`, `retry`
/// or an unknown kind.
fn from_fields(mut fields: BTreeMap<String, FieldValue>, then: bool) -> Result<Recovery, String> {
    let kind = match fields.remove("kind") {
        Some(FieldValue::Text(kind)) => kind,
        Some(_) => return Err("a recovery's `kind` is not a string".to_owned()),
        None => return Err("a recovery has no `kind`".to_owned()),
    };
    if then && matches!(kind.as_str(), "program" | "after" | "hint" | "none") {
        return Err(format!(
            "an `after` recovery's `then` is a `{kind}` recovery, and only run, terminal and retry are allowed"
        ));
    }
    let mut take = |name: &'static str| Field {
        kind: kind.clone(),
        name,
        value: fields.remove(name),
    };
    Ok(match kind.as_str() {
        "run" => Recovery::Run {
            call: take("call").text()?,
            all: take("all").optional_text()?,
        },
        "terminal" => Recovery::Terminal {
            call: take("call").text()?,
        },
        "program" => Recovery::Program {
            program: take("program").text()?,
            args: take("args").texts()?,
            run: take("run").text()?,
        },
        "retry" => Recovery::Retry,
        "after" => {
            let repair = take("repair").text()?;
            let then = match take("then").value {
                Some(FieldValue::Object(then)) => from_fields(then, true)?,
                Some(FieldValue::Null) | None => {
                    return Err("an `after` recovery has no `then`".to_owned());
                }
                Some(_) => return Err("an `after` recovery's `then` is not an object".to_owned()),
            };
            Recovery::After {
                repair,
                then: Box::new(then),
            }
        }
        "hint" => Recovery::Hint {
            text: take("text").text()?,
        },
        "none" => Recovery::None {
            reason: take("reason").text()?,
        },
        _ => Recovery::Other { kind, fields },
    })
}

/// One field of a recovery of a known kind, taken out of its map.
struct Field {
    /// The recovery's kind.
    kind: String,
    /// The field's name.
    name: &'static str,
    /// The field's value, `None` when the key was missing.
    value: Option<FieldValue>,
}

impl Field {
    /// Returns the field's string, which the kind requires.
    fn text(self) -> Result<String, String> {
        match self.value {
            Some(FieldValue::Text(text)) => Ok(text),
            Some(_) => Err(self.wrong("a string")),
            None => Err(format!("a `{}` recovery has no `{}`", self.kind, self.name)),
        }
    }

    /// Returns the field's string, or `None` when the key was missing.
    fn optional_text(self) -> Result<Option<String>, String> {
        match self.value {
            None => Ok(None),
            Some(FieldValue::Text(text)) => Ok(Some(text)),
            Some(_) => Err(self.wrong("a string, and never null")),
        }
    }

    /// Returns the field's array of strings, which the kind requires.
    fn texts(self) -> Result<Vec<String>, String> {
        let Some(FieldValue::List(items)) = self.value else {
            return match self.value {
                None => Err(format!("a `{}` recovery has no `{}`", self.kind, self.name)),
                Some(_) => Err(self.wrong("an array of strings")),
            };
        };
        items
            .into_iter()
            .map(|item| match item {
                FieldValue::Text(text) => Ok(text),
                _ => Err(format!(
                    "a `{}` recovery's `{}` holds an item that is not a string",
                    self.kind, self.name
                )),
            })
            .collect()
    }

    /// Returns the error for a value that is not `expected`.
    fn wrong(&self, expected: &str) -> String {
        format!(
            "a `{}` recovery's `{}` is not {expected}",
            self.kind, self.name
        )
    }
}
