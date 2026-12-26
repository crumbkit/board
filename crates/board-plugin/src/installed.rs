//! Finding the plugins installed on this machine (docs/plugins.md, Installing
//! and enabling).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use board_model::{Code, MAX_RECORD_BYTES, RecordType, parse_json};
use board_validate::Schema;
use crumbkit_durable::read_capped;
use serde_json::Value;

use crate::manifest::{Manifest, ManifestError};

pub const MANIFEST_FILE: &str = "plugin.json";

/// A plugin Board can call: an entry of the plugins directory, or one built
/// into Board.
#[derive(Debug)]
pub struct Installed {
    /// The entry's name, which a manifest must repeat.
    pub name: String,
    pub origin: Origin,
    pub manifest: Result<Manifest, ManifestError>,
    /// Each type the manifest declares and the schema the plugin ships for
    /// it, in the manifest's order; empty when the manifest is refused.
    pub schemas: Vec<(RecordType, Value)>,
}

/// Where a plugin's code is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The plugin's directory, whose `run` Board starts.
    Directory(PathBuf),
    /// Built into Board: its place in the caller's list of built-in
    /// plugins, and the directory of an installed plugin of the same name.
    BuiltIn {
        index: usize,
        shadows: Option<PathBuf>,
    },
}

impl Origin {
    /// The directory of an installed plugin that shares a built-in one's
    /// name.
    pub fn shadows(&self) -> Option<&Path> {
        match self {
            Self::BuiltIn { shadows, .. } => shadows.as_deref(),
            Self::Directory(_) => None,
        }
    }
}

/// The plugin built into Board at `index`, with `manifest` and the schema
/// it ships for each type, in the manifest's order. Board's tests check
/// that each type has one and that each compiles, so Board does not.
pub fn built_in(index: usize, manifest: Manifest, schemas: &[(RecordType, Value)]) -> Installed {
    let schemas = (manifest.types.iter())
        .filter_map(|record_type| schemas.iter().find(|(shipped, _)| shipped == record_type))
        .cloned()
        .collect();
    Installed {
        name: manifest.name.to_string(),
        origin: Origin::BuiltIn {
            index,
            shadows: None,
        },
        manifest: Ok(manifest),
        schemas,
    }
}

/// Every entry of `plugins`, sorted by name. A directory that does not exist
/// holds no plugins.
pub fn installed(plugins: &Path) -> Result<Vec<Installed>, DiscoveryError> {
    let unreadable = |source| DiscoveryError::Unreadable {
        directory: plugins.to_path_buf(),
        source,
    };
    let entries = match plugins.read_dir() {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(unreadable(error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let directory = entry.map_err(unreadable)?.path();
        let name = directory
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned());
        let parsed = read_bounded(&directory.join(MANIFEST_FILE))
            .ok_or(ManifestError::Missing)
            .and_then(|bytes| Manifest::parse(&name, &bytes));
        let (manifest, schemas) = match parsed {
            Ok(manifest) => shipped(manifest, &directory),
            Err(error) => (Err(error), Vec::new()),
        };
        found.push(Installed {
            name,
            origin: Origin::Directory(directory),
            manifest,
            schemas,
        });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// Where an installed plugin keeps the schema of a type it ships, from its
/// directory: the layout of a board's `.board/types/`.
pub fn shipped_schema_path(record_type: &RecordType) -> String {
    format!("types/{}.schema.json", record_type.as_str())
}

/// `manifest`, and the schema it ships in `directory` for each of its
/// types, each compiled; the manifest is refused when one is missing, is not
/// strict JSON or does not compile.
fn shipped(
    manifest: Manifest,
    directory: &Path,
) -> (Result<Manifest, ManifestError>, Vec<(RecordType, Value)>) {
    let schemas = (manifest.types.iter())
        .map(|record_type| {
            let path = directory.join(shipped_schema_path(record_type));
            let bytes = read_bounded(&path).ok_or_else(|| ManifestError::ShippedMissing {
                record_type: record_type.clone(),
                path: path.clone(),
            })?;
            let schema = parse_json(&bytes).map_err(|source| ManifestError::ShippedJson {
                record_type: record_type.clone(),
                path: path.clone(),
                source,
            })?;
            Schema::compile(schema.clone()).map_err(|source| ManifestError::ShippedSchema {
                record_type: record_type.clone(),
                path,
                source,
            })?;
            Ok((record_type.clone(), schema))
        })
        .collect();
    match schemas {
        Ok(schemas) => (Ok(manifest), schemas),
        Err(error) => (Err(error), Vec::new()),
    }
}

/// A file's bytes, or for a file past the record bound one byte more than
/// the bound, which the parse refuses by its length alone as too large.
fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    match read_capped(path, MAX_RECORD_BYTES as u64) {
        Err(error) if error.kind() == ErrorKind::FileTooLarge => {
            Some(vec![0; MAX_RECORD_BYTES + 1])
        }
        read => read.ok(),
    }
}

/// A plugins directory that cannot be listed.
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error("the plugins directory {directory:?} cannot be listed: {source}")]
    Unreadable {
        directory: PathBuf,
        source: std::io::Error,
    },
}

impl DiscoveryError {
    pub fn code(&self) -> Code {
        match self {
            Self::Unreadable { .. } => Code::PluginNotInstalled,
        }
    }
}

#[cfg(test)]
mod tests;
