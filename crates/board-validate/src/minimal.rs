//! The smallest input a schema admits, which a refusal prints so that the
//! caller can start again from a value that fits: each required property, each
//! `const`, the first `enum` value, an empty list where a list may be empty,
//! and a placeholder that names what a free string holds.

use std::cell::Cell;

use jsonschema::ValidationError;
use jsonschema::error::ValidationErrorKind;
use serde_json::{Map, Value};

use crate::Schema;

/// How deep the smallest input may nest before Board gives up on it.
const MAX_DEPTH: usize = 16;

/// The most schema nodes the walk visits before Board gives up on the
/// smallest input, so a schema whose required `$ref`s fan out without
/// recursion costs a bounded walk.
const MAX_VISITS: usize = 4_096;

/// The most characters of a description a placeholder quotes.
const MAX_PLACEHOLDER: usize = 80;

impl Schema {
    /// The smallest input the schema admits, or `None` when it names a
    /// recursive `$ref` on the way, nests deeper than 16, takes more than
    /// 4,096 schema nodes to build, or holds a form
    /// Board cannot fill, such as a `false` schema or an `if` whose input
    /// would fail for a reason other than a placeholder. A free string holds
    /// a placeholder such as `<What the task is, in a line.>`, which may
    /// itself fail a `pattern` or a `format` that the caller must fill in.
    pub fn smallest(&self) -> Option<&Value> {
        self.smallest
            .get_or_init(|| {
                let walk = Smallest {
                    schema: self,
                    visits: Cell::new(0),
                };
                let built = walk.of(&self.document, None, None, &mut Vec::new())?;
                self.fails_only_on_placeholders(&built).then_some(built)
            })
            .as_ref()
    }

    /// Whether every failure of `value` is at a string that holds a
    /// placeholder, or is an `anyOf` or `oneOf` with a branch that fails
    /// only so.
    pub(crate) fn fails_only_on_placeholders(&self, value: &Value) -> bool {
        self.validator
            .iter_errors(value)
            .all(|error| on_placeholder(&error))
    }
}

/// Whether `error` fails only because a placeholder is not yet filled in.
fn on_placeholder(error: &ValidationError<'_>) -> bool {
    match error.kind() {
        ValidationErrorKind::AnyOf { context } | ValidationErrorKind::OneOfNotValid { context } => {
            (context.iter()).any(|branch| branch.iter().all(on_placeholder))
        }
        _ => {
            (error.instance().as_str()).is_some_and(|text| text.contains('<') && text.contains('>'))
        }
    }
}

/// The properties of the object a schema sits in, for a branch that names
/// only which of them are required.
type Outer<'s> = Option<&'s Map<String, Value>>;

/// The walk that builds the smallest input of `schema`'s document.
struct Smallest<'s> {
    schema: &'s Schema,
    /// The schema nodes visited so far, up to [`MAX_VISITS`].
    visits: Cell<usize>,
}

impl<'s> Smallest<'s> {
    /// The smallest value `node` admits, where `name` is the property that
    /// holds it, `outer` the properties of the object around a branch, and
    /// `refs` the `$ref`s followed on the way.
    fn of(
        &self,
        node: &'s Value,
        name: Option<&str>,
        outer: Outer<'s>,
        refs: &mut Vec<&'s str>,
    ) -> Option<Value> {
        if refs.len() > MAX_DEPTH || self.visits.get() >= MAX_VISITS {
            return None;
        }
        self.visits.set(self.visits.get() + 1);
        let node = match node {
            Value::Bool(true) => return Some(Value::Null),
            Value::Object(node) => node,
            _ => return None,
        };
        if let Some(reference) = node.get("$ref").and_then(Value::as_str) {
            if refs.contains(&reference) {
                return None;
            }
            let target = self.schema.document.pointer(reference.strip_prefix('#')?)?;
            refs.push(reference);
            let found = self.of(target, name, outer, refs);
            refs.pop();
            return found;
        }
        if let Some(fixed) = node.get("const") {
            return Some(fixed.clone());
        }
        if let Some(first) = node.get("enum").and_then(Value::as_array) {
            return first.first().cloned();
        }
        let inner = node.get("properties").and_then(Value::as_object).or(outer);
        let mut merged = self.typed(node, name, outer, refs)?;
        for (keyword, all) in [("allOf", true), ("oneOf", false), ("anyOf", false)] {
            let Some(branches) = node.get(keyword).and_then(Value::as_array) else {
                continue;
            };
            for branch in branches.iter().take(if all { branches.len() } else { 1 }) {
                let part = self.of(branch, name, inner, refs)?;
                merged = match (merged, part) {
                    (Value::Object(mut one), Value::Object(other)) => {
                        for (key, value) in other {
                            one.entry(key).or_insert(value);
                        }
                        Value::Object(one)
                    }
                    (Value::Null, part) => part,
                    (kept, _) => kept,
                };
            }
        }
        Some(merged)
    }

    /// The smallest value of `node`'s `type`, or of an object when it has
    /// properties or required ones but no type, or `null` when it says
    /// neither. A required property `node` does not describe is looked up
    /// in `outer`.
    fn typed(
        &self,
        node: &'s Map<String, Value>,
        name: Option<&str>,
        outer: Outer<'s>,
        refs: &mut Vec<&'s str>,
    ) -> Option<Value> {
        let kind = match node.get("type") {
            Some(Value::String(kind)) => kind.as_str(),
            Some(Value::Array(kinds)) => (kinds.iter().filter_map(Value::as_str))
                .find(|kind| *kind != "null")
                .unwrap_or("null"),
            _ if node.contains_key("properties") || node.contains_key("required") => "object",
            _ => return Some(Value::Null),
        };
        Some(match kind {
            "object" => {
                let mut object = Map::new();
                let properties = node.get("properties").and_then(Value::as_object);
                let required = node.get("required").and_then(Value::as_array);
                for property in required.into_iter().flatten().filter_map(Value::as_str) {
                    let schema = (properties.and_then(|properties| properties.get(property)))
                        .or_else(|| outer?.get(property));
                    let value = match schema {
                        Some(schema) => self.of(schema, Some(property), None, refs)?,
                        None => Value::Null,
                    };
                    object.insert(property.to_owned(), value);
                }
                // An object that needs more properties takes the first optional ones.
                let least = node
                    .get("minProperties")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                for (property, schema) in properties.into_iter().flatten() {
                    if object.len() as u64 >= least {
                        break;
                    }
                    if !object.contains_key(property) {
                        let value = self.of(schema, Some(property), None, refs)?;
                        object.insert(property.clone(), value);
                    }
                }
                Value::Object(object)
            }
            "array" => {
                let least = node.get("minItems").and_then(Value::as_u64).unwrap_or(0);
                let items = node.get("items");
                let mut list = Vec::new();
                for _ in 0..least.min(4) {
                    let item = match items {
                        Some(items) => self.of(items, name, None, refs)?,
                        None => Value::Null,
                    };
                    list.push(item);
                }
                Value::Array(list)
            }
            "string" => Value::String(placeholder(node, name)),
            "integer" | "number" => {
                let least = (node.get("minimum").and_then(Value::as_i64))
                    .or_else(|| {
                        (node.get("exclusiveMinimum").and_then(Value::as_i64)).map(|n| n + 1)
                    })
                    .unwrap_or(0);
                Value::from(least)
            }
            "boolean" => Value::Bool(false),
            "null" => Value::Null,
            _ => return None,
        })
    }
}

/// The placeholder of a free string: what it holds, in angle brackets,
/// after the fixed text its `pattern` starts with, as in
/// `local_<session>`.
fn placeholder(node: &Map<String, Value>, name: Option<&str>) -> String {
    let said = (node.get("description").and_then(Value::as_str))
        .map(|description| description.split("\n\n").next().unwrap_or(description))
        .map(|description| description.split("; ").next().unwrap_or(description))
        .or(name)
        .unwrap_or("text");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = crate::faults::cut(&said, MAX_PLACEHOLDER);
    let prefix = (node.get("pattern").and_then(Value::as_str))
        .and_then(|pattern| pattern.strip_prefix('^'))
        .map_or_else(String::new, |pattern| {
            pattern
                .chars()
                .take_while(|c| c.is_alphanumeric() || "/_-:".contains(*c))
                .collect::<String>()
        });
    format!("{prefix}<{said}>")
}

#[cfg(test)]
mod tests;
