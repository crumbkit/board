//! Each place a record fails its schema, with the sentence that says how to
//! fix it, for a refusal that lists every fault at once
//! (docs/architecture/errors.md, Schema refusals).

use jsonschema::ValidationError;
use jsonschema::error::{TypeKind, ValidationErrorKind};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use board_model::controls_escaped as escaped;
use serde_json::Value;

use crate::minimal::{Placeholder, printed_len};
use crate::{REFERENCE_FORMAT, Schema};

/// The most faults a refusal lists.
pub const MAX_FAULTS: usize = 8;

/// The most characters a refusal's fault lines and smallest input take,
/// unless its first fault line alone is longer: Board drops lines to fit and
/// never cuts one.
pub const MAX_REFUSAL: usize = 1_500;

/// The most bytes of schema text a fault line quotes: a description, a
/// property name, a pattern, a `const` value, or the joined `enum` values
/// and property names it lists. Longer text is left out whole, never cut,
/// and its length is read without reading the text, so a fault costs a
/// bounded amount whatever the size of the schema.
const MAX_SCHEMA_TEXT: usize = MAX_REFUSAL;

/// The longest schema path, in bytes, at which a fault looks up the schema
/// around its keyword, for a description or property names. A longer path
/// passes through a property name past [`MAX_SCHEMA_TEXT`], and the fault
/// is said without what the lookup would add.
const MAX_SCHEMA_PATH: usize = 4 * MAX_SCHEMA_TEXT;

/// The most branches of a `oneOf` or `anyOf`, and the most property names
/// of each branch, that a fault reads to say how the branches differ.
const MAX_BRANCHES: usize = 32;
const MAX_BRANCH_NAMES: usize = 64;

/// The most entries of a `type` list a fault names.
const MAX_TYPES: usize = 8;

/// One place a record fails its schema: the JSON pointer of the value at
/// fault, and what to do about it. The pointer and `fix` hold the
/// record's and the schema's text as written, with no escape, so a
/// credential scan reads each value as the record holds it before any
/// escape can join it to the character before it. `shown` is the fix as a
/// refusal prints it: each property name it lists quoted and escaped as
/// [`place`] quotes the pointer, and every other text from the record or
/// the schema escaped by [`escaped`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub pointer: String,
    pub fix: String,
    pub shown: String,
    /// The fix without the property description it ends with, when it
    /// ends with one, which a fault whose description holds a credential
    /// prints in its place, so it still names the property and the type.
    undescribed: Option<Said>,
}

impl Fault {
    /// The line a refusal prints for the fault, such as
    /// `at "/status": "doing" is not allowed; use one of "open", "done"`.
    pub fn line(&self) -> String {
        format!("at {}: {}", place(&self.pointer), self.shown)
    }

    /// [`Fault::line`] without the property description the fix ends
    /// with, for a reason no credential scan reads, such as the one the
    /// index keeps for `board check`.
    pub fn undescribed_line(&self) -> String {
        let shown = (self.undescribed.as_ref()).map_or(&self.shown, |said| &said.shown);
        format!("at {}: {}", place(&self.pointer), shown)
    }
}

/// A fault's sentence, or a part of one, twice: as the record and the
/// schema hold its text, which the credential scan reads, and as a
/// refusal prints it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Said {
    raw: String,
    shown: String,
}

impl Said {
    /// Text from the record, the schema or Board, escaped for printing.
    fn text(text: &str) -> Self {
        Self {
            raw: text.to_owned(),
            shown: escaped(text),
        }
    }

    /// A property name, quoted and escaped as [`place`] prints a pointer,
    /// and read by the scan as written, in backticks when `ticked`.
    fn name(name: &str, ticked: bool) -> Self {
        Self {
            raw: if ticked {
                format!("`{name}`")
            } else {
                name.to_owned()
            },
            shown: format!("{name:?}"),
        }
    }
}

impl std::ops::Add<Said> for Said {
    type Output = Said;

    fn add(mut self, more: Said) -> Said {
        self.raw.push_str(&more.raw);
        self.shown.push_str(&more.shown);
        self
    }
}

impl std::ops::Add<&str> for Said {
    type Output = Said;

    fn add(self, more: &str) -> Said {
        self + Said::text(more)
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
    /// Each placeholder of the smallest input, whose parts the credential
    /// scan reads without the angle brackets.
    pub placeholders: Vec<Placeholder>,
    /// Whether a credential scan has read the faults and the refusal that
    /// prints them, so a caller that sees the refusal again need not.
    pub scanned: bool,
}

impl Faults {
    /// What a refusal prints after its subject, as a first line and the
    /// lines after it: the one fault on the first line, or a count on the
    /// first line and each fault on its own line, then `and <n> more` for
    /// the faults not listed, then the smallest input, in at most
    /// [`MAX_REFUSAL`] characters. When they would not fit, the smallest
    /// input goes first and then whole fault lines from the end, counted
    /// in `and <n> more`. No line is ever cut, so a value a fault quotes
    /// is printed whole or not at all, and the credential scan that runs
    /// over the printed refusal sees each value whole. The first fault is
    /// always printed, even when its line alone is longer than the budget.
    /// Each line is escaped, so none holds a line break or a format
    /// character.
    pub fn lines(&self) -> (String, Vec<String>) {
        let smallest = (self.smallest.as_ref())
            .map(|value| format!("smallest input: {}", escaped(&value.to_string())));
        let length = |head: &str, lines: &[String]| {
            head.chars().count()
                + (lines.iter())
                    .map(|line| 3 + line.chars().count())
                    .sum::<usize>()
        };
        if let [one] = self.listed.as_slice()
            && self.total == 1
        {
            let head = format!("fails its schema {}", one.line());
            let lines: Vec<String> = smallest.into_iter().collect();
            return if length(&head, &lines) <= MAX_REFUSAL {
                (head, lines)
            } else {
                (head, Vec::new())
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
        let mut whole = with(listed.len());
        whole.extend(smallest);
        if length(&head, &whole) <= MAX_REFUSAL {
            return (head, whole);
        }
        let mut kept = listed.len();
        loop {
            let lines = with(kept);
            if kept <= 1 || length(&head, &lines) <= MAX_REFUSAL {
                return (head, lines);
            }
            kept -= 1;
        }
    }

    /// [`Faults::lines`] on one line: the first line, then each line after
    /// it after `; `, as a JSON failure's message and a refused line of a
    /// batch print it.
    pub fn said(&self) -> String {
        let (head, lines) = self.lines();
        match lines.split_first() {
            None => head,
            Some((first, rest)) if head.ends_with(':') => {
                let mut said = format!("{head} {first}");
                for line in rest {
                    said.push_str("; ");
                    said.push_str(line);
                }
                said
            }
            Some(_) => {
                let mut said = head;
                for line in &lines {
                    said.push_str("; ");
                    said.push_str(line);
                }
                said
            }
        }
    }

    /// Calls `each` on the record's text in each listed fault, as it is
    /// written, with no escape: the line `at <pointer>: <fix>`, so a rule
    /// that needs a property's name before its value, such as
    /// generic-api-key after `api_key`, sees it, then the pointer alone.
    /// When `each` changed the line, the fault's fix prints as `*` whole,
    /// since a change gitleaks cannot place, such as a key it decodes from
    /// `\u` escapes, may leave the key in the line beside the `*`. A fix
    /// that ends with a property's description is read a second time
    /// without it, after the line and before the pointer, and when `each`
    /// changed the line but not that one, the fault prints its fix without
    /// the description in place of `*`, so it still names the property
    /// and the type. A credential scan calls it before anything prints the
    /// faults. Then
    /// it calls `each` on each part of each placeholder of the smallest
    /// input, without its angle brackets and before any cut, and when
    /// `each` changed a part, the placeholder prints as `<*>` and the part
    /// keeps its changed text, so a later scan finds nothing more in it.
    /// A pointer, and a property name of the smallest input, whose key
    /// only the copy with blanks for punctuation shows prints as `*`.
    pub fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        for fault in &mut self.listed {
            let written = format!("at {}: {}", fault.pointer, fault.fix);
            let changed = changes(&written, each);
            let undescribed = (fault.undescribed.as_ref())
                .map(|said| !changes(&format!("at {}: {}", fault.pointer, said.raw), each));
            let pointer = fault.pointer.clone();
            each(&mut fault.pointer);
            // A pointer whose key only the copy with blanks for punctuation
            // shows becomes `*`, so a later scan finds nothing more in it.
            if spaced(&pointer, each) && fault.pointer == pointer {
                REDACTED.clone_into(&mut fault.pointer);
            }
            if !changed {
                continue;
            }
            if let (Some(said), Some(true)) = (fault.undescribed.take(), undescribed) {
                (fault.fix, fault.shown) = (said.raw, said.shown);
            } else {
                REDACTED.clone_into(&mut fault.fix);
                REDACTED.clone_into(&mut fault.shown);
            }
        }
        let Self {
            placeholders,
            smallest,
            ..
        } = self;
        for placeholder in placeholders.iter_mut() {
            if placeholder.texts(each)
                && let Some(smallest) = smallest
            {
                placeholder.mask(smallest);
            }
        }
        if let Some(smallest) = smallest {
            names(smallest, each);
        }
    }
}

/// Renames to `*` each property name of `value` whose key only the copy
/// with blanks for punctuation shows; the printed refusal's own scan finds
/// a key the name holds as written.
fn names(value: &mut Value, each: &mut dyn FnMut(&mut String)) {
    match value {
        Value::Object(members) => {
            let keys: Vec<String> = members.keys().cloned().collect();
            for key in keys {
                let flagged = spaced(&key, each);
                if let Some(mut member) = members.remove(&key) {
                    names(&mut member, each);
                    members.insert(if flagged { REDACTED.to_owned() } else { key }, member);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| names(item, each)),
        _ => {}
    }
}

/// What a fault whose line the credential scan changed prints as its fix.
const REDACTED: &str = "*";

/// Whether `each` changes `text`, or the copy of it that [`spaced`]
/// reads. It calls `each` the same number of times whatever `each` does,
/// so a scan that collects the texts and then gives each its masked text
/// meets them in the same order.
fn changes(text: &str, each: &mut dyn FnMut(&mut String)) -> bool {
    let mut read = text.to_owned();
    each(&mut read);
    let changed = read != text;
    spaced(text, each) || changed
}

/// Whether `each` changes the copy of `text` with each ASCII punctuation
/// mark other than `_`, `-`, `+`, `/` and `=` written as a blank; `false`
/// with no call when `text` holds none. A gitleaks rule that needs a
/// blank, a quote or a line end after a key, such as the one for Stripe
/// keys, reports none in a description that says `such as sk_live_….`,
/// and reports the key in the copy.
pub(crate) fn spaced(text: &str, each: &mut dyn FnMut(&mut String)) -> bool {
    let blank = |c: char| c.is_ascii_punctuation() && !"_-+/=".contains(c);
    if !text.contains(blank) {
        return false;
    }
    let spaced = text.replace(blank, " ");
    let mut read = spaced.clone();
    each(&mut read);
    read != spaced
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

/// How a refusal names the place at `pointer`: `its root`, or the pointer
/// quoted and escaped as Rust's debug format writes it, as Board 0.2.0
/// printed it. The quote keeps a key in a property name from ending
/// before a bare `:`, where gitleaks rules such as generic-api-key do not
/// match it, and keeps a name that reads like a fault line, such as
/// `title: 42 is a number`, from passing as one.
pub fn place(pointer: &str) -> Cow<'_, str> {
    if pointer.is_empty() {
        Cow::Borrowed("its root")
    } else {
        Cow::Owned(format!("{pointer:?}"))
    }
}

impl Schema {
    /// The faults of `errors`, every failure of a record, and the first
    /// error in pointer order; `None` when there is none. The faults are
    /// the first [`MAX_FAULTS`] in pointer order, with how many there are
    /// in all and the smallest input the schema admits. A fault past the
    /// first whose pointer is longer than [`MAX_SCHEMA_TEXT`] bytes is
    /// counted and not listed, so a long key under many faults is printed
    /// once.
    ///
    /// Errors are read one at a time and only the first [`MAX_FAULTS`] in
    /// pointer order are kept, as the validator gives them, which borrow
    /// the record. Two errors are one fault when they share a pointer, a
    /// keyword and what the keyword names, such as the missing property,
    /// so a value that many subschemas refuse alike is counted once. The
    /// sentences are written once the errors are read, for the faults
    /// kept, and a sentence quotes no value past [`MAX_SCHEMA_TEXT`]
    /// bytes, so the cost of the refusal is bounded by the faults it
    /// lists, whatever the number of errors, their order or the size of
    /// the value.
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
            .map(|(_, (pointer, error))| {
                let (Said { raw, shown }, undescribed) = self.fix(error, pointer);
                Fault {
                    pointer: pointer.clone(),
                    fix: raw,
                    shown,
                    undescribed,
                }
            })
            .collect();
        let (_, first) = kept.swap_remove(0);
        Some((
            first,
            Faults {
                listed,
                total: seen.len(),
                smallest: self.smallest().cloned(),
                placeholders: self.smallest_placeholders().to_vec(),
                scanned: false,
            },
        ))
    }

    /// What to do about `error`, by its kind, with the record's and the
    /// schema's text as written and as a refusal prints it, and the same
    /// without the property description it ends with, when it ends with
    /// one.
    fn fix(&self, error: &ValidationError<'_>, pointer: &str) -> (Said, Option<Said>) {
        // A path past the cap is looked up nowhere, so a fault never reads
        // a long property name more than once.
        let keyword =
            Some(error.schema_path().as_str()).filter(|path| path.len() <= MAX_SCHEMA_PATH);
        let value: &Value = error.instance();
        let instance = shown(value);
        let text = |text: String| Said::text(&text);
        let fix = match error.kind() {
            ValidationErrorKind::AdditionalProperties { unexpected }
            | ValidationErrorKind::UnevaluatedProperties { unexpected } => {
                self.unexpected_fix(keyword, pointer, unexpected)
            }
            ValidationErrorKind::Required { property } => {
                return self.required_fix(keyword, property);
            }
            ValidationErrorKind::Enum { options } => {
                let options = options.as_array().map_or(&[][..], Vec::as_slice);
                match listing(options.iter(), options.len(), |option, left| {
                    value_within(option, left).map(|value| Said::text(&value))
                }) {
                    Some(listed) => {
                        text(format!("{instance} is not allowed; use one of ")) + listed
                    }
                    None => text(format!(
                        "{instance} is not allowed; use one of the {} values its schema lists, \
                         which are too long to print",
                        options.len()
                    )),
                }
            }
            ValidationErrorKind::Constant { expected_value } => {
                match value_within(expected_value, MAX_SCHEMA_TEXT) {
                    Some(fixed) => text(format!("{instance} is not allowed; use {fixed}")),
                    None => text(format!(
                        "{instance} is not allowed; use the value its schema fixes, \
                         which is longer than {MAX_SCHEMA_TEXT} bytes"
                    )),
                }
            }
            ValidationErrorKind::Type { kind } => return self.type_fix(keyword, value, kind),
            ValidationErrorKind::Format { format } if format == REFERENCE_FORMAT => text(format!(
                "{instance} is not a logical path; give one that starts with /"
            )),
            ValidationErrorKind::OneOfNotValid { .. } | ValidationErrorKind::AnyOf { .. } => {
                let none = Said::text("matches none of the forms its schema allows");
                match self.telling(keyword) {
                    Some(telling) => none + "; they differ in " + telling,
                    None => none,
                }
            }
            ValidationErrorKind::OneOfMultipleValid { .. } => {
                let many = Said::text("matches more than one form its schema allows");
                match self.telling(keyword) {
                    Some(telling) => many + "; set " + telling + " to choose one",
                    None => many,
                }
            }
            kind if quoted_len(kind) > MAX_SCHEMA_TEXT => text(format!(
                "{instance} fails its schema's `{}`, which is longer than {MAX_SCHEMA_TEXT} bytes",
                kind.keyword()
            )),
            // The validator's own message quotes the value whole.
            kind if printed_len(value, MAX_SCHEMA_TEXT) > MAX_SCHEMA_TEXT => text(format!(
                "{instance} fails its schema's `{}`",
                kind.keyword()
            )),
            _ => text(error.to_string()),
        };
        (fix, None)
    }

    /// What to do about the properties `unexpected` of the object at
    /// `pointer` that the schema at `keyword` does not name. Only the
    /// object at the root is named by a type, and only by the type its
    /// schema fixes with a `const` on `$type`, since that schema is the one
    /// that refused it. The `$type` the record or input holds names no
    /// type: an input's schema may fix none, and a nested object is checked
    /// by a property's schema, whatever its own `$type` says.
    fn unexpected_fix(&self, keyword: Option<&str>, pointer: &str, unexpected: &[String]) -> Said {
        let (named, all) =
            keyword.map_or_else(|| (Vec::new(), 0), |keyword| self.named_within(keyword));
        let record_type = (self.document.pointer("/properties/$type/const"))
            .and_then(Value::as_str)
            .filter(|record_type| pointer.is_empty() && record_type.len() <= MAX_SCHEMA_TEXT);
        let takes = match record_type {
            Some(record_type) => Said::text(record_type) + " takes ",
            None => Said::text("it takes "),
        };
        let dropped = listing(unexpected.iter(), unexpected.len(), |name, left| {
            (name.len() + 2 <= left).then(|| Said::name(name, true))
        })
        .unwrap_or_else(|| match unexpected.len() {
            1 => Said::text("the property it does not name, whose name is too long to print"),
            many => Said::text(&format!(
                "the {many} properties it does not name, whose names are too long to print"
            )),
        });
        let drop = Said::text("drop ") + dropped;
        if all == 0 {
            return drop + "; it takes no other property";
        }
        let listed = listing(named.into_iter(), all, |name, left| {
            (name.len() + 2 <= left).then(|| Said::name(name, false))
        });
        match listed {
            Some(listed) => drop + "; " + takes + listed,
            None => drop + "; " + takes + "only properties whose names are too long to list",
        }
    }

    /// What to do about the missing required `property`, with its
    /// description from the schema at `keyword`, and the same without it.
    fn required_fix(&self, keyword: Option<&str>, property: &Value) -> (Said, Option<Said>) {
        let Some(name) = property
            .as_str()
            .filter(|name| name.len() <= MAX_SCHEMA_TEXT)
        else {
            let long = format!(
                "add the property its schema requires, whose name is longer than {MAX_SCHEMA_TEXT} bytes"
            );
            return (Said::text(&long), None);
        };
        let description = (keyword.and_then(|keyword| self.at(keyword)))
            .and_then(|parent| parent.get("properties")?.get(name))
            .and_then(described);
        with_description(Said::text("add ") + Said::name(name, true), description)
    }

    /// What to do about `instance`, which is not of `kind`, with the
    /// description of the schema at `keyword`, and the same without it.
    fn type_fix(
        &self,
        keyword: Option<&str>,
        instance: &Value,
        kind: &TypeKind,
    ) -> (Said, Option<Said>) {
        let wanted = match kind {
            TypeKind::Single(one) => article(&one.to_string()),
            TypeKind::Multiple(_) => {
                let names = (keyword.and_then(|keyword| self.document.pointer(keyword)))
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .take(MAX_TYPES)
                    .filter_map(Value::as_str)
                    .filter(|name| name.len() <= MAX_SCHEMA_TEXT)
                    .map(article);
                names.collect::<Vec<_>>().join(" or ")
            }
        };
        let fix = if printed_len(instance, MAX_SCHEMA_TEXT) > MAX_SCHEMA_TEXT {
            format!("it is {}; give {wanted}", sized(instance))
        } else {
            format!(
                "{instance} is {}; give {wanted}",
                article(kind_of(instance))
            )
        };
        let description = (keyword.and_then(|keyword| self.at(keyword))).and_then(described);
        with_description(Said::text(&fix), description)
    }

    /// The schema object that holds the keyword at `keyword`, a pointer
    /// into the document with no `$ref` followed.
    fn at(&self, keyword: &str) -> Option<&Value> {
        let parent = keyword.rsplit_once('/').map_or("", |(parent, _)| parent);
        self.document.pointer(parent)
    }

    /// The properties that tell apart the branches of the `oneOf` or
    /// `anyOf` at `keyword`: each that a branch fixes with a `const`, and
    /// each that some branch requires and another does not, in sorted order
    /// and backticks, as [`listing`] joins them; `None` when there is none.
    /// It reads at most [`MAX_BRANCHES`] branches and [`MAX_BRANCH_NAMES`]
    /// property names of each, and skips a name longer than
    /// [`MAX_SCHEMA_TEXT`].
    fn telling(&self, keyword: Option<&str>) -> Option<Said> {
        let branches =
            (keyword.and_then(|keyword| self.document.pointer(keyword))).and_then(Value::as_array);
        let short = |name: &&str| name.len() <= MAX_SCHEMA_TEXT;
        let mut telling: BTreeSet<&str> = BTreeSet::new();
        let mut sets: Vec<BTreeSet<&str>> = Vec::new();
        for branch in branches.into_iter().flatten().take(MAX_BRANCHES) {
            let branch = self.followed(branch);
            let properties = branch.get("properties").and_then(Value::as_object);
            for (name, property) in properties.into_iter().flatten().take(MAX_BRANCH_NAMES) {
                if property.get("const").is_some() && short(&name.as_str()) {
                    telling.insert(name);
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
        for name in sets.iter().flatten() {
            if !sets.iter().all(|set| set.contains(name)) {
                telling.insert(name);
            }
        }
        listing(telling.iter(), telling.len(), |name, left| {
            (name.len() + 2 <= left).then(|| Said::name(name, true))
        })
    }

    /// `schema`, or the schema its local `$ref` names when it is only one
    /// and no longer than [`MAX_SCHEMA_PATH`].
    pub(crate) fn followed<'s>(&'s self, schema: &'s Value) -> &'s Value {
        let target = (schema.get("$ref").and_then(Value::as_str))
            .filter(|reference| reference.len() <= MAX_SCHEMA_PATH);
        let target = target.and_then(|reference| reference.strip_prefix('#'));
        target
            .and_then(|pointer| self.document.pointer(pointer))
            .unwrap_or(schema)
    }
}

/// `fix` followed by `: <description>` when there is a description, with
/// `fix` alone as the fault prints it when the description holds a
/// credential.
fn with_description(fix: Said, description: Option<String>) -> (Said, Option<Said>) {
    match description {
        Some(description) => (fix.clone() + ": " + &*description, Some(fix)),
        None => (fix, None),
    }
}

/// A property schema's description, when it is no longer than
/// [`MAX_SCHEMA_TEXT`].
fn described(schema: &Value) -> Option<String> {
    let description = schema.get("description")?.as_str()?;
    (description.len() <= MAX_SCHEMA_TEXT).then(|| description.to_owned())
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

/// The most items a listing reads, listed or not.
const MAX_LISTING: usize = 64;

/// The first of `items` that fit, joined with commas, then `and <n> more`
/// for the rest of the `all` there are; `None` when none fits. `say`
/// writes an item when it fits in the bytes left of [`MAX_SCHEMA_TEXT`],
/// measuring it before it writes it, and `None` when it does not. An item
/// that does not fit is skipped, and the listing reads at most
/// [`MAX_LISTING`] items.
fn listing<T>(
    items: impl Iterator<Item = T>,
    all: usize,
    say: impl Fn(T, usize) -> Option<Said>,
) -> Option<Said> {
    let mut listed: Option<Said> = None;
    let (mut count, mut left) = (0, MAX_SCHEMA_TEXT);
    for item in items.take(MAX_LISTING) {
        if let Some(said) = say(item, left.saturating_sub(2)) {
            left = left.saturating_sub(said.raw.len() + 2);
            count += 1;
            listed = Some(match listed {
                Some(before) => before + ", " + said,
                None => said,
            });
        }
    }
    let mut listed = listed?;
    if count < all {
        listed = listed + &*format!(" and {} more", all - count);
    }
    Some(listed)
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

/// What makes two errors at `pointer` one fault: the keyword, and what it
/// names that its sentence depends on, read only up to
/// [`MAX_SCHEMA_TEXT`] bytes of a name.
fn identity(pointer: &str, kind: &ValidationErrorKind) -> u64 {
    let mut hasher = DefaultHasher::new();
    pointer.hash(&mut hasher);
    kind.keyword().hash(&mut hasher);
    let name = |name: &str, hasher: &mut DefaultHasher| {
        if name.len() <= MAX_SCHEMA_TEXT {
            name.hash(hasher);
        } else {
            name.len().hash(hasher);
        }
    };
    match kind {
        ValidationErrorKind::Required { property } => {
            name(property.as_str().unwrap_or_default(), &mut hasher);
        }
        ValidationErrorKind::AdditionalProperties { unexpected }
        | ValidationErrorKind::UnevaluatedProperties { unexpected } => {
            unexpected.len().hash(&mut hasher);
            for each in unexpected.iter().take(MAX_LISTING) {
                name(each, &mut hasher);
            }
        }
        ValidationErrorKind::Type { kind } => format!("{kind:?}").hash(&mut hasher),
        ValidationErrorKind::Format { format } => name(format, &mut hasher),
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
