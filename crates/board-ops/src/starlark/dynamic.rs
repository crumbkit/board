//! Dynamic Starlark plugin folders loaded from the user's plugins directory
//! or from `/plugins/<name>/` inside a board repository.

use std::path::Path;

use board_model::{CapabilityName, ObjectId, PluginName, RecordType, parse_json};
use board_plugin::{MANIFEST_FILE, MANIFEST_TYPE, Manifest};
use board_plugin_runtime::CodeError;
use board_validate::Schema;
use serde_json::{Map, Value};

use super::confine::Confined;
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
    #[error(
        "board-local plugin {name} at /plugins/{name}/plugin.json may not declare `former_names`"
    )]
    BoardLocalFormerNames { name: PluginName },
    #[error(
        "board-local plugin {name} at /plugins/{name}/plugin.json ships type {record_type}, \
         which is outside its own namespace"
    )]
    BoardLocalForeignType {
        name: PluginName,
        record_type: RecordType,
    },
    #[error("plugin.json in {directory:?} names {name}, which does not match its directory")]
    Directory { name: PluginName, directory: String },
    #[error("the {name} plugin's plugin.json is invalid: {why}")]
    Manifest { name: PluginName, why: String },
    #[error("refusing symlink {path} in plugin folder")]
    Symlink { path: String },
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

/// Whether raw JSON `programs` declares any non-empty program entry.
fn has_raw_programs(value: &Value) -> bool {
    match value.get("programs") {
        None | Some(Value::Null) => false,
        Some(Value::Object(map)) => !map.is_empty(),
        Some(_) => true,
    }
}

/// Loads a Starlark plugin folder at `directory` whose folder name is
/// `entry_name`, from `source`. Returns `Ok(None)` when `directory` has no
/// Starlark folder `plugin.json` (for example, missing, non-manifest record
/// such as `board/plugin/v1`, lone `plugin.json` without `main.star` in a
/// board, or a process-plugin manifest with non-empty `run`).
pub(crate) fn load_folder(
    directory: &Path,
    entry_name: &PluginName,
    source: FolderSource,
) -> Result<Option<DynamicFolder>, FolderError> {
    let Some(confined) = Confined::open(directory, source)? else {
        return Ok(None);
    };
    let Some(bytes) = confined.read_bytes(Path::new(MANIFEST_FILE))? else {
        return Ok(None);
    };
    let has_main = confined.has_file(Path::new("main.star"))?;
    // A lone `plugin.json` inside a board without `main.star` (such as
    // manifest records stored in a board repo) is not a board-local Starlark
    // folder plugin.
    if source == FolderSource::BoardLocal && !has_main {
        return Ok(None);
    }
    let value = match parse_json(&bytes) {
        Ok(value) => value,
        Err(error) => {
            // A broken legacy `board/plugin/v1` copy (without the manifest
            // type tag) stays out of dynamic folder resolution; any broken
            // `board/plugin-manifest/v1` or user-global `plugin.json` refuses
            // instead of falling through.
            let is_manifest_text =
                std::str::from_utf8(&bytes).is_ok_and(|text| text.contains(MANIFEST_TYPE));
            if source == FolderSource::UserGlobal || is_manifest_text {
                return Err(FolderError::Manifest {
                    name: entry_name.clone(),
                    why: error.to_string(),
                });
            }
            return Ok(None);
        }
    };
    if value.get("$type").and_then(Value::as_str) != Some(MANIFEST_TYPE) {
        return Ok(None);
    }
    if value
        .get("run")
        .and_then(Value::as_array)
        .is_some_and(|run| !run.is_empty())
    {
        return Ok(None);
    }
    if source == FolderSource::BoardLocal && has_raw_programs(&value) {
        return Err(FolderError::BoardLocalPrograms {
            name: entry_name.clone(),
        });
    }
    let manifest =
        Manifest::built_in(value, Schema::compile).map_err(|error| FolderError::Manifest {
            name: entry_name.clone(),
            why: error.to_string(),
        })?;
    if !manifest.run.is_empty() {
        return Ok(None);
    }
    if manifest.name != *entry_name {
        return Err(FolderError::Directory {
            name: manifest.name,
            directory: entry_name.to_string(),
        });
    }
    if source == FolderSource::BoardLocal {
        if !manifest.programs.is_empty() {
            return Err(FolderError::BoardLocalPrograms {
                name: entry_name.clone(),
            });
        }
        if !manifest.former_names.is_empty() {
            return Err(FolderError::BoardLocalFormerNames {
                name: entry_name.clone(),
            });
        }
        if let Some(record_type) = (manifest.types.iter())
            .find(|record_type| record_type.namespace() != manifest.name.as_str())
        {
            return Err(FolderError::BoardLocalForeignType {
                name: entry_name.clone(),
                record_type: record_type.clone(),
            });
        }
    }
    let schemas = load_schemas(&confined, &manifest)?;
    let code = load_code(&confined)?;
    Ok(Some(DynamicFolder {
        source,
        manifest,
        schemas,
        code,
    }))
}

/// Reads each schema declared in `manifest.types` from `types/`.
fn load_schemas(
    confined: &Confined,
    manifest: &Manifest,
) -> Result<Vec<(RecordType, Value)>, FolderError> {
    let mut schemas = Vec::with_capacity(manifest.types.len());
    for record_type in &manifest.types {
        let rel = Path::new("types").join(format!("{record_type}.schema.json"));
        let Some(bytes) = confined.read_bytes(&rel)? else {
            return Err(FolderError::SchemaMissing {
                name: manifest.name.clone(),
                record_type: record_type.clone(),
            });
        };
        let value = parse_json(&bytes).map_err(|error| FolderError::SchemaInvalid {
            name: manifest.name.clone(),
            record_type: record_type.clone(),
            why: error.to_string(),
        })?;
        schemas.push((record_type.clone(), value));
    }
    Ok(schemas)
}

/// Reads `main.star` (if present) and sibling `*.star` modules from `confined`.
fn load_code(confined: &Confined) -> Result<Option<DynamicCode>, FolderError> {
    let Some(source) = confined.read_string(Path::new("main.star"))? else {
        return Ok(None);
    };
    let modules = confined.sibling_stars()?;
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

    /// The blob of this folder's Starlark code manifest, `None` when it has
    /// no `main.star`, or `Some(Err(..))` when its code does not parse.
    pub(crate) fn code_blob(
        &self,
        blob_id: &dyn Fn(&[u8]) -> ObjectId,
    ) -> Option<Result<ObjectId, CodeError>> {
        let code = self.loaded()?;
        Some(loaded_blob(&code, blob_id))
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
