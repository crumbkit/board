//! Foreign refs: records of type `board/foreign/v1` at `/foreign/<slug>`
//! in the tree that holds a record referring outside that tree. Each names
//! its target by a board URI and keeps the target's blob when it was made
//! or last marked seen (docs/architecture/records/foreign.md).

use std::borrow::Cow;
use std::fmt;
use std::fmt::Write as _;
use std::str::FromStr;
use std::time::SystemTime;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::id::BoardId;
use crate::location::ObjectId;
use crate::path::{LogicalPath, PathError};
use crate::repo::URI_SCHEME;

/// The `$type` of a foreign ref.
pub const FOREIGN_TYPE: &str = "board/foreign/v1";

/// The folder of a tree that holds its foreign refs.
pub const FOREIGN: &str = "/foreign";

/// A record's URI: `board://`, a board named by `~<id>` or by its origin's
/// stored form, and a path in that board other than its root, such as
/// `board://~05h8xgjwbwbkphmq0aqfj1kzy6/projects/board`
/// (docs/architecture/paths/uris.md). Which part of a remote is the path
/// only the known boards can say, so this checks the form alone.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BoardUri(String);

impl BoardUri {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The URI of `path` in the board whose id is `id`.
    pub fn of_id(id: &BoardId, path: &LogicalPath) -> Result<Self, UriError> {
        format!("{URI_SCHEME}~{id}{path}").parse()
    }

    /// The URI of `path` in the board whose origin's stored form is
    /// `remote`.
    pub fn of_remote(remote: &str, path: &LogicalPath) -> Result<Self, UriError> {
        format!("{URI_SCHEME}{remote}{path}").parse()
    }

    /// The board id the URI names it by, when it names one.
    pub fn board_id(&self) -> Option<BoardId> {
        let rest = self.0.strip_prefix(URI_SCHEME)?.strip_prefix('~')?;
        rest.split('/').next()?.parse().ok()
    }

    /// The path in the board, when the URI names the board by `id`.
    pub fn path_in(&self, id: &BoardId) -> Option<LogicalPath> {
        let rest = self.0.strip_prefix(URI_SCHEME)?.strip_prefix('~')?;
        rest.strip_prefix(id.as_str())?.parse().ok()
    }
}

/// Text that is not a [`BoardUri`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{text:?} is not a board URI: {why}")]
pub struct UriError {
    pub text: String,
    pub why: &'static str,
}

impl TryFrom<String> for BoardUri {
    type Error = UriError;

    fn try_from(text: String) -> Result<Self, UriError> {
        let refused = |why| {
            Err(UriError {
                text: text.clone(),
                why,
            })
        };
        let Some(rest) = text.strip_prefix(URI_SCHEME) else {
            return refused("it does not start with board://");
        };
        let Some((board, path)) = rest.split_once('/') else {
            return refused("it names no path after the board");
        };
        if board.is_empty() || board == "~" {
            return refused("it names no board after board://");
        }
        if let Some(id) = board.strip_prefix('~')
            && id.parse::<BoardId>().is_err()
        {
            return refused("its ~ is followed by no board id");
        }
        if path.is_empty() || format!("/{path}").parse::<LogicalPath>().is_err() {
            return refused("its path is not a logical path other than the root");
        }
        Ok(Self(text))
    }
}

impl FromStr for BoardUri {
    type Err = UriError;

    fn from_str(text: &str) -> Result<Self, UriError> {
        Self::try_from(text.to_owned())
    }
}

impl From<BoardUri> for String {
    fn from(uri: BoardUri) -> Self {
        uri.0
    }
}

impl fmt::Display for BoardUri {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl JsonSchema for BoardUri {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "BoardUri".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": "^board://"})
    }
}

/// The slug of the foreign ref to `target`: the target's last path
/// segment without its extension, `-`, and the first 8 hex digits of the
/// SHA-256 of the URI, so one target has one path in each tree.
pub fn slug(target: &BoardUri) -> String {
    let last = target.0.rsplit('/').next().unwrap_or_default();
    let name = match last.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => last,
    };
    let hash = Sha256::digest(target.0.as_bytes());
    let hex = hash[..4].iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    format!("{name}-{hex}")
}

/// Where the foreign ref to `target` lives in a tree, from its root:
/// `/foreign/<slug>`.
pub fn foreign_path(target: &BoardUri) -> Result<LogicalPath, PathError> {
    format!("{FOREIGN}/{}", slug(target)).parse()
}

/// A foreign ref: its target, the target's blob when it was made or last
/// marked seen, and when that was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Foreign")]
pub struct ForeignRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    #[schemars(with = "ForeignTag")]
    tag: ForeignTag,
    /// The record or file referred to, as a board and a path in it, such
    /// as `board://~05h8xgjwbwbkphmq0aqfj1kzy6/projects/board`.
    target: BoardUri,
    /// The target's git blob when the ref was made or last marked seen.
    #[serde(serialize_with = "hex")]
    #[schemars(with = "BlobShape")]
    blob: ObjectId,
    /// When `blob` was recorded, in UTC, such as `2026-12-05T10:00:00Z`.
    #[schemars(with = "MomentShape")]
    seen: String,
}

fn hex<S: Serializer>(blob: &ObjectId, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(blob)
}

/// A foreign ref's `$type`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ForeignTag;

impl Serialize for ForeignTag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(FOREIGN_TYPE)
    }
}

impl<'de> Deserialize<'de> for ForeignTag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == FOREIGN_TYPE {
            Ok(Self)
        } else {
            Err(D::Error::custom(format!(
                "$type is {text:?}, not {FOREIGN_TYPE:?}"
            )))
        }
    }
}

impl JsonSchema for ForeignTag {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Tag".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "const": FOREIGN_TYPE})
    }
}

/// The shared shape `ObjectId` of `board_plugin::shape`, which this crate
/// cannot name.
enum BlobShape {}

impl JsonSchema for BlobShape {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "ObjectId".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": "^[0-9a-f]{40}([0-9a-f]{24})?$"})
    }
}

/// The shared shape `Timestamp` of `board_plugin::shape`, which this crate
/// cannot name.
enum MomentShape {}

impl JsonSchema for MomentShape {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Timestamp".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "format": "date-time", "pattern": "Z$"})
    }
}

/// What a foreign ref holds as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawForeign {
    #[serde(rename = "$type")]
    _tag: ForeignTag,
    target: BoardUri,
    blob: String,
    seen: String,
}

/// Why a record of type [`FOREIGN_TYPE`] is invalid.
#[derive(Debug, thiserror::Error)]
pub enum ForeignError {
    #[error(
        "a {FOREIGN_TYPE} record holds `$type`, `target`, `blob` and `seen` and nothing else, but {source}"
    )]
    Shape { source: serde_json::Error },
    #[error("its blob {found:?} is not 40 or 64 lowercase hex digits")]
    Blob { found: String },
    #[error("its seen {found:?} is not a time in UTC such as 2026-12-05T10:00:00Z")]
    Seen { found: String },
}

impl ForeignRecord {
    /// The ref to `target`, whose blob was `blob` at `seen`, which the
    /// record holds in UTC to the second, as `from_value` requires.
    pub fn new(target: BoardUri, blob: ObjectId, seen: SystemTime) -> Self {
        Self {
            tag: ForeignTag,
            target,
            blob,
            seen: crate::time::utc_seconds(seen),
        }
    }

    /// The foreign ref a parsed record of type [`FOREIGN_TYPE`] holds.
    pub fn from_value(value: &Value) -> Result<Self, ForeignError> {
        let raw =
            RawForeign::deserialize(value).map_err(|source| ForeignError::Shape { source })?;
        let blob = ObjectId::from_hex(&raw.blob).ok_or(ForeignError::Blob { found: raw.blob })?;
        let utc = raw.seen.ends_with('Z') && crate::time::moment(&raw.seen).is_some();
        if !utc {
            return Err(ForeignError::Seen { found: raw.seen });
        }
        Ok(Self {
            tag: ForeignTag,
            target: raw.target,
            blob,
            seen: raw.seen,
        })
    }

    pub fn target(&self) -> &BoardUri {
        &self.target
    }

    pub fn blob(&self) -> ObjectId {
        self.blob
    }

    pub fn seen(&self) -> &str {
        &self.seen
    }

    /// The record as JSON.
    ///
    /// # Panics
    ///
    /// Never: the record holds four strings, which always serialize.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("a foreign ref serializes: it holds four strings")
    }
}

/// The JSON Schema of [`FOREIGN_TYPE`], draft 2020-12 without `$schema`,
/// as `types/board/foreign/v1.schema.json` holds it. Board reads the type
/// by its Rust type; the schema says its shape to other readers.
pub fn foreign_schema() -> Value {
    let mut settings = schemars::generate::SchemaSettings::draft2020_12();
    settings.meta_schema = None;
    settings
        .into_generator()
        .into_root_schema_for::<ForeignRecord>()
        .into()
}

#[cfg(test)]
mod tests;
