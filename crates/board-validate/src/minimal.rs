//! The smallest input a schema admits, which a refusal prints so that the
//! caller can start again from a value that fits: each required property, each
//! `const`, the first `enum` value, an empty list where a list may be empty,
//! and a placeholder that names what a free string holds.

use std::cell::{Cell, RefCell};

use jsonschema::ValidationError;
use jsonschema::error::ValidationErrorKind;
use serde_json::{Map, Value};

use crate::Schema;

/// How many `$ref`s the walk may follow on one chain before Board gives up
/// on the smallest input.
const MAX_DEPTH: usize = 16;

/// How deep the walk may descend through schema nodes, `$ref`s or not,
/// before Board gives up on the smallest input.
const MAX_NESTING: usize = 32;

/// The longest `$ref` the walk follows, in bytes: a longer one ends the
/// smallest input, so no `$ref` is compared or resolved at a cost that
/// grows with its length.
const MAX_REF: usize = 1_024;

/// The most entries of a `type` list the walk reads.
const MAX_TYPES: usize = 8;

/// The most schema nodes the walk visits before Board gives up on the
/// smallest input, so a schema whose required `$ref`s fan out without
/// recursion costs a bounded walk.
const MAX_VISITS: usize = 4_096;

/// The most bytes the smallest input may print as JSON before Board gives
/// up on it: a refusal's budget, which a longer line could never fit, so a
/// schema whose `$ref`s copy a large `const` many times costs a bounded
/// walk.
const MAX_PRINTED: usize = crate::faults::MAX_REFUSAL;

/// The most characters of a description a placeholder quotes.
const MAX_PLACEHOLDER: usize = 80;

/// The most characters of a description, or of a property's name, that a
/// placeholder reads before it splits and joins the words: four times what
/// it quotes, so each placeholder costs a bounded amount whatever the
/// length of the text.
const MAX_SAID: usize = 4 * MAX_PLACEHOLDER;

impl Schema {
    /// The smallest input the schema admits, or `None` when it names a
    /// recursive `$ref` on the way, follows more than 16 `$ref`s on one
    /// chain, nests deeper than 32 schema nodes, names a `$ref` longer than
    /// 1,024 bytes, takes more than 4,096 schema nodes to build, would print
    /// longer than 1,500 bytes, or holds a form
    /// Board cannot fill, such as a `false` schema or an `if` whose input
    /// would fail for a reason other than a placeholder. A free string holds
    /// a placeholder such as `<What the task is, in a line.>`, which may
    /// itself fail a `pattern` or a `format` that the caller must fill in.
    pub fn smallest(&self) -> Option<&Value> {
        self.built().0.as_ref()
    }

    /// Each placeholder of [`Schema::smallest`], with the parts Board read
    /// it from, which a credential scan reads.
    pub fn smallest_placeholders(&self) -> &[Placeholder] {
        &self.built().1
    }

    /// The smallest input, built on the first call, and its placeholders.
    fn built(&self) -> &(Option<Value>, Vec<Placeholder>) {
        self.smallest.get_or_init(|| {
            let (built, _, placeholders) = self.walked();
            let placeholders = if built.is_some() {
                placeholders
            } else {
                Vec::new()
            };
            (built, placeholders)
        })
    }

    /// Whether [`Schema::smallest`] has built the smallest input, which
    /// only a refusal or a short help does.
    pub fn smallest_built(&self) -> bool {
        self.smallest.get().is_some()
    }

    /// The smallest input, as [`Schema::smallest`] gives it, how many
    /// schema nodes the walk visited to build it, and its placeholders.
    fn walked(&self) -> (Option<Value>, usize, Vec<Placeholder>) {
        let walk = Smallest {
            schema: self,
            visits: Cell::new(0),
            nesting: Cell::new(0),
            printed: Cell::new(0),
            placeholders: RefCell::new(Vec::new()),
        };
        let built = walk.of(&self.document, None, None, &mut Vec::new());
        let built = built.filter(|built| self.fails_only_on_placeholders(built));
        (built, walk.visits.get(), walk.placeholders.into_inner())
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
    /// How deep the walk is now, up to [`MAX_NESTING`].
    nesting: Cell<usize>,
    /// The bytes the values built so far print as JSON, counted before
    /// each is copied, up to [`MAX_PRINTED`].
    printed: Cell<usize>,
    /// Each placeholder built so far.
    placeholders: RefCell<Vec<Placeholder>>,
}

impl<'s> Smallest<'s> {
    /// Counts `bytes` more of printed JSON, and `None` once the count passes
    /// [`MAX_PRINTED`].
    fn charge(&self, bytes: usize) -> Option<()> {
        let printed = self.printed.get().saturating_add(bytes);
        self.printed.set(printed);
        (printed <= MAX_PRINTED).then_some(())
    }

    /// `value`, once the bytes it prints as JSON are counted, or `None`
    /// when they pass [`MAX_PRINTED`]: the count stops early, so a large
    /// value is never copied.
    fn copied(&self, value: &Value) -> Option<Value> {
        let left = MAX_PRINTED.saturating_sub(self.printed.get());
        self.charge(printed_len(value, left))?;
        Some(value.clone())
    }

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
        if refs.len() > MAX_DEPTH
            || self.visits.get() >= MAX_VISITS
            || self.nesting.get() >= MAX_NESTING
        {
            return None;
        }
        self.visits.set(self.visits.get() + 1);
        self.nesting.set(self.nesting.get() + 1);
        let found = self.node(node, name, outer, refs);
        self.nesting.set(self.nesting.get() - 1);
        found
    }

    /// The smallest value `node` admits, once [`Smallest::of`] has counted
    /// the visit.
    fn node(
        &self,
        node: &'s Value,
        name: Option<&str>,
        outer: Outer<'s>,
        refs: &mut Vec<&'s str>,
    ) -> Option<Value> {
        let node = match node {
            Value::Bool(true) => return self.copied(&Value::Null),
            Value::Object(node) => node,
            _ => return None,
        };
        if let Some(reference) = node.get("$ref").and_then(Value::as_str) {
            if reference.len() > MAX_REF || refs.contains(&reference) {
                return None;
            }
            let target = self.schema.document.pointer(reference.strip_prefix('#')?)?;
            refs.push(reference);
            let found = self.of(target, name, outer, refs);
            refs.pop();
            return found;
        }
        if let Some(fixed) = node.get("const") {
            return self.copied(fixed);
        }
        if let Some(first) = node.get("enum").and_then(Value::as_array) {
            return self.copied(first.first()?);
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
            Some(Value::Array(kinds)) => (kinds.iter().take(MAX_TYPES).filter_map(Value::as_str))
                .find(|kind| *kind != "null")
                .unwrap_or("null"),
            _ if node.contains_key("properties") || node.contains_key("required") => "object",
            _ => return self.copied(&Value::Null),
        };
        Some(match kind {
            "object" => {
                self.charge(2)?;
                let mut object = Map::new();
                let properties = node.get("properties").and_then(Value::as_object);
                let required = node.get("required").and_then(Value::as_array);
                for property in required.into_iter().flatten().filter_map(Value::as_str) {
                    // The name is counted before its schema is visited, so a
                    // long one ends the walk there.
                    self.charge(property.len() + 4)?;
                    let schema = (properties.and_then(|properties| properties.get(property)))
                        .or_else(|| outer?.get(property));
                    let value = match schema {
                        Some(schema) => self.of(schema, Some(property), None, refs)?,
                        None => self.copied(&Value::Null)?,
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
                        self.charge(property.len() + 4)?;
                        let value = self.of(schema, Some(property), None, refs)?;
                        object.insert(property.clone(), value);
                    }
                }
                Value::Object(object)
            }
            "array" => {
                self.charge(2)?;
                let least = node.get("minItems").and_then(Value::as_u64).unwrap_or(0);
                let items = node.get("items");
                let mut list = Vec::new();
                for _ in 0..least.min(4) {
                    let item = match items {
                        Some(items) => self.of(items, name, None, refs)?,
                        None => self.copied(&Value::Null)?,
                    };
                    self.charge(1)?;
                    list.push(item);
                }
                Value::Array(list)
            }
            "string" => {
                let built = placeholder(node, name);
                self.charge(built.shown.len() + 2)?;
                let text = built.shown.clone();
                let mut placeholders = self.placeholders.borrow_mut();
                if !placeholders.contains(&built) {
                    placeholders.push(built);
                }
                Value::String(text)
            }
            "integer" | "number" => {
                // An `exclusiveMinimum` of the largest integer leaves none
                // above it, so there is no smallest input.
                let least = match node.get("minimum").and_then(Value::as_i64) {
                    Some(least) => least,
                    None => match node.get("exclusiveMinimum").and_then(Value::as_i64) {
                        Some(bound) => bound.checked_add(1)?,
                        None => 0,
                    },
                };
                self.copied(&Value::from(least))?
            }
            "boolean" => self.copied(&Value::Bool(false))?,
            "null" => self.copied(&Value::Null)?,
            _ => return None,
        })
    }
}

/// The bytes `value` prints as compact JSON, counting no escapes, or a
/// number past `most` once the count passes it, so a large value is never
/// read to its end.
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

/// A placeholder of the smallest input: the text it prints, such as
/// `local_<session>`, and the parts Board read it from, each without the
/// angle brackets: the description or the property's name before any cut
/// to 80 characters, and the fixed text the `pattern` starts with. A
/// credential scan reads each part alone, since a key followed by `>` or
/// `<`, or cut short, is one that a rule needing a quote, a space or a
/// line end after the key does not flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeholder {
    pub shown: String,
    pub parts: Vec<String>,
}

/// What a placeholder prints once a credential scan has changed one of
/// its parts.
pub const MASKED: &str = "<*>";

impl Placeholder {
    /// Calls `each` on each part, keeping what `each` leaves in it, and on
    /// its copy with each ASCII punctuation mark other than `_`, `-`, `+`,
    /// `/` and `=` written as a blank, and says whether `each` changed any. A part changed once keeps its
    /// changed text, so a later scan of it finds nothing more.
    pub fn texts(&mut self, each: &mut dyn FnMut(&mut String)) -> bool {
        let mut changed = false;
        for part in &mut self.parts {
            let read = part.clone();
            each(part);
            // A part whose key only that copy shows becomes `*`, so a
            // later scan of it finds nothing more.
            if crate::faults::spaced(&read, each) && *part == read {
                "*".clone_into(part);
            }
            changed |= *part != read;
        }
        changed
    }

    /// Replaces each string of `value` that is this placeholder with
    /// [`MASKED`].
    pub fn mask(&self, value: &mut Value) {
        match value {
            Value::String(text) if *text == self.shown => MASKED.clone_into(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.mask(item)),
            Value::Object(members) => members.values_mut().for_each(|member| self.mask(member)),
            _ => {}
        }
    }
}

/// The placeholder of a free string: what it holds, in angle brackets,
/// after the fixed text its `pattern` starts with, as in
/// `local_<session>`, cut to 80 characters, with the parts it was read
/// from.
fn placeholder(node: &Map<String, Value>, name: Option<&str>) -> Placeholder {
    let said = (node.get("description").and_then(Value::as_str))
        .map(read)
        .map(|description| description.split("\n\n").next().unwrap_or(description))
        .map(|description| description.split("; ").next().unwrap_or(description))
        .or_else(|| name.map(read))
        .unwrap_or("text");
    let whole = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = crate::faults::cut(&whole, MAX_PLACEHOLDER);
    let prefix = (node.get("pattern").and_then(Value::as_str))
        .and_then(|pattern| pattern.strip_prefix('^'))
        .map_or_else(String::new, |pattern| {
            // Past the refusal's budget the smallest input is dropped, so
            // no more of the pattern is read.
            pattern
                .chars()
                .take(MAX_PRINTED + 1)
                .take_while(|c| c.is_alphanumeric() || "/_-:".contains(*c))
                .collect::<String>()
        });
    let shown = format!("{prefix}<{said}>");
    let parts = std::iter::once(whole)
        .chain((!prefix.is_empty()).then_some(prefix))
        .collect();
    Placeholder { shown, parts }
}

/// What a placeholder reads of `text`: its first [`MAX_SAID`] characters,
/// without the last word when the limit cuts `text` after a space, so no
/// part of a word the limit cuts, such as a key, prints. Before that
/// limit a long run of spaces joins into one, so the cut can fall inside
/// a word that the placeholder's 80 characters would quote.
fn read(text: &str) -> &str {
    let read = prefix(text, MAX_SAID);
    if read.len() == text.len() {
        return read;
    }
    read.rfind(char::is_whitespace)
        .map_or(read, |end| &read[..end])
}

/// The first `most` characters of `text`, found without reading past them.
fn prefix(text: &str, most: usize) -> &str {
    match text.char_indices().nth(most) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

#[cfg(test)]
mod tests;
