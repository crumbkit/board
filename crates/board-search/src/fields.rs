//! Board's filters: the list that `board search --fields` prints, the short
//! type names that `type:` takes, and the reading of `type:` values against
//! them, which takes a short name's plural as the name and searches a value
//! that names no type as a word.

use serde::Serialize;

use crate::error::{ErrorCode, QueryError, message};
use crate::query::{Field, Part, Query, Term, Value, needs_quotes};

/// What a field's values are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    /// One of a fixed list of words.
    Keyword,
    /// A person, an agent or a program, or `me` for the board's owner.
    Person,
}

/// One of Board's filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldInfo {
    /// The field.
    pub field: Field,
    /// What its values are.
    pub kind: FieldKind,
    /// The values a builder offers.
    pub values: &'static [&'static str],
    /// What it matches, in one sentence.
    pub about: &'static str,
}

/// A short type name and the `$type` prefix it matches, such as
/// `question` and `plans/question/`, so every version of the type matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ShortType {
    /// The name `type:` takes.
    pub name: &'static str,
    /// The start of every `$type` it matches.
    pub prefix: &'static str,
}

/// The short type names, in the order a builder offers them.
pub const TYPES: &[ShortType] = &[
    ShortType {
        name: "task",
        prefix: "tasks/task/",
    },
    ShortType {
        name: "question",
        prefix: "plans/question/",
    },
    ShortType {
        name: "answer",
        prefix: "plans/answer/",
    },
    ShortType {
        name: "decision",
        prefix: "plans/decision/",
    },
    ShortType {
        name: "change",
        prefix: "changes/change/",
    },
    ShortType {
        name: "plan",
        prefix: "changes/plan/",
    },
    ShortType {
        name: "eval",
        prefix: "evals/eval/",
    },
    ShortType {
        name: "run",
        prefix: "runs/run/",
    },
    ShortType {
        name: "artifact",
        prefix: "artifacts/artifact/",
    },
    ShortType {
        name: "rule",
        prefix: "rules/rule/",
    },
];

/// The values `type:` takes, as [`FIELDS`] lists them.
const TYPE_NAMES: [&str; TYPES.len()] = {
    let mut names = [""; TYPES.len()];
    let mut at = 0;
    while at < TYPES.len() {
        names[at] = TYPES[at].name;
        at += 1;
    }
    names
};

/// Board's filters, in the order a builder offers them.
pub const FIELDS: &[FieldInfo] = &[
    FieldInfo {
        field: Field::Type,
        kind: FieldKind::Keyword,
        values: &TYPE_NAMES,
        about: "The kind of record, by a short name that matches every version of its type.",
    },
    FieldInfo {
        field: Field::From,
        kind: FieldKind::Person,
        values: &["me"],
        about: "Who wrote the record: the person, agent or program its `by` names, or me for the board's owner.",
    },
];

/// The short type that `value` names, in any case.
#[must_use]
pub fn short_type(value: &str) -> Option<ShortType> {
    TYPES
        .iter()
        .copied()
        .find(|short| short.name.eq_ignore_ascii_case(value))
}

/// The error for a `from:` value that names nobody, such as `me` when the
/// board's configuration names no owner.
#[must_use]
pub fn unknown_person(value: &Value) -> QueryError {
    message(ErrorCode::UnknownPerson, value.span, None, &value.text)
}

/// The short type that `value` names as its plural, such as `change` for
/// `changes`, in any case.
fn plural_type(value: &str) -> Option<ShortType> {
    let lower = value.to_ascii_lowercase();
    let singular = lower.strip_suffix('s')?;
    TYPES.iter().copied().find(|short| short.name == singular)
}

/// How [`read`] took one `type:` value that is not a short type's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// The value is a short type's plural, such as `changes`, and is read as
    /// that type's name.
    Plural {
        /// The value as typed.
        given: String,
        /// The short type's name.
        name: &'static str,
        /// Whether a leading minus excludes the filter.
        negated: bool,
    },
    /// The value names no short type. Its filter value is dropped, and when
    /// the filter is not excluded the value is searched as a word.
    Unknown {
        /// The value as typed.
        given: String,
        /// Whether a leading minus excludes the filter, so the value is
        /// dropped and not searched.
        negated: bool,
    },
}

impl Reading {
    /// The line `board search` prints on stderr, such as `note: type:changes
    /// is read as type:change`.
    #[must_use]
    pub fn line(&self) -> String {
        match self {
            Self::Plural {
                given,
                name,
                negated,
            } => {
                let minus = if *negated { "-" } else { "" };
                format!("note: {minus}type:{given} is read as {minus}type:{name}")
            }
            Self::Unknown {
                given,
                negated: false,
            } => format!(
                "warning: type:{given} names no type, so it is searched as the word {given}; board search --filters lists the types"
            ),
            Self::Unknown {
                given,
                negated: true,
            } => format!(
                "warning: -type:{given} names no type, so it is dropped; board search --filters lists the types"
            ),
        }
    }
}

/// `query` with each `type:` value read against the short type names, and
/// how each value that is not a name was read, in the order of the text.
///
/// A short name's plural, such as `changes`, becomes the name. A value that
/// names no short type is dropped from its filter, and a filter left with no
/// value is dropped. When the filter is not excluded, the value is searched
/// as a word, or as a phrase when it holds a space or a comma, placed right
/// after its filter, so `type:review` searches for the word `review`.
#[must_use]
pub fn read(query: &Query) -> (Query, Vec<Reading>) {
    let mut readings = Vec::new();
    let mut parts = Vec::with_capacity(query.parts().len());
    for part in query.parts() {
        let Term::Filter {
            field: Field::Type,
            values,
        } = &part.term
        else {
            parts.push(part.clone());
            continue;
        };
        let negated = part.negated;
        let (mut kept, mut words) = (Vec::new(), Vec::new());
        for value in values {
            if short_type(&value.text).is_some() {
                kept.push(value.clone());
            } else if let Some(short) = plural_type(&value.text) {
                readings.push(Reading::Plural {
                    given: value.text.clone(),
                    name: short.name,
                    negated,
                });
                kept.push(Value {
                    text: short.name.to_owned(),
                    span: value.span,
                });
            } else {
                readings.push(Reading::Unknown {
                    given: value.text.clone(),
                    negated,
                });
                if !negated {
                    words.push(word(value));
                }
            }
        }
        if !kept.is_empty() {
            parts.push(Part {
                term: Term::Filter {
                    field: Field::Type,
                    values: kept,
                },
                negated,
                span: part.span,
            });
        }
        parts.append(&mut words);
    }
    (Query::new(parts), readings)
}

/// The part that searches for `value` as a word, or as a phrase when it
/// would not parse back as one word.
fn word(value: &Value) -> Part {
    let text = value.text.clone();
    let term = if needs_quotes(&text) {
        Term::Phrase { text }
    } else {
        Term::Word { text }
    };
    Part {
        term,
        negated: false,
        span: value.span,
    }
}

#[cfg(test)]
mod tests;
