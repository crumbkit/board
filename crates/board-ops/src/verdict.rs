//! What a blob's bytes say about it, and what a record's schema says about
//! the record, decided once for the index and for `put`
//! (docs/architecture.md, Records).

use std::path::Path;

use board_model::{
    ATTACHMENT_TYPE, Attachment, CONFLICT_TYPE, Classified, Code, Conflict, Content, FOREIGN_TYPE,
    Fields, ForeignRecord, LogicalPath, MANIFEST_TYPE, REPOSITORY_TYPE, Reading, RecordType,
    RepositoryError, RepositoryRecord, is_config_type,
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
    /// compile.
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

/// Whether `value` is the manifest of one of the plugins `built_in`, those
/// built into the Board that reads it: it names one of them, leaves `run`
/// out and reads as a built-in plugin's manifest, which may ship types under
/// a former name.
pub(crate) fn built_in_manifest(value: &Value, built_in: &[String]) -> bool {
    let named = value.get("name").and_then(Value::as_str);
    named.is_some_and(|name| built_in.iter().any(|built| built == name))
        && value.get("run").is_none()
        && Manifest::built_in(value.clone(), Schema::compile).is_ok()
}

/// Whether `value` is a valid board-local folder manifest for the plugin
/// folder `name`: `run` is omitted or empty, `programs` and `former_names`
/// are empty, `manifest.name == name`, and every shipped type is in
/// `manifest.name`'s own namespace.
pub(crate) fn board_local_manifest(value: &Value, name: &str) -> bool {
    let Ok(manifest) = Manifest::built_in(value.clone(), Schema::compile) else {
        return false;
    };
    manifest.run.is_empty()
        && manifest.name.as_str() == name
        && manifest.programs.is_empty()
        && manifest.former_names.is_empty()
        && (manifest.types.iter())
            .all(|record_type| record_type.namespace() == manifest.name.as_str())
}

/// Returns the plugin folder name when `path` is `/plugins/<name>/plugin` and
/// the board at `root` holds a real (non-symlink) `plugins/<name>/main.star`.
pub(crate) fn board_local_at<'a>(root: &Path, path: &'a LogicalPath) -> Option<&'a str> {
    let rest = path.as_str().strip_prefix("/plugins/")?;
    let name = rest.strip_suffix("/plugin")?;
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let plugins_dir = root.join("plugins");
    if !std::fs::symlink_metadata(&plugins_dir).is_ok_and(|meta| meta.file_type().is_dir()) {
        return None;
    }
    let folder = plugins_dir.join(name);
    if !std::fs::symlink_metadata(&folder).is_ok_and(|meta| meta.file_type().is_dir()) {
        return None;
    }
    let main_star = folder.join("main.star");
    std::fs::symlink_metadata(&main_star)
        .is_ok_and(|meta| meta.file_type().is_file())
        .then_some(name)
}

/// Judges a classified blob by its bytes alone: its classification's code,
/// else a schema must compile, and Board's configuration and plugin
/// manifests must read as their Rust types. A manifest must name a program
/// in `run`, unless it is the manifest of one of the plugins `built_in`.
/// Returns a schema compiled.
///
/// The index stores the code and the reason by blob, so a change to what
/// this answers needs a new `INDEX_VERSION`. It stores what `judge`
/// answers with no plugin built in, which the bytes alone decide, and
/// [`crate::index::facts`] admits a built-in or board-local plugin's
/// manifest when it reads the fact.
pub(crate) fn judge(classified: &Classified, built_in: &[String]) -> Result<Option<Schema>, Fault> {
    judge_with(classified, built_in, None)
}

/// [`judge`], also admitting a valid board-local folder manifest when `local`
/// names its plugin folder (paired with `main.star`).
pub(crate) fn judge_with(
    classified: &Classified,
    built_in: &[String],
    local: Option<&str>,
) -> Result<Option<Schema>, Fault> {
    if let Some(code) = classified.code {
        return Err(Fault::Code(code));
    }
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
            // Any other plugin's manifest must name a program in `run`, as
            // installing it does.
            let admitted = built_in_manifest(value, built_in)
                || local.is_some_and(|name| board_local_manifest(value, name));
            if !admitted {
                Manifest::from_value(value.clone())?;
            }
            Ok(None)
        }
        Content::Record {
            record_type, value, ..
        } if record_type.as_str() == ATTACHMENT_TYPE => Attachment::from_value(value)
            .map(|_| None)
            .map_err(|_| Fault::Code(Code::RecordInvalid)),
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
            .map_err(|_| Fault::Code(Code::RecordInvalid)),
        Content::Record {
            record_type, value, ..
        } if record_type.as_str() == FOREIGN_TYPE => ForeignRecord::from_value(value)
            .map(|_| None)
            .map_err(|_| Fault::Code(Code::RecordInvalid)),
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

/// Judges a classified record by its bytes, with the plugins `built_in`,
/// then a record of a user's type against the schema `find` gives for its
/// type, listing each fault of a refused one ([`Schema::listed`]). Board's
/// own types that pass `judge` need no schema.
#[cfg(test)]
pub(crate) fn record<'s>(
    classified: Classified,
    built_in: &[String],
    find: impl FnOnce(&RecordType) -> Result<&'s Schema, SchemaFound>,
) -> Result<Admitted, Fault> {
    record_at(classified, built_in, None, find)
}

/// Like `record`, also admitting a valid board-local folder manifest when `local`
/// names its plugin folder (paired with `main.star`).
pub(crate) fn record_at<'s>(
    classified: Classified,
    built_in: &[String],
    local: Option<&str>,
    find: impl FnOnce(&RecordType) -> Result<&'s Schema, SchemaFound>,
) -> Result<Admitted, Fault> {
    judge_with(&classified, built_in, local)?;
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
    let schema = match find(&record_type) {
        Ok(schema) => schema,
        Err(found) => return Err(Fault::NoSchema { record_type, found }),
    };
    // A refusal of a record the caller wrote lists each of its faults and
    // the smallest record its schema admits, with the record's `$type`.
    (schema.listed(&unadmitted.value))
        .map_err(|error| error.with_smallest_record(schema, record_type.as_str()))?;
    let references = schema.references(&unadmitted.value);
    Ok(Admitted {
        references,
        ..unadmitted
    })
}

#[cfg(test)]
mod tests;
