//! `board/put-report/v3`: what a put wrote and removed and its commit, and
//! one line of `board put --batch`.

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};

use crate::report::Data;

pub mod v2;

/// The data of a `board/put-report/v3`, which `put` and `rm` print.
/// `plugin enable` prints `board/plugin-enable-report/v2`, which this type
/// does not read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutReport {
    /// The paths a removal that ignores what names nothing found absent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub absent: Vec<String>,
    /// The commit the put made, or `null` when it made none.
    pub commit: Option<String>,
    /// Each field a command-line put dropped because the record's type
    /// does not name it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<Dropped>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Removed>,
    /// Each referrer that still names a path rm removed, which rm warned of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    pub writes: Vec<Write>,
}

impl PutReport {
    /// The report's id.
    pub const SCHEMA: &'static str = "board/put-report/v3";
}

impl Data for PutReport {
    const SCHEMA: &'static str = Self::SCHEMA;
}

/// One file a put wrote: its blob, the blob it replaced or `null` for a new
/// file, and each warning it carries, which is what a check found wrong
/// with it although the put wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Write {
    pub blob: String,
    /// The logical path the file was written at.
    pub display: String,
    pub location: Location,
    pub previous: Option<String>,
    pub warnings: Vec<WriteWarning>,
}

/// What a check found wrong with a written file: its code, what failed,
/// the JSON pointers of the fields that failed and the first of them or
/// `null`, each place the record fails its schema, and the path of the task
/// the write filed or extended, or `null` when it filed none. The message
/// states the first fault and counts the rest, which may be more than
/// `faults` lists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteWarning {
    pub code: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faults: Vec<Fault>,
    pub fields: Vec<String>,
    pub message: String,
    pub pointer: Option<String>,
    pub task: Option<String>,
}

/// One place a record fails its schema: the JSON pointer of the value at
/// fault, and what to do about it, as a refusal's `fields.faults` gives them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub fix: String,
    pub pointer: String,
}

/// A field a put dropped: the logical path of the record, the field's JSON
/// pointer, the pointer of the field the type names one edit away from it
/// or `null`, and in a batch the line that held the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    pub near: Option<String>,
    pub path: String,
    pub pointer: String,
}

/// A warning of a removal: its code, `board::rm::referenced_softly`, the
/// logical path removed, the record or Markdown file that still names it,
/// and each JSON pointer or link destination there that does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub at: Vec<String>,
    pub code: String,
    pub path: String,
    pub referrer: String,
}

/// One file a put removed, and the blob it held.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    pub blob: String,
    pub path: String,
}

/// Where a path resolved: the repository that holds it, the source read
/// (`worktree` or a commit), the path in its tree, the logical path shown,
/// and each pointer followed to get there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub display: String,
    pub path: String,
    pub pointers: Vec<Pointer>,
    pub repository: String,
    pub source: String,
}

/// A pointer followed on the way to a [`Location`], and the ref it follows
/// when it is a mount.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pointer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<String>,
    pub path: String,
    pub repository: String,
    pub source: String,
}

/// One line of `board put --batch`, holding a record of type `R`.
///
/// `expect` is the blob the file must hold, `none` when it must be absent,
/// or left out to write whatever it holds. A `new` line names a folder,
/// ending in `/`, under which Board draws a new name. Unlike a report, a
/// line refuses a field it does not know, as Board does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchLine<R> {
    Record {
        path: String,
        expect: Option<String>,
        record: R,
    },
    Text {
        path: String,
        expect: Option<String>,
        text: String,
    },
    Remove {
        path: String,
        expect: Option<String>,
        ignore_unmatch: bool,
    },
    New {
        new: String,
        record: R,
    },
}

/// A batch line as written, before its fields are checked together.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLine<R> {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    new: Option<String>,
    #[serde(default)]
    expect: Option<String>,
    record: Option<R>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    remove: bool,
    #[serde(default)]
    ignore_unmatch: bool,
}

/// A batch line as it is written: only the fields its form holds.
#[derive(Serialize)]
struct ShownLine<'a, R> {
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    new: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expect: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    record: Option<&'a R>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    remove: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ignore_unmatch: bool,
}

impl<'a, R> ShownLine<'a, R> {
    /// A line at `path` with `expect`, holding nothing yet.
    const fn at(path: &'a str, expect: Option<&'a str>) -> Self {
        Self {
            path: Some(path),
            new: None,
            expect,
            record: None,
            text: None,
            remove: false,
            ignore_unmatch: false,
        }
    }
}

impl<R> TryFrom<RawLine<R>> for BatchLine<R> {
    type Error = &'static str;

    fn try_from(raw: RawLine<R>) -> Result<Self, Self::Error> {
        let RawLine {
            path,
            new,
            expect,
            record,
            text,
            remove,
            ignore_unmatch,
        } = raw;
        let path = match (path, new) {
            (Some(path), None) => path,
            (None, Some(new)) => {
                return match (expect, record, text, remove, ignore_unmatch) {
                    (None, Some(record), None, false, false) => Ok(Self::New { new, record }),
                    (Some(_), ..) | (None, None, ..) => {
                        Err("a new line holds a record and no expect, since its name is new")
                    }
                    (None, Some(_), _, false, true) => {
                        Err("it ignores an unmatched path and does not remove")
                    }
                    (None, Some(_), Some(_), ..) => Err("it holds both record and text"),
                    (None, Some(_), None, true, _) => {
                        Err("it removes and also holds a record or text")
                    }
                };
            }
            (Some(_), Some(_)) => return Err("it holds both path and new"),
            (None, None) => return Err("it holds no path or new"),
        };
        if ignore_unmatch && !remove {
            return Err("it ignores an unmatched path and does not remove");
        }
        match (record, text, remove) {
            (Some(record), None, false) => Ok(Self::Record {
                path,
                expect,
                record,
            }),
            (None, Some(text), false) => Ok(Self::Text { path, expect, text }),
            (None, None, true) => Ok(Self::Remove {
                path,
                expect,
                ignore_unmatch,
            }),
            (Some(_), Some(_), _) => Err("it holds both record and text"),
            (_, _, true) => Err("it removes and also holds a record or text"),
            (None, None, false) => Err("it holds no record or text and does not remove"),
        }
    }
}

impl<'de, R: Deserialize<'de>> Deserialize<'de> for BatchLine<R> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawLine::deserialize(deserializer)?;
        Self::try_from(raw).map_err(de::Error::custom)
    }
}

impl<R: Serialize> Serialize for BatchLine<R> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let shown = match self {
            Self::Record {
                path,
                expect,
                record,
            } => ShownLine {
                record: Some(record),
                ..ShownLine::at(path, expect.as_deref())
            },
            Self::Text { path, expect, text } => ShownLine {
                text: Some(text),
                ..ShownLine::at(path, expect.as_deref())
            },
            Self::Remove {
                path,
                expect,
                ignore_unmatch,
            } => ShownLine {
                remove: true,
                ignore_unmatch: *ignore_unmatch,
                ..ShownLine::at(path, expect.as_deref())
            },
            Self::New { new, record } => ShownLine {
                path: None,
                new: Some(new),
                record: Some(record),
                ..ShownLine::at("", None)
            },
        };
        shown.serialize(serializer)
    }
}

#[cfg(test)]
mod tests;
