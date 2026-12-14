//! Each place a record fails its schema, with the sentence that says how to
//! fix it, for a refusal that lists every fault at once
//! (docs/architecture/errors.md, Schema refusals).

use jsonschema::ValidationError;
use jsonschema::error::{TypeKind, ValidationErrorKind};
use serde_json::Value;

use crate::{REFERENCE_FORMAT, Schema};

/// The most faults a refusal lists.
pub const MAX_FAULTS: usize = 8;

/// The most characters a refusal's fault lines and smallest input take,
/// unless its first fault line alone is longer: Board drops lines to fit and
/// never cuts one.
pub const MAX_REFUSAL: usize = 1_500;

/// One place a record fails its schema: the JSON pointer of the value at
/// fault, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub pointer: String,
    pub fix: String,
}

impl Fault {
    /// The line a refusal prints for the fault, such as
    /// `at /status: "doing" is not allowed; use one of "open", "done"`.
    pub fn line(&self) -> String {
        format!("at {}: {}", place(&self.pointer), self.fix)
    }
}

/// Every fault of a refused record: the first [`MAX_FAULTS`] in pointer
/// order, how many there are in all, and the smallest input the schema
/// admits when Board can build one.
#[derive(Clone, Debug, PartialEq)]
pub struct Faults {
    pub listed: Vec<Fault>,
    pub total: usize,
    pub smallest: Option<Value>,
}

impl Faults {
    /// The predicate a refusal prints after its subject: the one fault on
    /// the same line, or a count and each fault on its own line, then `and
    /// <n> more` for the faults not listed, then the smallest input, in at
    /// most [`MAX_REFUSAL`] characters. When they would not fit, the
    /// smallest input goes first and then whole fault lines from the end,
    /// counted in `and <n> more`. No line is ever cut, so a value a fault
    /// quotes is printed whole or not at all, and the credential scan that
    /// runs over the printed refusal sees each value whole. The first fault
    /// is always printed, even when its line alone is longer than the
    /// budget.
    pub fn said(&self) -> String {
        let smallest = (self.smallest.as_ref()).map(|value| format!("smallest input: {value}"));
        let joined = |head: &str, lines: &[String], smallest: Option<&String>| {
            let mut text = head.to_owned();
            for line in lines.iter().chain(smallest) {
                text.push_str("\n  ");
                text.push_str(line);
            }
            text
        };
        if let [one] = self.listed.as_slice()
            && self.total == 1
        {
            let head = format!("fails its schema {}", one.line());
            let whole = joined(&head, &[], smallest.as_ref());
            return if whole.chars().count() <= MAX_REFUSAL {
                whole
            } else {
                head
            };
        }
        let head = format!("fails its schema in {} places:", self.total);
        let listed: Vec<String> = self.listed.iter().map(Fault::line).collect();
        let with = |kept: usize| {
            let mut lines = listed[..kept].to_vec();
            if self.total > kept {
                lines.push(format!("and {} more", self.total - kept));
            }
            lines
        };
        let whole = joined(&head, &with(listed.len()), smallest.as_ref());
        if whole.chars().count() <= MAX_REFUSAL {
            return whole;
        }
        let mut kept = listed.len();
        loop {
            let text = joined(&head, &with(kept), None);
            if kept <= 1 || text.chars().count() <= MAX_REFUSAL {
                return text;
            }
            kept -= 1;
        }
    }
}

/// `text` cut to `most` characters, ending in `…` when cut.
pub(crate) fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(most - 1).collect();
    cut.push('…');
    cut
}

/// How a refusal names the place at `pointer`.
fn place(pointer: &str) -> &str {
    if pointer.is_empty() {
        "its root"
    } else {
        pointer
    }
}

impl Schema {
    /// The faults of `errors`, every failure of a record, in pointer order,
    /// with the smallest input the schema admits.
    pub(crate) fn faults(&self, errors: &[ValidationError<'_>]) -> Faults {
        let mut all: Vec<Fault> = errors
            .iter()
            .map(|error| Fault {
                pointer: error.instance_path().to_string(),
                fix: self.fix(error),
            })
            .collect();
        all.sort_by(|one, other| one.pointer.cmp(&other.pointer));
        all.dedup();
        let total = all.len();
        all.truncate(MAX_FAULTS);
        Faults {
            listed: all,
            total,
            smallest: self.smallest().cloned(),
        }
    }

    /// What to do about `error`, by its kind.
    fn fix(&self, error: &ValidationError<'_>) -> String {
        let keyword = error.schema_path().to_string();
        let instance = error.instance();
        match error.kind() {
            ValidationErrorKind::AdditionalProperties { unexpected }
            | ValidationErrorKind::UnevaluatedProperties { unexpected } => {
                let named = self.named(&keyword);
                let takes = match instance.get("$type").and_then(Value::as_str) {
                    Some(record_type) => format!("{record_type} takes"),
                    None => "it takes".to_owned(),
                };
                let dropped = ticked(unexpected.iter().map(String::as_str));
                if named.is_empty() {
                    format!("drop {dropped}; it takes no other property")
                } else {
                    format!("drop {dropped}; {takes} {}", named.join(", "))
                }
            }
            ValidationErrorKind::Required { property } => {
                let name = property.as_str().unwrap_or_default();
                let description = self
                    .at(&keyword)
                    .and_then(|parent| parent.get("properties")?.get(name))
                    .and_then(described);
                match description {
                    Some(description) => format!("add `{name}`: {description}"),
                    None => format!("add `{name}`"),
                }
            }
            ValidationErrorKind::Enum { options } => format!(
                "{instance} is not allowed; use one of {}",
                (options.as_array().into_iter().flatten())
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            ValidationErrorKind::Constant { expected_value } => {
                format!("{instance} is not allowed; use {expected_value}")
            }
            ValidationErrorKind::Type { kind } => {
                let wanted = match kind {
                    TypeKind::Single(one) => article(&one.to_string()),
                    TypeKind::Multiple(_) => {
                        let names = (self.document.pointer(&keyword))
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(article);
                        names.collect::<Vec<_>>().join(" or ")
                    }
                };
                let fix = format!(
                    "{instance} is {}; give {wanted}",
                    article(kind_of(instance))
                );
                match self.at(&keyword).and_then(described) {
                    Some(description) => format!("{fix}: {description}"),
                    None => fix,
                }
            }
            ValidationErrorKind::Format { format } if format == REFERENCE_FORMAT => {
                format!("{instance} is not a logical path; give one that starts with /")
            }
            ValidationErrorKind::OneOfNotValid { .. } | ValidationErrorKind::AnyOf { .. } => {
                let telling = self.telling(&keyword);
                if telling.is_empty() {
                    "matches none of the forms its schema allows".to_owned()
                } else {
                    format!(
                        "matches none of the forms its schema allows; they differ in {}",
                        ticked(telling.iter().map(String::as_str))
                    )
                }
            }
            ValidationErrorKind::OneOfMultipleValid { .. } => {
                let telling = self.telling(&keyword);
                format!(
                    "matches more than one form its schema allows; set {} to choose one",
                    ticked(telling.iter().map(String::as_str))
                )
            }
            _ => error.to_string(),
        }
    }

    /// The schema object that holds the keyword at `keyword`, a pointer
    /// into the document with no `$ref` followed.
    fn at(&self, keyword: &str) -> Option<&Value> {
        let parent = keyword.rsplit_once('/').map_or("", |(parent, _)| parent);
        self.document.pointer(parent)
    }

    /// The properties that tell apart the branches of the `oneOf` or
    /// `anyOf` at `keyword`: each that a branch fixes with a `const`, and
    /// each that some branch requires and another does not, in sorted order.
    fn telling(&self, keyword: &str) -> Vec<String> {
        let branches = self.document.pointer(keyword).and_then(Value::as_array);
        let mut fixed: Vec<String> = Vec::new();
        let mut sets: Vec<Vec<String>> = Vec::new();
        for branch in branches.into_iter().flatten() {
            let branch = self.followed(branch);
            let properties = branch.get("properties").and_then(Value::as_object);
            for (name, property) in properties.into_iter().flatten() {
                if property.get("const").is_some() {
                    fixed.push(name.clone());
                }
            }
            sets.push(
                (branch.get("required").and_then(Value::as_array))
                    .into_iter()
                    .flatten()
                    .filter_map(|name| name.as_str().map(str::to_owned))
                    .collect(),
            );
        }
        let required = (sets.iter().flatten())
            .filter(|name| !sets.iter().all(|set| set.contains(name)))
            .cloned();
        let mut telling: Vec<String> = fixed.into_iter().chain(required).collect();
        telling.sort();
        telling.dedup();
        telling
    }

    /// `schema`, or the schema its local `$ref` names when it is only one.
    pub(crate) fn followed<'s>(&'s self, schema: &'s Value) -> &'s Value {
        let target = schema.get("$ref").and_then(Value::as_str);
        let target = target.and_then(|reference| reference.strip_prefix('#'));
        target
            .and_then(|pointer| self.document.pointer(pointer))
            .unwrap_or(schema)
    }
}

/// A property schema's description.
fn described(schema: &Value) -> Option<String> {
    let description = schema.get("description")?.as_str()?;
    Some(description.to_owned())
}

/// Each name in backticks, joined with commas.
fn ticked<'n>(names: impl Iterator<Item = &'n str>) -> String {
    names
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The JSON type of `value`, as a schema's `type` names it.
fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_i64() || number.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// `name` after `a` or `an`, or alone for `null`.
fn article(name: &str) -> String {
    match name {
        "null" => "null".to_owned(),
        "integer" | "array" | "object" => format!("an {name}"),
        _ => format!("a {name}"),
    }
}
