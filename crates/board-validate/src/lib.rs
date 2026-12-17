//! JSON Schema validation of records against schemas from the tree
//! (docs/architecture/records/typed-references.md). Schemas from a mounted
//! board are untrusted: patterns run on a linear-time engine and no `$ref`
//! is ever fetched.

mod faults;
mod minimal;
mod references;
mod unexpected;

use std::sync::OnceLock;

use board_model::{Code, DISPLAY_NAME, Fields, RecordType, SchemaFault};
use jsonschema::{
    Draft, PatternOptions, Retrieve, Uri, ValidationError, Validator, error::ValidationErrorKind,
};
use serde_json::Value;

pub use crate::faults::{Fault, Faults, MAX_FAULTS, MAX_REFUSAL, place};
pub use crate::minimal::{MASKED, Placeholder};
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
    validator: Validator,
    /// The smallest input the schema admits, built on the first refusal,
    /// and each of its placeholders whose text was cut.
    smallest: OnceLock<(Option<Value>, Vec<minimal::Placeholder>)>,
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
            .with_retriever(Refuse)
            .with_format(REFERENCE_FORMAT, |text: &str| {
                references::target(text).is_some()
            })
            .should_validate_formats(true)
            .build(&document)
            .map_err(|source| SchemaError::Compile {
                source: Box::new(source),
            })?;
        Ok(Self {
            document,
            validator,
            smallest: OnceLock::new(),
        })
    }

    /// The schema as written.
    pub fn document(&self) -> &Value {
        &self.document
    }

    /// Checks `record` against the schema. A refusal lists every failure,
    /// up to [`MAX_FAULTS`] in instance-location order, so the report does
    /// not depend on the validator's order, with the smallest input the
    /// schema admits. A malformed reference at the first location is its
    /// own refusal. A record that passes costs no more than the check.
    pub fn validate(&self, record: &Value) -> Result<(), RecordError> {
        let Some((first, faults)) = self.faults(self.validator.iter_errors(record)) else {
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
            faults: Box::new(faults),
        })
    }

    /// How many failures `record` has, of which `validate` lists up to
    /// [`MAX_FAULTS`].
    pub fn failures(&self, record: &Value) -> usize {
        self.validator.iter_errors(record).count()
    }

    /// The references `record` makes, in document order. Call it on a record
    /// that validates.
    pub fn references(&self, record: &Value) -> Vec<Reference> {
        references::collect(&self.document, record)
    }
}

/// Refuses every `$ref` that is not inside the schema itself.
struct Refuse;

impl Retrieve for Refuse {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err(format!("{uri} is outside the schema, and {DISPLAY_NAME} fetches nothing").into())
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
/// one line; [`RecordError::lines`] gives an `Invalid` refusal as the
/// lines text prints.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("{}", faults.said())]
    Invalid {
        /// The pointer of the first fault.
        pointer: String,
        /// The validator's error at the first fault.
        #[source]
        source: Box<ValidationError<'static>>,
        faults: Box<Faults>,
    },
    #[error("holds a reference at {pointer:?}: {value} is not a logical path")]
    MalformedReference { pointer: String, value: Value },
}

/// The most characters [`RecordError::reason`] gives.
const MAX_REASON: usize = 200;

impl RecordError {
    /// The first fault on one line, cut to 200 characters, as the index
    /// records why a record is degraded. No credential scan reads it, so
    /// it names a property without the description a refusal adds.
    pub fn reason(&self) -> String {
        let first = match self {
            Self::Invalid { faults, .. } => (faults.listed.first())
                .map(|first| format!("fails its schema {}", first.undescribed_line())),
            Self::MalformedReference { .. } => None,
        };
        faults::cut(&first.unwrap_or_else(|| self.first().0), MAX_REASON)
    }

    /// The first fault on one line, whole, and how many more the record
    /// has: one fewer than the count [`RecordError::lines`] starts with,
    /// whether or not that refusal lists them all.
    pub fn first(&self) -> (String, usize) {
        match self {
            Self::Invalid { faults, .. } => match faults.listed.first() {
                Some(first) => (
                    format!("fails its schema {}", first.line()),
                    faults.total - 1,
                ),
                None => (self.to_string(), 0),
            },
            Self::MalformedReference { .. } => (self.to_string(), 0),
        }
    }

    /// The message as a first line and the lines that follow it, each
    /// escaped, as a refusal prints them in text: for `Invalid`, each fault
    /// and the smallest input on lines of their own, and for a malformed
    /// reference, the message alone.
    pub fn lines(&self) -> (String, Vec<String>) {
        match self {
            Self::Invalid { faults, .. } => faults.lines(),
            Self::MalformedReference { .. } => (self.to_string(), Vec::new()),
        }
    }

    /// Calls `each` on the record's text in each fault this refusal lists,
    /// as it is written, with no escape, as [`Faults::texts`] does, then
    /// keeps the first fault's pointer as the first listed fault's. A
    /// credential scan calls it before anything prints the refusal, so no
    /// escape can join a credential to the character before it.
    pub fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        if let Self::Invalid {
            pointer, faults, ..
        } = self
        {
            faults.texts(each);
            if let Some(first) = faults.listed.first() {
                pointer.clone_from(&first.pointer);
            }
        }
    }

    /// Whether a credential scan has read this refusal whole, its faults
    /// as the record holds them and then the text that prints them.
    pub fn scanned(&self) -> bool {
        matches!(self, Self::Invalid { faults, .. } if faults.scanned)
    }

    /// Records that a credential scan has read this refusal whole.
    pub fn mark_scanned(&mut self) {
        if let Self::Invalid { faults, .. } = self {
            faults.scanned = true;
        }
    }

    /// The same refusal without the smallest input, for a value that the
    /// caller did not write, such as a plugin's output.
    #[must_use]
    pub fn without_smallest(mut self) -> Self {
        if let Self::Invalid { faults, .. } = &mut self {
            faults.smallest = None;
            faults.placeholders.clear();
        }
        self
    }

    pub fn code(&self) -> Code {
        match self {
            Self::Invalid { .. } => Code::RecordInvalid,
            Self::MalformedReference { .. } => Code::RefMalformed,
        }
    }

    /// The JSON pointer of the first fault, and each fault listed, its fix
    /// escaped as the message escapes it, so a control or format character
    /// from the record or the schema prints in neither.
    pub fn fields(&self) -> Fields {
        let (Self::Invalid { pointer, .. } | Self::MalformedReference { pointer, .. }) = self;
        let faults = match self {
            Self::Invalid { faults, .. } => (faults.listed.iter())
                .map(|fault| SchemaFault {
                    pointer: fault.pointer.clone(),
                    fix: fault.shown.clone(),
                })
                .collect(),
            Self::MalformedReference { .. } => Vec::new(),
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
