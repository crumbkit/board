//! Each place a record fails its schema, with the sentence that says how to
//! fix it, for a refusal that lists every fault at once.

use jsonschema::ValidationError;
use jsonschema::error::{TypeKind, ValidationErrorKind};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use board_model::escaped;
use serde_json::Value;

use crate::{REFERENCE_FORMAT, Schema};

/// The most faults a refusal lists.
pub const MAX_FAULTS: usize = 8;

/// The most characters a refusal's fault lines take, unless its first
/// fault line alone is longer: Board drops whole lines to fit and never
/// cuts one.
pub const MAX_REFUSAL: usize = 1_500;

/// The most bytes of schema or record text a fault line quotes: a
/// description, a property name, a pattern, a `const` value, or the joined
/// `enum` values and property names it lists. Longer text is left out
/// whole, never cut, and its length is read without reading the text, so a
/// fault costs a bounded amount whatever the size of the schema.
const MAX_SCHEMA_TEXT: usize = MAX_REFUSAL;

/// The longest schema path, in bytes, at which a fault looks up the schema
/// around its keyword, for a description or property names.
const MAX_SCHEMA_PATH: usize = 4 * MAX_SCHEMA_TEXT;

/// The most branches of a `oneOf` or `anyOf`, and the most property names
/// of each branch, that a fault reads to say how the branches differ.
pub(crate) const MAX_BRANCHES: usize = 32;
const MAX_BRANCH_NAMES: usize = 64;

/// The most entries of a `type` list a fault names.
const MAX_TYPES: usize = 8;

/// The most items a listing reads, listed or not.
const MAX_LISTING: usize = 64;

/// One place a record fails its schema: the JSON pointer of the value at
/// fault, as the record holds it, and what to do about it, with each
/// property name it quotes in Rust's debug quotes and every other text
/// from the record or the schema escaped by [`escaped`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub pointer: String,
    pub fix: String,
}

impl Fault {
    /// The line a refusal prints for the fault, such as
    /// `at "/status": "doing" is not allowed; use one of "open", "done"`.
    pub fn line(&self) -> String {
        format!("at {}: {}", place(&self.pointer), self.fix)
    }
}

/// Every fault of a refused record: the first [`MAX_FAULTS`] in pointer
/// order, how many there are in all, and the smallest input its schema
/// admits, which only a refusal of what the caller wrote names
/// ([`crate::RecordError::with_smallest`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Faults {
    pub listed: Vec<Fault>,
    pub total: usize,
    pub smallest: Option<Value>,
}

impl Faults {
    /// What a refusal prints after its subject, as a first line and the
    /// lines after it: the one fault on the first line, or a count on the
    /// first line, each fault on its own line, and `and <n> more` for the
    /// faults not listed, then the smallest input, in at most
    /// [`MAX_REFUSAL`] characters. When they would not fit, the smallest
    /// input goes first, then whole fault lines from the end, counted in
    /// `and <n> more`; the first fault is always printed.
    pub fn lines(&self) -> (String, Vec<String>) {
        self.lines_with(&[])
    }

    /// The fault lines of [`Faults::lines`], then `notes`, each on a line
    /// of its own, then `smallest input: <json>` when the smallest input is
    /// known and every line fits in [`MAX_REFUSAL`] characters with it.
    /// The smallest input is the line dropped first: it goes before any
    /// fault line does, and a note is never dropped.
    pub fn lines_with(&self, notes: &[String]) -> (String, Vec<String>) {
        let (head, mut lines) = self.faulted();
        lines.extend(notes.iter().cloned());
        if let Some(smallest) = &self.smallest {
            lines.push(format!(
                "smallest input: {}",
                escaped(&smallest.to_string())
            ));
            if length(&head, &lines) > MAX_REFUSAL {
                lines.pop();
            }
        }
        (head, lines)
    }

    /// The fault lines alone, as [`Faults::lines`] describes them, in at
    /// most [`MAX_REFUSAL`] characters.
    fn faulted(&self) -> (String, Vec<String>) {
        if let [one] = self.listed.as_slice()
            && self.total == 1
        {
            return (format!("fails its schema {}", one.line()), Vec::new());
        }
        let head = format!("fails its schema in {} places:", self.total);
        let listed: Vec<String> = self.listed.iter().map(Fault::line).collect();
        let mut kept = listed.len();
        loop {
            let mut lines = listed[..kept].to_vec();
            if self.total > kept {
                lines.push(format!("and {} more", self.total - kept));
            }
            if kept <= 1 || length(&head, &lines) <= MAX_REFUSAL {
                return (head, lines);
            }
            kept -= 1;
        }
    }

    /// [`Faults::lines`] on one line, each line after the first after
    /// `; `, as a JSON failure's message and a refused line of a batch
    /// print it.
    pub fn said(&self) -> String {
        self.said_with(&[])
    }

    /// [`Faults::lines_with`] on one line: a count's first fault after a
    /// space, and each other line after `; `.
    pub fn said_with(&self, notes: &[String]) -> String {
        let (head, lines) = self.lines_with(notes);
        let counted = !matches!(self.listed.as_slice(), [_] if self.total == 1);
        let mut said = head;
        for (at, line) in lines.iter().enumerate() {
            said.push_str(if at == 0 && counted { " " } else { "; " });
            said.push_str(line);
        }
        said
    }
}

/// The characters `head` and `lines` take, each line after a line break
/// and two spaces.
fn length(head: &str, lines: &[String]) -> usize {
    head.chars().count()
        + (lines.iter())
            .map(|line| 3 + line.chars().count())
            .sum::<usize>()
}

/// How a refusal names the place at `pointer`: `its root`, or the pointer
/// quoted and escaped as Rust's debug format writes it, as Board 0.2.0
/// printed it, so a name that reads like a fault line, such as
/// `title: 42 is a number`, never passes as one.
pub fn place(pointer: &str) -> Cow<'_, str> {
    if pointer.is_empty() {
        Cow::Borrowed("its root")
    } else {
        Cow::Owned(format!("{pointer:?}"))
    }
}

/// A property name as a fault quotes it: in Rust's debug quotes, so a
/// backtick, a quote or a line break in it can never end the name early.
fn name(name: &str) -> String {
    format!("{name:?}")
}

impl Schema {
    /// The faults of `errors`, every failure of a record, and the first
    /// error in pointer order; `None` when there is none. Errors are read
    /// one at a time and only the first [`MAX_FAULTS`] in pointer order
    /// are kept. Two errors are one fault when they share a pointer, a
    /// keyword and what the keyword names, so a value that many subschemas
    /// refuse alike is counted once. A fault past the first whose pointer
    /// is longer than [`MAX_SCHEMA_TEXT`] bytes is counted and not listed.
    /// Sentences are written only for the faults kept. The one exception is
    /// the text of the allowed values of an `enum` or `const` fault, which
    /// the identity check writes for every error; that text is capped, so
    /// the cost of each error stays bounded whatever the number of errors.
    pub(crate) fn faults<'r>(
        &self,
        errors: impl Iterator<Item = ValidationError<'r>>,
    ) -> Option<(ValidationError<'r>, Faults)> {
        let mut seen: HashSet<u64> = HashSet::new();
        let mut kept: Vec<(String, ValidationError<'r>)> = Vec::with_capacity(MAX_FAULTS + 1);
        for error in errors {
            let pointer = error.instance_path().to_string();
            if !seen.insert(identity(&pointer, error.kind())) {
                continue;
            }
            // An equal pointer goes after the ones kept, so the first
            // error at the least pointer stays first.
            let at = kept.partition_point(|(each, _)| *each <= pointer);
            if at < MAX_FAULTS {
                kept.insert(at, (pointer, error));
                kept.truncate(MAX_FAULTS);
            }
        }
        if kept.is_empty() {
            return None;
        }
        let listed = (kept.iter().enumerate())
            .filter(|(at, (pointer, _))| *at == 0 || pointer.len() <= MAX_SCHEMA_TEXT)
            .map(|(_, (pointer, error))| Fault {
                pointer: pointer.clone(),
                fix: self.fix(error, pointer),
            })
            .collect();
        let (_, first) = kept.swap_remove(0);
        let total = seen.len();
        Some((
            first,
            Faults {
                listed,
                total,
                smallest: None,
            },
        ))
    }

    /// What to do about `error`, by its kind.
    fn fix(&self, error: &ValidationError<'_>, pointer: &str) -> String {
        // A path past the cap is looked up nowhere, so a fault never reads
        // a long property name more than once.
        let keyword =
            Some(error.schema_path().as_str()).filter(|path| path.len() <= MAX_SCHEMA_PATH);
        let value: &Value = error.instance();
        let instance = escaped(&shown(value));
        match error.kind() {
            ValidationErrorKind::AdditionalProperties { unexpected }
            | ValidationErrorKind::UnevaluatedProperties { unexpected } => {
                self.unexpected_fix(keyword, pointer, unexpected)
            }
            ValidationErrorKind::Required { property } => self.required_fix(keyword, property),
            ValidationErrorKind::Enum { options } => {
                format!("{instance} is not allowed; {}", allowed(options))
            }
            ValidationErrorKind::Constant { expected_value } => {
                format!("{instance} is not allowed; {}", fixed(expected_value))
            }
            ValidationErrorKind::Type { kind } => self.type_fix(keyword, value, kind),
            ValidationErrorKind::Format { format } if format == REFERENCE_FORMAT => {
                format!("{instance} is not a logical path; give one that starts with /")
            }
            ValidationErrorKind::OneOfNotValid { .. } | ValidationErrorKind::AnyOf { .. } => {
                let none = "matches none of the forms its schema allows";
                match self.telling(keyword) {
                    Some(telling) => format!("{none}; they differ in {telling}"),
                    None => none.to_owned(),
                }
            }
            ValidationErrorKind::OneOfMultipleValid { .. } => {
                let many = "matches more than one form its schema allows";
                match self.telling(keyword) {
                    Some(telling) => format!("{many}; set {telling} to choose one"),
                    None => many.to_owned(),
                }
            }
            kind if quoted_len(kind) > MAX_SCHEMA_TEXT => format!(
                "{instance} fails its schema's `{}`, which is longer than {MAX_SCHEMA_TEXT} bytes",
                kind.keyword()
            ),
            // The validator's own message quotes the value whole.
            kind if printed_len(value, MAX_SCHEMA_TEXT) > MAX_SCHEMA_TEXT => {
                format!("{instance} fails its schema's `{}`", kind.keyword())
            }
            _ => escaped(&error.to_string()),
        }
    }

    /// What to do about the properties `unexpected` of the object at
    /// `pointer` that the schema at `keyword` does not name. Only the
    /// object at the root is named by a type, and only by the type its
    /// schema fixes with a `const` on `$type`, since that schema is the one
    /// that refused it: the `$type` a record or an input holds names no
    /// type, and a nested object is checked by its property's schema.
    fn unexpected_fix(
        &self,
        keyword: Option<&str>,
        pointer: &str,
        unexpected: &[String],
    ) -> String {
        let (named, all) =
            keyword.map_or_else(|| (Vec::new(), 0), |keyword| self.named_within(keyword));
        let takes = (self.document().pointer("/properties/$type/const"))
            .and_then(Value::as_str)
            .filter(|record_type| pointer.is_empty() && record_type.len() <= MAX_SCHEMA_TEXT)
            .map_or_else(
                || "it takes".to_owned(),
                |record_type| format!("{} takes", escaped(record_type)),
            );
        let dropped = listing(unexpected.iter(), unexpected.len(), |each, left| {
            (each.len() + 2 <= left).then(|| name(each))
        })
        .unwrap_or_else(|| match unexpected.len() {
            1 => "the property it does not name, whose name is too long to print".to_owned(),
            many => {
                format!("the {many} properties it does not name, whose names are too long to print")
            }
        });
        if all == 0 {
            return format!("drop {dropped}; it takes no other property");
        }
        let listed = listing(named.into_iter(), all, |each, left| {
            (each.len() + 2 <= left).then(|| name(each))
        });
        match listed {
            Some(listed) => format!("drop {dropped}; {takes} {listed}"),
            None => {
                format!("drop {dropped}; {takes} only properties whose names are too long to list")
            }
        }
    }

    /// What to do about the missing required `property`, with its
    /// description from the schema at `keyword`.
    fn required_fix(&self, keyword: Option<&str>, property: &Value) -> String {
        let Some(property) = property
            .as_str()
            .filter(|property| property.len() <= MAX_SCHEMA_TEXT)
        else {
            return format!(
                "add the property its schema requires, whose name is longer than {MAX_SCHEMA_TEXT} bytes"
            );
        };
        let description = (keyword.and_then(|keyword| self.at(keyword)))
            .and_then(|parent| parent.get("properties")?.get(property))
            .and_then(described);
        with_description(format!("add {}", name(property)), description)
    }

    /// What to do about `instance`, which is not of `kind`, with the
    /// description of the schema at `keyword`.
    fn type_fix(&self, keyword: Option<&str>, instance: &Value, kind: &TypeKind) -> String {
        let wanted = match kind {
            TypeKind::Single(one) => article(&one.to_string()),
            TypeKind::Multiple(_) => {
                let names = (keyword.and_then(|keyword| self.document().pointer(keyword)))
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .take(MAX_TYPES)
                    .filter_map(Value::as_str)
                    .filter(|name| name.len() <= MAX_SCHEMA_TEXT)
                    .map(|name| article(&escaped(name)));
                names.collect::<Vec<_>>().join(" or ")
            }
        };
        let fix = if printed_len(instance, MAX_SCHEMA_TEXT) > MAX_SCHEMA_TEXT {
            format!("it is {}; give {wanted}", sized(instance))
        } else {
            format!(
                "{} is {}; give {wanted}",
                escaped(&instance.to_string()),
                article(kind_of(instance))
            )
        };
        let description = (keyword.and_then(|keyword| self.at(keyword))).and_then(described);
        with_description(fix, description)
    }

    /// The schema object that holds the keyword at `keyword`, a pointer
    /// into the document with no `$ref` followed.
    fn at(&self, keyword: &str) -> Option<&Value> {
        let parent = keyword.rsplit_once('/').map_or("", |(parent, _)| parent);
        self.document().pointer(parent)
    }

    /// The properties that tell apart the branches of the `oneOf` or
    /// `anyOf` at `keyword`: each that a branch fixes with a `const`, and
    /// each that some branch requires and another does not, in sorted
    /// order; `None` when there is none. It reads at most
    /// [`MAX_BRANCHES`] branches and [`MAX_BRANCH_NAMES`] property names of
    /// each, and skips a name longer than [`MAX_SCHEMA_TEXT`].
    fn telling(&self, keyword: Option<&str>) -> Option<String> {
        let branches = (keyword.and_then(|keyword| self.document().pointer(keyword)))
            .and_then(Value::as_array);
        let short = |name: &&str| name.len() <= MAX_SCHEMA_TEXT;
        let mut telling: BTreeSet<&str> = BTreeSet::new();
        let mut sets: Vec<BTreeSet<&str>> = Vec::new();
        for branch in branches.into_iter().flatten().take(MAX_BRANCHES) {
            let branch = self.followed(branch);
            let properties = branch.get("properties").and_then(Value::as_object);
            for (each, property) in properties.into_iter().flatten().take(MAX_BRANCH_NAMES) {
                if property.get("const").is_some() && short(&each.as_str()) {
                    telling.insert(each);
                }
            }
            sets.push(
                (branch.get("required").and_then(Value::as_array))
                    .into_iter()
                    .flatten()
                    .take(MAX_BRANCH_NAMES)
                    .filter_map(Value::as_str)
                    .filter(short)
                    .collect(),
            );
        }
        for each in sets.iter().flatten() {
            if !sets.iter().all(|set| set.contains(each)) {
                telling.insert(each);
            }
        }
        listing(telling.iter(), telling.len(), |each, left| {
            (each.len() + 2 <= left).then(|| name(each))
        })
    }

    /// `schema`, or the schema its local `$ref` names when it is only one
    /// and no longer than [`MAX_SCHEMA_PATH`].
    pub(crate) fn followed<'s>(&'s self, schema: &'s Value) -> &'s Value {
        let target = (schema.get("$ref").and_then(Value::as_str))
            .filter(|reference| reference.len() <= MAX_SCHEMA_PATH)
            .and_then(|reference| reference.strip_prefix('#'));
        target
            .and_then(|pointer| self.document().pointer(pointer))
            .unwrap_or(schema)
    }
}

/// `fix` followed by `: <description>` when there is a description.
fn with_description(fix: String, description: Option<&str>) -> String {
    match description {
        Some(description) => format!("{fix}: {}", escaped(description)),
        None => fix,
    }
}

/// A property schema's description, when it is no longer than
/// [`MAX_SCHEMA_TEXT`].
fn described(schema: &Value) -> Option<&str> {
    let description = schema.get("description")?.as_str()?;
    (description.len() <= MAX_SCHEMA_TEXT).then_some(description)
}

/// The bytes of schema text that the validator's own message for `kind`
/// quotes, read without reading the text, or more than
/// [`MAX_SCHEMA_TEXT`] once it is past it.
fn quoted_len(kind: &ValidationErrorKind) -> usize {
    match kind {
        ValidationErrorKind::Pattern { pattern } => pattern.len(),
        ValidationErrorKind::Format { format } => format.len(),
        ValidationErrorKind::ContentEncoding { content_encoding } => content_encoding.len(),
        ValidationErrorKind::ContentMediaType { content_media_type } => content_media_type.len(),
        ValidationErrorKind::Custom { keyword, message } => keyword.len() + message.len(),
        ValidationErrorKind::RegexEngineFailure { message } => message.len(),
        ValidationErrorKind::Not { schema } => printed_len(schema, MAX_SCHEMA_TEXT),
        ValidationErrorKind::PropertyNames { error } => quoted_len(error.kind()),
        _ => 0,
    }
}

/// The first of `items` that fit, joined with commas, then `and <n> more`
/// for the rest of the `all` there are; `None` when none fits. `say`
/// writes an item when it fits in the bytes left of [`MAX_SCHEMA_TEXT`],
/// measuring it before it writes it. A listing reads at most
/// [`MAX_LISTING`] items.
fn listing<T>(
    items: impl Iterator<Item = T>,
    all: usize,
    say: impl Fn(T, usize) -> Option<String>,
) -> Option<String> {
    let mut listed: Option<String> = None;
    let (mut count, mut left) = (0, MAX_SCHEMA_TEXT);
    for item in items.take(MAX_LISTING) {
        if let Some(said) = say(item, left.saturating_sub(2)) {
            left = left.saturating_sub(said.len() + 2);
            count += 1;
            listed = Some(match listed {
                Some(before) => format!("{before}, {said}"),
                None => said,
            });
        }
    }
    let listed = listed?;
    Some(if count < all {
        format!("{listed} and {} more", all - count)
    } else {
        listed
    })
}

/// What an `enum` fault's fix sentence says to use: the `options` that fit
/// in [`MAX_SCHEMA_TEXT`] bytes and how many more there are.
fn allowed(options: &Value) -> String {
    let options = options.as_array().map_or(&[][..], Vec::as_slice);
    match listing(options.iter(), options.len(), |option, left| {
        value_within(option, left).map(|value| escaped(&value))
    }) {
        Some(listed) => format!("use one of {listed}"),
        None => format!(
            "use one of the {} values its schema lists, which are too long to print",
            options.len()
        ),
    }
}

/// What a `const` fault's fix sentence says to use: `expected`, or that it
/// is longer than [`MAX_SCHEMA_TEXT`] bytes.
fn fixed(expected: &Value) -> String {
    match value_within(expected, MAX_SCHEMA_TEXT) {
        Some(value) => format!("use {}", escaped(&value)),
        None => {
            format!("use the value its schema fixes, which is longer than {MAX_SCHEMA_TEXT} bytes")
        }
    }
}

/// `value` as JSON when it fits in `left` bytes, measured before it is
/// written.
fn value_within(value: &Value, left: usize) -> Option<String> {
    (printed_len(value, left) <= left).then(|| value.to_string())
}

/// `value` as JSON when it prints in at most [`MAX_SCHEMA_TEXT`] bytes,
/// and otherwise its type and size, as `a string of 2000000 bytes`, so a
/// fault never copies a large value.
fn shown(value: &Value) -> String {
    value_within(value, MAX_SCHEMA_TEXT).unwrap_or_else(|| sized(value))
}

/// The type and size of `value`, read without reading the value.
fn sized(value: &Value) -> String {
    match value {
        Value::String(text) => format!("a string of {} bytes", text.len()),
        Value::Array(items) => format!("an array of {} items", items.len()),
        Value::Object(members) => format!("an object of {} properties", members.len()),
        other => article(kind_of(other)),
    }
}

/// What `error` says with its value given only by type and size, as
/// `it is a string of 180 bytes; give an integer`, so a reason too long to
/// quote the value whole never quotes part of it.
pub(crate) fn brief(error: &ValidationError<'_>) -> String {
    let value = sized(error.instance());
    match error.kind() {
        ValidationErrorKind::Type {
            kind: TypeKind::Single(one),
        } => format!("it is {value}; give {}", article(&one.to_string())),
        kind => format!("{value} fails its schema's `{}`", kind.keyword()),
    }
}

/// About how many bytes `value` takes as JSON, counting no escapes, read
/// only until the count passes `most`.
pub(crate) fn printed_len(value: &Value, most: usize) -> usize {
    fn add(value: &Value, most: usize, total: &mut usize) {
        if *total > most {
            return;
        }
        match value {
            Value::Null | Value::Bool(true) => *total += 4,
            Value::Bool(false) => *total += 5,
            Value::Number(number) => *total += number.to_string().len(),
            Value::String(text) => *total += text.len() + 2,
            Value::Array(items) => {
                *total += 2;
                for item in items {
                    *total += 1;
                    add(item, most, total);
                    if *total > most {
                        return;
                    }
                }
            }
            Value::Object(members) => {
                *total += 2;
                for (key, member) in members {
                    *total += key.len() + 4;
                    add(member, most, total);
                    if *total > most {
                        return;
                    }
                }
            }
        }
    }
    let mut total = 0;
    add(value, most, &mut total);
    total
}

/// What makes two errors at `pointer` one fault: the keyword, and what it
/// names that its sentence depends on, such as the missing property, the
/// pattern, or the values an `enum` or a `const` allows. It reads a name
/// only up to [`MAX_SCHEMA_TEXT`] bytes and the first [`MAX_LISTING`]
/// names of a list, and an `enum` or a `const` as its fix sentence prints
/// it, so two faults whose sentences print alike are one fault.
fn identity(pointer: &str, kind: &ValidationErrorKind) -> u64 {
    let mut hasher = DefaultHasher::new();
    pointer.hash(&mut hasher);
    kind.keyword().hash(&mut hasher);
    let named = |text: &str, hasher: &mut DefaultHasher| {
        if text.len() <= MAX_SCHEMA_TEXT {
            text.hash(hasher);
        } else {
            text.len().hash(hasher);
        }
    };
    match kind {
        ValidationErrorKind::Required { property } => {
            named(property.as_str().unwrap_or_default(), &mut hasher);
        }
        ValidationErrorKind::AdditionalProperties { unexpected }
        | ValidationErrorKind::UnevaluatedProperties { unexpected } => {
            unexpected.len().hash(&mut hasher);
            for each in unexpected.iter().take(MAX_LISTING) {
                named(each, &mut hasher);
            }
        }
        ValidationErrorKind::Type { kind } => format!("{kind:?}").hash(&mut hasher),
        ValidationErrorKind::Format { format } => named(format, &mut hasher),
        ValidationErrorKind::Pattern { pattern } => named(pattern, &mut hasher),
        ValidationErrorKind::Enum { options } => allowed(options).hash(&mut hasher),
        ValidationErrorKind::Constant { expected_value } => {
            fixed(expected_value).hash(&mut hasher);
        }
        _ => {}
    }
    hasher.finish()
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
