//! What a blob's bytes say about it, and what a record's schema says about
//! the record, decided once for the index and for `put`
//! (docs/architecture.md, Records).

use board_model::{
    ATTACHMENT_TYPE, Attachment, CONFLICT_TYPE, Classified, Code, Conflict, Content, FOREIGN_TYPE,
    Fields, ForeignRecord, MANIFEST_TYPE, REPOSITORY_TYPE, Reading, RecordType, RepositoryError,
    RepositoryRecord, is_config_type,
};
use board_plugin::{Manifest, ManifestError};
use board_tree::Refused;
use board_validate::{RecordError, Reference, Schema, SchemaError};
use serde_json::Value;

use crate::board::Config;

/// Why a blob or a record cannot be used, whatever else is in the tree.
#[derive(Debug, thiserror::Error)]
pub enum Fault {
    #[error("{0}")]
    Code(Code),
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error(transparent)]
    Schema(#[from] SchemaError),
    #[error(transparent)]
    Record(#[from] RecordError),
    /// A repository record whose fields or `remote` are not as its type
    /// says, with the value that would be.
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    /// A record of another of Board's own types that does not read as that
    /// type, with what its reader says, each control and format character
    /// of it escaped ([`board_model::controls_escaped`]), so every copy of
    /// it, the index's included, is one line that a credential scan of
    /// the printed text reads as it reads any other refusal.
    #[error("{reader}")]
    Own {
        record_type: RecordType,
        reader: String,
    },
    /// A record of a user's type with no usable schema at its schema path.
    #[error("{}", match found {
        SchemaFound::Missing => format!("no schema for {record_type} at {}", record_type.schema_path()),
        SchemaFound::Unreadable => format!("its schema at {} could not be read", record_type.schema_path()),
        SchemaFound::Unusable => format!("its schema at {} does not compile", record_type.schema_path()),
        SchemaFound::Symlink(refused) => format!("its schema at {} is {refused}", record_type.schema_path()),
    })]
    NoSchema {
        record_type: RecordType,
        found: SchemaFound,
    },
}

impl Fault {
    pub fn code(&self) -> Code {
        match self {
            Self::Code(code) => *code,
            Self::Manifest(error) => error.code(),
            Self::Schema(error) => error.code(),
            Self::Record(error) => error.code(),
            Self::Repository(error) => error.code(),
            Self::Own { .. } => Code::RecordInvalid,
            Self::NoSchema { found, .. } => match found {
                SchemaFound::Missing => Code::RecordUnknownType,
                SchemaFound::Unreadable => Code::RepoUnreadable,
                SchemaFound::Unusable => Code::SchemaInvalid,
                SchemaFound::Symlink(refused) => refused.code,
            },
        }
    }

    /// The pointer a schema refused, or the type and schema file of a
    /// record with no usable schema, and `/$type` when that schema does not
    /// compile, or the type alone of a record of Board's own type.
    pub fn fields(&self) -> Fields {
        match self {
            Self::Record(error) => error.fields(),
            Self::NoSchema { record_type, found } => Fields {
                pointer: (*found == SchemaFound::Unusable).then(|| "/$type".to_owned()),
                schema: Some(record_type.schema_path()),
                target: match found {
                    SchemaFound::Symlink(refused) => Some(refused.target.clone()),
                    _ => None,
                },
                record_type: Some(record_type.clone()),
                ..Fields::default()
            },
            Self::Repository(_) => Fields {
                record_type: REPOSITORY_TYPE.parse().ok(),
                ..Fields::default()
            },
            Self::Own { record_type, .. } => Fields {
                record_type: Some(record_type.clone()),
                ..Fields::default()
            },
            Self::Code(_) | Self::Manifest(_) | Self::Schema(_) => Fields::default(),
        }
    }

    /// Why a blob with `bytes`, read in `reading`, fails, when Board can say
    /// more than the code:
    /// the parser's message, which this parses `bytes` again for, that a
    /// schema is in the reserved namespace, the only schema `judge` refuses
    /// by its code, or the fault's own.
    pub(crate) fn reason(&self, reading: &Reading, bytes: Option<&[u8]>) -> Option<String> {
        match self {
            Self::Code(Code::SchemaInvalid) => Some(
                "is in the namespace Board reserves, board, so a board cannot define a schema in it"
                    .to_owned(),
            ),
            Self::Code(_) => Some(format!("is invalid: {}", reading.parse_error(bytes?)?.1)),
            fault => Some(format!("is invalid: {fault}")),
        }
    }
}

/// What is at a record type's schema path when it is not a usable schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SchemaFound {
    Missing,
    /// A file that could not be read, or that changed while it was read.
    Unreadable,
    /// A file that is not a schema that compiles.
    Unusable,
    /// A symlink that leads to no file.
    Symlink(Refused),
}

/// Judges a classified blob by its bytes alone: its classification's code,
/// else a schema must compile, and Board's configuration and plugin
/// manifests must read as their Rust types. Returns a schema compiled.
pub(crate) fn judge(classified: &Classified) -> Result<Option<Schema>, Fault> {
    if let Some(code) = classified.code {
        return Err(Fault::Code(code));
    }
    let own = |record_type: &RecordType, reader: String| Fault::Own {
        record_type: record_type.clone(),
        reader: board_model::controls_escaped(&reader),
    };
    match &classified.content {
        Content::Schema { value } => Ok(Some(Schema::compile(value.clone())?)),
        Content::Record {
            record_type, value, ..
        } if is_config_type(record_type.as_str()) => Config::from_value(value)
            .map(|_| None)
            .ok_or(Fault::Code(Code::ConfigInvalid)),
        Content::Record {
            record_type, value, ..
        } if record_type.as_str() == MANIFEST_TYPE => {
            Manifest::from_value(value.clone())?;
            Ok(None)
        }
        Content::Record {
            record_type, value, ..
        } if record_type.as_str() == ATTACHMENT_TYPE => Attachment::from_value(value)
            .map(|_| None)
            .map_err(|error| own(record_type, error.to_string())),
        Content::Record {
            record_type, value, ..
        } if record_type.as_str() == REPOSITORY_TYPE => {
            RepositoryRecord::from_value(value)?;
            Ok(None)
        }
        Content::Record {
            record_type, value, ..
        } if record_type.as_str() == CONFLICT_TYPE => Conflict::from_value(value)
            .map(|_| None)
            .map_err(|error| own(record_type, error)),
        Content::Record {
            record_type, value, ..
        } if record_type.as_str() == FOREIGN_TYPE => ForeignRecord::from_value(value)
            .map(|_| None)
            .map_err(|error| own(record_type, error.to_string())),
        _ => Ok(None),
    }
}

/// Validates `record` against `schema`, and returns the references it makes.
pub(crate) fn against(schema: &Schema, record: &Value) -> Result<Vec<Reference>, RecordError> {
    schema.validate(record)?;
    Ok(schema.references(record))
}

/// A record admitted: its value, and what `check` follows from it once
/// written, its target when it is a pointer or else its references.
#[derive(Debug)]
pub(crate) struct Admitted {
    pub(crate) value: Value,
    pub(crate) pointer: bool,
    pub(crate) references: Vec<Reference>,
}

/// Judges a classified record by its bytes, then a record of a user's type
/// against the schema `find` gives for its type. Board's own types that
/// pass `judge` need no schema.
pub(crate) fn record<'s>(
    classified: Classified,
    find: impl FnOnce(&RecordType) -> Result<&'s Schema, SchemaFound>,
) -> Result<Admitted, Fault> {
    judge(&classified)?;
    let admitted = |value, pointer| Admitted {
        value,
        pointer,
        references: Vec::new(),
    };
    let (record_type, value) = match classified.content {
        Content::Pointer { value, .. } => return Ok(admitted(value, true)),
        Content::Record { record_type, value } if record_type.is_known() => {
            return Ok(admitted(value, false));
        }
        Content::Record { record_type, value } => (record_type, value),
        Content::Json { .. } | Content::Schema { .. } | Content::File | Content::Unparsed(_) => {
            return Err(Fault::Code(Code::PutInvalid));
        }
    };
    let unadmitted = admitted(value, false);
    let schema = find(&record_type).map_err(|found| Fault::NoSchema { record_type, found })?;
    let references = against(schema, &unadmitted.value)?;
    Ok(Admitted {
        references,
        ..unadmitted
    })
}

#[cfg(test)]
mod tests;
