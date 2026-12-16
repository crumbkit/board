//! The fields a command-line put drops: each field its schema does not name
//! is removed from the record in memory, before the schema check
//! (docs/architecture/records/drops.md). A plugin's put through its host
//! opens the board again, and drops nothing.

use std::borrow::Cow;

use board_model::{LogicalPath, RecordType, canonical_json, parse_json};
use board_validate::Schema;
use serde_json::Value;

use super::Refused;
use crate::board::Board;

/// A field a put dropped from the record it wrote at `path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    /// The batch line that held the record.
    pub line: Option<usize>,
    pub path: LogicalPath,
    pub pointer: String,
    /// The pointer of the field the type names one edit away, when there is
    /// one.
    pub near: Option<String>,
}

/// The fields dropped from one record, and the batch line it came from.
#[derive(Debug, Default)]
pub(crate) struct Drops {
    pub(crate) line: Option<usize>,
    fields: Vec<Field>,
}

/// A field the type does not name, and the pointer of the field it names
/// one edit away, when there is one.
#[derive(Debug)]
struct Field {
    pointer: String,
    near: Option<String>,
}

impl Drops {
    /// Each field dropped from the record written at `path`.
    pub(crate) fn at(&self, path: &LogicalPath) -> impl Iterator<Item = Dropped> {
        self.fields.iter().map(|field| Dropped {
            line: self.line,
            path: path.clone(),
            pointer: field.pointer.clone(),
            near: field.near.clone(),
        })
    }
}

/// A record after its drops: its bytes, what was dropped, and each field
/// kept though its type does not name it, because it is one edit from a
/// field the record lacks, so the check refuses it.
pub(crate) struct Applied<'a> {
    pub(crate) bytes: Cow<'a, [u8]>,
    pub(crate) drops: Drops,
    kept: Vec<Kept>,
}

/// A field kept for the check to refuse, and the field it is one edit from.
struct Kept {
    pointer: String,
    near: String,
}

impl<'a> Applied<'a> {
    /// Calls `each` on the pointer of each field dropped or kept, which
    /// names a key of the input.
    pub(crate) fn pointers(&mut self, each: &mut dyn FnMut(&mut String)) {
        for dropped in &mut self.drops.fields {
            each(&mut dropped.pointer);
        }
        for kept in &mut self.kept {
            each(&mut kept.pointer);
        }
    }

    /// `bytes` as given, with nothing dropped.
    pub(crate) fn none(bytes: &'a [u8]) -> Self {
        Self {
            bytes: Cow::Borrowed(bytes),
            drops: Drops::default(),
            kept: Vec::new(),
        }
    }

    /// `bytes` without each field that the schema `schema` finds does not
    /// name. Input that is not a JSON object with a `$type` is left as it
    /// is, for the check to refuse.
    pub(crate) fn dropping<'s>(
        bytes: &'a [u8],
        schema: impl FnOnce(&RecordType) -> Option<&'s Schema>,
    ) -> Self {
        let Ok(mut value) = parse_json(bytes) else {
            return Self::none(bytes);
        };
        let schema = (value.get("$type").and_then(Value::as_str))
            .and_then(|text| text.parse::<RecordType>().ok())
            .filter(|record_type| !record_type.is_known())
            .and_then(|record_type| schema(&record_type));
        let Some(schema) = schema else {
            return Self::none(bytes);
        };
        let (fields, kept) = dropped(schema, &mut value);
        let bytes = if fields.is_empty() {
            Cow::Borrowed(bytes)
        } else {
            Cow::Owned(canonical_json(&value).into_bytes())
        };
        Self {
            bytes,
            drops: Drops { line: None, fields },
            kept,
        }
    }

    /// `refused`, naming what was dropped and kept, so a refusal after a
    /// drop says what the record lost and what to rename.
    pub(crate) fn refused(&self, refused: Refused) -> Refused {
        let dropped = &self.drops.fields;
        let dropped = (!dropped.is_empty()).then(|| {
            let pointers: Vec<&str> = dropped.iter().map(|field| field.pointer.as_str()).collect();
            format!(
                "before the check, board put dropped {}, which its type does not name",
                pointers.join(", ")
            )
        });
        let kept = self.kept.iter().map(|kept| {
            format!(
                "board put kept {}, which its type does not name, since it is one edit from {}, which the record lacks; rename it",
                kept.pointer, kept.near
            )
        });
        let notes: Vec<String> = dropped.into_iter().chain(kept).collect();
        if notes.is_empty() {
            return refused;
        }
        Refused::AfterDrops {
            refused: Box::new(refused),
            notes,
        }
    }
}

/// Removes from `value` each field `schema` does not name, and returns
/// them, and each field kept because it is one edit from a field the
/// object lacks, which is most likely a misspelling of it. Each pointer
/// names the key as it is; [`Board::dropped`] shows the spans gitleaks
/// flags in them as `*`, so the warning and the refusal never echo a
/// credential.
fn dropped(schema: &Schema, value: &mut Value) -> (Vec<Field>, Vec<Kept>) {
    let (mut dropped, mut kept) = (Vec::new(), Vec::new());
    for field in schema.unexpected(value) {
        let Some(object) = value.pointer_mut(&field.at).and_then(Value::as_object_mut) else {
            continue;
        };
        if let (Some(near), Some(pointer)) = (&field.near, field.near_pointer())
            && !object.contains_key(near)
        {
            kept.push(Kept {
                pointer: field.pointer(),
                near: pointer,
            });
            continue;
        }
        if object.remove(&field.name).is_some() {
            dropped.push(Field {
                pointer: field.pointer(),
                near: field.near_pointer(),
            });
        }
    }
    (dropped, kept)
}

impl Board {
    /// Makes every put of this board, and of a board it puts through a
    /// mount, drop the fields a schema does not name.
    pub const fn drop_unnamed_fields(&mut self) {
        self.writing.drops_unnamed_fields = true;
    }
}
