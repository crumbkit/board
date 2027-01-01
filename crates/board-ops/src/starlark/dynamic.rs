//! Dynamic Starlark plugin folders loaded from the user's plugins directory
//! or from `/plugins/<name>/` inside a board repository.

use std::path::Path;

use board_model::{CapabilityName, ObjectId, PluginName, RecordType, parse_json};
use board_plugin::{MANIFEST_FILE, MANIFEST_TYPE, Manifest};
use board_validate::Schema;
use serde_json::{Map, Value};

use super::load::{Loaded, Origin, loaded_blob};
use super::record::PluginRecord;
use super::run::{Offered, run_loaded};
use crate::{Host, PluginError};

/// Where a dynamic Starlark plugin folder was loaded from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderSource {
    /// From the user's plugins directory (`$BOARD_PLUGINS_DIR`,
    /// `$XDG_CONFIG_HOME/board/plugins`, or `$HOME/.config/board/plugins`).
    UserGlobal,
    /// From `/plugins/<name>/` inside the board repository.
    BoardLocal,
}

/// Starlark entry source and sibling `.star` modules read from a folder.
#[derive(Clone, Debug)]
pub struct DynamicCode {
    pub source: String,
    pub modules: Vec<(String, String)>,
}

/// A Starlark plugin loaded dynamically from a folder.
#[derive(Clone, Debug)]
pub struct DynamicFolder {
    pub source: FolderSource,
    pub manifest: Manifest,
    pub schemas: Vec<(RecordType, Value)>,
    pub code: Option<DynamicCode>,
}

/// Why a dynamic plugin folder is refused.
#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error(
        "board-local plugin {name} at /plugins/{name}/plugin.json may not declare `programs`; \
         move it to your user plugins directory to run external programs"
    )]
    BoardLocalPrograms { name: PluginName },
    #[error("plugin.json in {directory:?} names {name}, which does not match its directory")]
    Directory { name: PluginName, directory: String },
    #[error(
        "the {name} plugin lists type {record_type}, and types/{record_type}.schema.json is missing"
    )]
    SchemaMissing {
        name: PluginName,
        record_type: RecordType,
    },
    #[error("the {name} plugin's schema for {record_type} is not valid JSON: {why}")]
    SchemaInvalid {
        name: PluginName,
        record_type: RecordType,
        why: String,
    },
    #[error("cannot read {path}: {why}")]
    Read { path: String, why: String },
}

/// Loads a Starlark plugin folder at `directory` whose folder name is
/// `entry_name`, from `source`. Returns `Ok(None)` when `directory` has no
/// Starlark folder `plugin.json` (for example, missing, non-manifest record
/// such as `board/plugin/v1`, unparsed manifest, or a manifest with `run`).
pub(crate) fn load_folder(
    directory: &Path,
    entry_name: &str,
    source: FolderSource,
) -> Result<Option<DynamicFolder>, Box<(Manifest, FolderError)>> {
    let manifest_path = directory.join(MANIFEST_FILE);
    if !manifest_path.is_file() {
        return Ok(None);
    }
    let Ok(bytes) = std::fs::read(&manifest_path) else {
        return Ok(None);
    };
    let Ok(value) = parse_json(&bytes) else {
        return Ok(None);
    };
    if value.get("$type").and_then(Value::as_str) != Some(MANIFEST_TYPE) {
        return Ok(None);
    }
    let Ok(manifest) = Manifest::built_in(value, Schema::compile) else {
        return Ok(None);
    };
    if !manifest.run.is_empty() {
        return Ok(None);
    }
    // A lone `plugin.json` inside a board without `main.star` (such as
    // manifest records stored in a board repo) is not a board-local Starlark
    // folder plugin.
    if source == FolderSource::BoardLocal && !directory.join("main.star").is_file() {
        return Ok(None);
    }
    if manifest.name.as_str() != entry_name {
        let error = FolderError::Directory {
            name: manifest.name.clone(),
            directory: entry_name.to_owned(),
        };
        return Err(Box::new((manifest, error)));
    }
    if source == FolderSource::BoardLocal && !manifest.programs.is_empty() {
        let error = FolderError::BoardLocalPrograms {
            name: manifest.name.clone(),
        };
        return Err(Box::new((manifest, error)));
    }
    let schemas = match load_schemas(directory, &manifest) {
        Ok(schemas) => schemas,
        Err(error) => return Err(Box::new((manifest, error))),
    };
    let code = match load_code(directory) {
        Ok(code) => code,
        Err(error) => return Err(Box::new((manifest, error))),
    };
    Ok(Some(DynamicFolder {
        source,
        manifest,
        schemas,
        code,
    }))
}

/// Reads each schema declared in `manifest.types` from `directory/types/`.
fn load_schemas(
    directory: &Path,
    manifest: &Manifest,
) -> Result<Vec<(RecordType, Value)>, FolderError> {
    let mut schemas = Vec::with_capacity(manifest.types.len());
    for record_type in &manifest.types {
        let path = directory
            .join("types")
            .join(format!("{record_type}.schema.json"));
        if !path.is_file() {
            return Err(FolderError::SchemaMissing {
                name: manifest.name.clone(),
                record_type: record_type.clone(),
            });
        }
        let bytes = std::fs::read(&path).map_err(|error| FolderError::Read {
            path: path.display().to_string(),
            why: error.to_string(),
        })?;
        let value = parse_json(&bytes).map_err(|error| FolderError::SchemaInvalid {
            name: manifest.name.clone(),
            record_type: record_type.clone(),
            why: error.to_string(),
        })?;
        schemas.push((record_type.clone(), value));
    }
    Ok(schemas)
}

/// Reads `main.star` (if present) and sibling `*.star` modules in `directory`.
fn load_code(directory: &Path) -> Result<Option<DynamicCode>, FolderError> {
    let main_path = directory.join("main.star");
    if !main_path.is_file() {
        return Ok(None);
    }
    let source = std::fs::read_to_string(&main_path).map_err(|error| FolderError::Read {
        path: main_path.display().to_string(),
        why: error.to_string(),
    })?;
    let mut sibling_paths: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() || path.extension().is_none_or(|ext| ext != "star") {
                return None;
            }
            let name = entry.file_name().to_str()?.to_owned();
            (name != "main.star").then_some((name, path))
        })
        .collect();
    sibling_paths.sort_by(|a, b| a.0.cmp(&b.0));
    let mut modules = Vec::with_capacity(sibling_paths.len());
    for (name, path) in sibling_paths {
        let text = std::fs::read_to_string(&path).map_err(|error| FolderError::Read {
            path: path.display().to_string(),
            why: error.to_string(),
        })?;
        modules.push((name, text));
    }
    Ok(Some(DynamicCode { source, modules }))
}

impl DynamicFolder {
    /// Converts this folder's Starlark code into a [`Loaded`] bundle ready to run.
    pub(crate) fn loaded(&self) -> Option<Loaded> {
        let code = self.code.as_ref()?;
        let writes = (self.manifest.types.iter())
            .map(|record_type| record_type.as_str().to_owned())
            .collect();
        let programs = if self.source == FolderSource::UserGlobal {
            (self.manifest.programs.attributes().into_iter())
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        Some(Loaded {
            name: self.manifest.name.to_string(),
            origin: Origin::Shipped,
            record: PluginRecord {
                summary: self.manifest.description.clone(),
                writes,
                ..PluginRecord::default()
            },
            source: code.source.clone(),
            programs,
            modules: code.modules.clone(),
        })
    }

    /// Runs `capability` with `input` through this folder's `main.star`.
    pub(crate) fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: &Value,
    ) -> Result<Value, PluginError> {
        let Some(code) = self.loaded() else {
            return Err(PluginError {
                code: format!("{}::run::no_code", self.manifest.name),
                message: format!(
                    "{} ships no main.star, so it runs no capability {capability}",
                    self.manifest.name
                ),
                fields: Map::new(),
                hint: None,
            });
        };
        let found = (self.manifest.capabilities.iter()).find(|offered| offered.name == *capability);
        let programs = (self.source == FolderSource::UserGlobal).then_some(&self.manifest.programs);
        let offered = Offered {
            timeout: found.and_then(|offered| offered.timeout),
            output: found.map(|offered| &offered.output),
            programs,
        };
        let warn_copy = self.source == FolderSource::UserGlobal;
        run_loaded(
            host,
            &code,
            (capability.as_str(), input),
            offered,
            warn_copy,
        )
    }

    /// The blob of this folder's Starlark code manifest, or none when it has
    /// no `main.star` or its code does not parse.
    pub(crate) fn code_blob(&self, blob_id: &dyn Fn(&[u8]) -> ObjectId) -> Option<ObjectId> {
        let code = self.loaded()?;
        loaded_blob(&code, blob_id)
    }

    /// `main.star` and each sibling module, for `check` cache keys.
    pub(crate) fn code_files(&self) -> Vec<(&str, &str)> {
        let Some(code) = &self.code else {
            return Vec::new();
        };
        std::iter::once(("main.star", code.source.as_str()))
            .chain(
                code.modules
                    .iter()
                    .map(|(file, text)| (file.as_str(), text.as_str())),
            )
            .collect()
    }
}
