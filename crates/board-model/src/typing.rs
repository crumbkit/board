//! A board's `types`: path patterns that give its Markdown and JSON files a
//! record type (docs/architecture/records/typing.md).

use std::fmt;

use serde::Deserialize;

use crate::code::Code;
use crate::frontmatter::any_frontmatter;
use crate::glob::glob;
use crate::record::{Classified, RecordType, Role};

/// A SQLite GLOB over physical paths from a board's root, such as
/// `docs/adr/*.md`. It is never empty.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Glob(String);

impl Glob {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `path GLOB pattern` is true in SQLite.
    pub fn matches(&self, path: &str) -> bool {
        glob(&self.0, path)
    }
}

impl TryFrom<String> for Glob {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if text.is_empty() {
            return Err("a pattern in `paths` is empty".to_owned());
        }
        Ok(Self(text))
    }
}

/// A record type a board may give files by their path: any well-formed
/// type outside the namespaces Board reserves.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct TypeName(RecordType);

impl TryFrom<String> for TypeName {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let record_type: RecordType = text.parse().map_err(|error| format!("{error}"))?;
        if record_type.is_reserved() {
            return Err(format!(
                "`type` {record_type} is in the reserved `{}` namespace",
                record_type.namespace()
            ));
        }
        Ok(Self(record_type))
    }
}

/// One item of `types`: the type each file a pattern matches gets.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    /// When set, the item reaches into mounted boards whose mount path
    /// matches this glob rather than the board's own tree.
    #[serde(default)]
    under: Option<Glob>,
    paths: Vec<Glob>,
    #[serde(rename = "type")]
    record_type: TypeName,
}

/// A board's `types`, in order. The first item whose pattern matches a
/// path decides its type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Types(Vec<Item>);

impl Types {
    /// The type the board gives the file at the physical `path`: a `.md` or
    /// `.json` file that is not a schema, matched by an item's pattern.
    /// Items scoped with `under` apply only to mounted boards.
    pub fn of(&self, path: &str) -> Option<&RecordType> {
        if self.0.is_empty() || !matches!(Role::of(path), Some(Role::Markdown | Role::Json)) {
            return None;
        }
        let item = (self.0.iter()).find(|item| {
            item.under.is_none() && item.paths.iter().any(|glob| glob.matches(path))
        })?;
        Some(&item.record_type.0)
    }

    /// Whether any item scopes its patterns to mounted boards via `under`.
    pub fn has_mounted(&self) -> bool {
        self.0.iter().any(|item| item.under.is_some())
    }

    /// Distinct record types assigned by `under`-scoped items, in order.
    pub fn mounted_types(&self) -> Vec<&RecordType> {
        let mut out = Vec::new();
        for item in self.0.iter().filter(|item| item.under.is_some()) {
            let record_type = &item.record_type.0;
            if !out.contains(&record_type) {
                out.push(record_type);
            }
        }
        out
    }

    /// Deterministic signature of all `under`-scoped items, for cache keys.
    pub fn mounted_signature(&self) -> String {
        let mut out = String::new();
        for item in self.0.iter().filter(|item| item.under.is_some()) {
            if let Some(under) = &item.under {
                out.push('\0');
                out.push_str(under.as_str());
                out.push('=');
                out.push_str(item.record_type.0.as_str());
                for glob in &item.paths {
                    out.push('\x1f');
                    out.push_str(glob.as_str());
                }
            }
        }
        out
    }

    /// Items whose `under` glob matches `mount_path`, ready for matching
    /// physical paths inside that mount.
    #[must_use]
    pub fn overlay_for_mount(&self, mount_path: &str) -> Self {
        Self(
            self.0
                .iter()
                .filter(|item| {
                    item.under
                        .as_ref()
                        .is_some_and(|under| under.matches(mount_path))
                })
                .map(|item| Item {
                    under: None,
                    paths: item.paths.clone(),
                    record_type: item.record_type.clone(),
                })
                .collect(),
        )
    }

    /// Effective types for a mounted board at `mount_path`: this board's
    /// matching `under` items first (Layer 1), then `own`'s non-`under`
    /// items (Layer 2).
    #[must_use]
    pub fn merged_for_mount(&self, mount_path: &str, own: &Self) -> Self {
        let mut items = self.overlay_for_mount(mount_path).0;
        items.extend(own.0.iter().filter(|item| item.under.is_none()).cloned());
        Self(items)
    }

    /// Whether any non-`under` item assigns `record_type`.
    pub fn has_type(&self, record_type: &RecordType) -> bool {
        self.0
            .iter()
            .any(|item| item.under.is_none() && item.record_type.0 == *record_type)
    }

    /// How Board reads the entry at the physical `path`, or `None` when its
    /// path gives it no role and it is a file never read.
    pub fn reading(&self, path: &str) -> Option<Reading> {
        Some(Reading {
            role: Role::of(path)?,
            typed: self.of(path).cloned(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// How Board reads an entry's bytes: the role its path gives it and the
/// type its board's `types` give it. The index keys what it learns of a
/// blob by both, so the same bytes at a typed and an untyped path read
/// differently.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reading {
    pub role: Role,
    pub typed: Option<RecordType>,
}

impl Reading {
    /// A reading in `role` that no pattern types.
    pub const fn untyped(role: Role) -> Self {
        Self { role, typed: None }
    }

    /// Classifies `bytes`, or a file over the size limit when `None`.
    pub fn classify(&self, bytes: Option<&[u8]>) -> Classified {
        match &self.typed {
            None => self.role.classify(bytes),
            Some(record_type) => self.role.classify_typed(bytes, record_type),
        }
    }

    /// Why `bytes` do not parse in this reading, with the code, as
    /// [`Role::parse_error`] says. `None` when they parse.
    pub fn parse_error(&self, bytes: &[u8]) -> Option<(Code, String)> {
        match (self.role, &self.typed) {
            (Role::Markdown, Some(_)) => any_frontmatter(bytes)
                .err()
                .map(|error| (error.code(), error.to_string())),
            _ => self.role.parse_error(bytes),
        }
    }

    /// How the index spells the type: the type, or empty when untyped.
    pub fn typed_str(&self) -> &str {
        self.typed.as_ref().map_or("", RecordType::as_str)
    }
}

impl fmt::Display for Reading {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.typed {
            None => formatter.write_str(self.role.as_str()),
            Some(typed) => write!(formatter, "{} as {typed}", self.role.as_str()),
        }
    }
}

/// Classifies the entry at the `/`-separated physical `path`, holding
/// `bytes`, or `None` when it is over the size limit, as the board whose
/// `types` are `types` reads it.
pub fn classify_in(types: &Types, path: &str, bytes: Option<&[u8]>) -> Classified {
    types.reading(path).map_or_else(
        || crate::classify(path, bytes),
        |reading| reading.classify(bytes),
    )
}

#[cfg(test)]
mod tests;
