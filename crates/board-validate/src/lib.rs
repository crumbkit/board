//! JSON Schema validation of records against schemas from the tree
//! (docs/architecture/records/typed-references.md). Schemas from a mounted
//! board are untrusted: patterns run on a linear-time engine and no `$ref`
//! is ever fetched.

mod faults;
mod minimal;
mod references;
mod refuse;
mod unexpected;

use board_model::{Code, Fields, RecordType, SchemaFault};
use jsonschema::{Draft, PatternOptions, ValidationError, Validator, error::ValidationErrorKind};
use serde_json::{Map, Value};
use std::sync::OnceLock;

pub use crate::faults::{Fault, Faults, MAX_FAULTS, MAX_REFUSAL, place};
pub use crate::references::Reference;
pub use crate::unexpected::Unexpected;

/// The only draft Board reads.
const DRAFT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

/// The format that marks a string as a reference to a logical path.
const REFERENCE_FORMAT: &str = "board-ref";

/// Refuses a schema that declares a draft other than 2020-12.
fn check_draft(document: &Value) -> Result<(), SchemaError> {
    match document.get("$schema") {
        Some(draft) if draft.as_str() != Some(DRAFT_2020_12) => Err(SchemaError::Draft {
            draft: draft.to_string(),
        }),
        _ => Ok(()),
    }
}

/// A compiled schema.
#[derive(Debug)]
pub struct Schema {
    document: Value,
    validator: OnceLock<Validator>,
    /// The smallest input, built on the first call of
    /// [`Schema::smallest`], which only a refusal makes.
    smallest: OnceLock<Option<Value>>,
}

impl Schema {
    /// Compiles a schema document. It must be JSON Schema 2020-12, its
    /// `x-board-type` values must be record types, and it may mark a
    /// reference only where references are searched.
    pub fn compile(document: Value) -> Result<Self, SchemaError> {
        check_draft(&document)?;
        references::check_types(&document)?;
        references::check_expansion(&document)?;
        references::check_hidden(&document)?;
        Self::build(document)
    }

    /// Compiles the schema of a document Board itself prints, such as a
    /// report. It must be JSON Schema 2020-12. The checks that keep a
    /// record schema searchable for references are skipped, since Board
    /// never searches such a document for references; one exceeds the
    /// expansion limit when it nests a definition in itself, as the failure
    /// document's `related` does. Use [`Schema::compile`] for any schema
    /// read from a board.
    pub fn compile_document(document: Value) -> Result<Self, SchemaError> {
        check_draft(&document)?;
        Self::build(document)
    }

    fn build(document: Value) -> Result<Self, SchemaError> {
        let validator = jsonschema::options()
            .with_draft(Draft::Draft202012)
            .with_pattern_options(PatternOptions::regex())
            .with_retriever(refuse::Refuse)
            .with_format(REFERENCE_FORMAT, |text: &str| {
                references::target(text).is_some()
            })
            .should_validate_formats(true)
            .build(&document)
            .map_err(|source| SchemaError::Compile {
                source: Box::new(source),
            })?;
        let schema = Self::later(document)?;
        schema.validator.get_or_init(|| validator);
        Ok(schema)
    }

    /// A schema built into Board, checked and compiled as [`Schema::compile`] does at first use.
    /// One that fails those checks panics then, so Board's tests compile every built-in schema.
    pub fn later(document: Value) -> Result<Self, SchemaError> {
        Ok(Self {
            document,
            validator: OnceLock::new(),
            smallest: OnceLock::new(),
        })
    }

    fn validator(&self) -> &Validator {
        let compiled = || Self::compile(self.document.clone()).expect("tests compile it");
        (self.validator).get_or_init(|| compiled().validator.into_inner().expect("compiled"))
    }

    /// The schema as written.
    pub fn document(&self) -> &Value {
        &self.document
    }

    /// Checks `record` against the schema. Of every failure, the one at the
    /// first instance location in sorted order is reported, so the report
    /// does not depend on the validator's order.
    pub fn validate(&self, record: &Value) -> Result<(), RecordError> {
        let first = self
            .validator()
            .iter_errors(record)
            .min_by_key(|error| error.instance_path().to_string());
        let Some(error) = first else {
            return Ok(());
        };
        let pointer = error.instance_path().to_string();
        match error.kind() {
            ValidationErrorKind::Format { format } if format == REFERENCE_FORMAT => {
                Err(RecordError::MalformedReference {
                    pointer,
                    value: error.instance().clone().into_owned(),
                })
            }
            _ => Err(RecordError::Invalid {
                pointer,
                source: Box::new(error.to_owned()),
                faults: None,
            }),
        }
    }

    /// Checks `record` as [`Schema::validate`] does, and when it fails,
    /// lists up to [`MAX_FAULTS`] of its faults in instance-location
    /// order, each with the sentence that says how to fix it, for a refusal
    /// of a record or an input the caller wrote. A malformed reference at
    /// the first location is its own refusal, as `validate` makes it. A
    /// record that passes costs no more than `validate`.
    pub fn listed(&self, record: &Value) -> Result<(), RecordError> {
        let Some((first, faults)) = self.faults(self.validator().iter_errors(record)) else {
            return Ok(());
        };
        let pointer = first.instance_path().to_string();
        if let ValidationErrorKind::Format { format } = first.kind()
            && format == REFERENCE_FORMAT
        {
            return Err(RecordError::MalformedReference {
                pointer,
                value: first.instance().clone().into_owned(),
            });
        }
        Err(RecordError::Invalid {
            pointer,
            source: Box::new(first.to_owned()),
            faults: Some(Box::new(faults)),
        })
    }

    /// How many failures `record` has, of which `validate` reports one.
    pub fn failures(&self, record: &Value) -> usize {
        self.validator().iter_errors(record).count()
    }

    /// The references `record` makes, in document order. Call it on a record
    /// that validates.
    pub fn references(&self, record: &Value) -> Vec<Reference> {
        references::collect(&self.document, record)
    }
}

/// A schema that cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    #[error("schema declares draft {draft}, but only JSON Schema 2020-12 is read")]
    Draft { draft: String },
    #[error("schema x-board-type {value} is not a record type or a list of them")]
    BoardType { value: String },
    #[error(
        "schema expands to more than {} subschemas at one record location, or makes a $ref that is not a JSON pointer inside it",
        references::MAX_EXPANSION
    )]
    TooComplex,
    #[error(
        "schema marks a board-ref under {keyword}, where references are never searched; \
         put it under properties, items, allOf or a $ref from one of them"
    )]
    HiddenReference { keyword: &'static str },
    #[error("schema does not compile: {source}")]
    Compile {
        #[source]
        source: Box<ValidationError<'static>>,
    },
}

impl SchemaError {
    pub fn code(&self) -> Code {
        match self {
            Self::Draft { .. }
            | Self::BoardType { .. }
            | Self::TooComplex
            | Self::HiddenReference { .. }
            | Self::Compile { .. } => Code::SchemaInvalid,
        }
    }
}

/// A record its schema refuses. The message is a predicate without a
/// subject: each caller names what failed, such as "the record for /a" or
/// "the input to capability due", and writes the message after it. It is
/// one line; [`RecordError::lines`] gives the lines text prints.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("{}", match faults {
        Some(faults) => faults.said(),
        None => format!("fails its schema at {}: {source}", place(pointer)),
    })]
    Invalid {
        /// The pointer of the first fault.
        pointer: String,
        /// The validator's error at the first fault.
        #[source]
        source: Box<ValidationError<'static>>,
        /// Every fault, when [`Schema::listed`] made the refusal.
        faults: Option<Box<Faults>>,
    },
    #[error("holds a reference at {pointer:?}: {value} is not a logical path")]
    MalformedReference { pointer: String, value: Value },
}

/// The most characters [`RecordError::reason`] gives.
const MAX_REASON: usize = 200;

impl RecordError {
    /// The message, when it fits in 200 characters. Otherwise the first
    /// shorter form that fits: the first fault whole, then the first fault
    /// with its value given only by type and size, then only its place,
    /// then only how many faults there are. A reason is never cut, so it
    /// never holds a value cut partway.
    pub fn reason(&self) -> String {
        let fits = |text: &String| text.chars().count() <= MAX_REASON;
        let whole = self.to_string();
        if fits(&whole) {
            return whole;
        }
        let shorter = match self {
            Self::Invalid {
                pointer,
                source,
                faults,
            } => {
                let (head, total) = match faults.as_deref() {
                    Some(faults) if faults.total > 1 => (
                        format!("fails its schema in {} places, first", faults.total),
                        faults.total,
                    ),
                    _ => ("fails its schema".to_owned(), 1),
                };
                let first = (faults.as_deref())
                    .and_then(|faults| faults.listed.first())
                    .map_or_else(|| format!("at {}: {source}", place(pointer)), Fault::line);
                let last = if total > 1 {
                    format!("fails its schema in {total} places")
                } else {
                    "fails its schema".to_owned()
                };
                vec![
                    format!("{head} {first}"),
                    format!("{head} at {}: {}", place(pointer), faults::brief(source)),
                    format!("{head} at {}", place(pointer)),
                    last,
                ]
            }
            Self::MalformedReference { pointer, .. } => vec![
                format!("holds a reference at {pointer:?} that is not a logical path"),
                "holds a reference that is not a logical path".to_owned(),
            ],
        };
        let last = shorter.last().cloned().unwrap_or_default();
        shorter.into_iter().find(fits).unwrap_or(last)
    }

    /// The refusal of a record or an input the caller wrote, which names
    /// the smallest input `schema`, the schema that refused it, admits
    /// after its faults when Board can build one. A refusal of a
    /// plugin's output never takes one: the output is the plugin's to fix.
    #[must_use]
    pub fn with_smallest(mut self, schema: &Schema) -> Self {
        if let Self::Invalid {
            faults: Some(faults),
            ..
        } = &mut self
        {
            faults.smallest = schema.smallest().cloned();
        }
        self
    }

    /// The refusal of a record put as `record_type`, as
    /// [`RecordError::with_smallest`] gives it, whose smallest input names
    /// `record_type` in `$type` when the schema leaves `$type` out, since
    /// a put refuses a record without one.
    #[must_use]
    pub fn with_smallest_record(self, schema: &Schema, record_type: &str) -> Self {
        let mut named = self.with_smallest(schema);
        if let Self::Invalid {
            faults: Some(faults),
            ..
        } = &mut named
            && let Some(Value::Object(smallest)) = &mut faults.smallest
            && !smallest.contains_key("$type")
        {
            let mut typed = Map::from_iter([("$type".to_owned(), Value::from(record_type))]);
            typed.append(smallest);
            *smallest = typed;
        }
        named
    }

    /// The message with `notes` after its faults and before the smallest
    /// input, each after "; ", as [`RecordError::lines_with`] gives them
    /// on one line.
    pub fn said_with(&self, notes: &[String]) -> String {
        match self {
            Self::Invalid {
                faults: Some(faults),
                ..
            } => faults.said_with(notes),
            _ => notes
                .iter()
                .fold(self.to_string(), |said, note| said + "; " + note),
        }
    }

    /// The first fault on one line, and how many more the record has.
    pub fn first(&self) -> (String, usize) {
        match self {
            Self::Invalid {
                faults: Some(faults),
                ..
            } => match faults.listed.first() {
                Some(first) => (
                    format!("fails its schema {}", first.line()),
                    faults.total - 1,
                ),
                None => (self.to_string(), 0),
            },
            _ => (self.to_string(), 0),
        }
    }

    /// The message as a first line and the lines that follow it, as text
    /// prints a refusal: each listed fault on a line of its own, then the
    /// smallest input, or the message alone.
    pub fn lines(&self) -> (String, Vec<String>) {
        self.lines_with(&[])
    }

    /// [`RecordError::lines`] with `notes`, each on a line of its own,
    /// after the faults and before the smallest input.
    pub fn lines_with(&self, notes: &[String]) -> (String, Vec<String>) {
        match self {
            Self::Invalid {
                faults: Some(faults),
                ..
            } => faults.lines_with(notes),
            _ => (self.to_string(), notes.to_vec()),
        }
    }

    pub fn code(&self) -> Code {
        match self {
            Self::Invalid { .. } => Code::RecordInvalid,
            Self::MalformedReference { .. } => Code::RefMalformed,
        }
    }

    /// The JSON pointer that failed first, and each fault listed.
    pub fn fields(&self) -> Fields {
        let (Self::Invalid { pointer, .. } | Self::MalformedReference { pointer, .. }) = self;
        let faults = match self {
            Self::Invalid {
                faults: Some(faults),
                ..
            } => (faults.listed.iter())
                .map(|fault| SchemaFault {
                    pointer: fault.pointer.clone(),
                    fix: fault.fix.clone(),
                })
                .collect(),
            _ => Vec::new(),
        };
        Fields {
            pointer: Some(pointer.clone()),
            faults,
            ..Fields::default()
        }
    }
}

/// The record types a reference accepts, from `x-board-type`; `None` when
/// the schema names none.
pub type Accepts = Option<Vec<RecordType>>;

#[cfg(test)]
mod tests;
