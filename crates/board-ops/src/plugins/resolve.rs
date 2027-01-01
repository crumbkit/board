//! Three-layer plugin resolution: board-local folders (`/plugins/<name>/`),
//! user-global folders (`$BOARD_PLUGINS_DIR`, `$XDG_CONFIG_HOME/board/plugins`,
//! or `$HOME/.config/board/plugins`), and built-in shipped plugins.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use board_model::{CapabilityName, ObjectId, PluginName, RecordType};
use board_plugin::{Environment, Installed, Manifest};
use board_plugin_runtime::CodeError;
use serde_json::Value;

use crate::starlark::{DynamicFolder, FolderError, FolderSource, load_folder};
use crate::{Board, BuiltIn, Host, Plugin, PluginError};

/// Environment variable overriding the user-global plugins directory.
/// Setting it to an empty string disables user-global plugin discovery.
pub const PLUGINS_DIR_VARIABLE: &str = "BOARD_PLUGINS_DIR";

/// Resolves the user-global plugins directory from `environment` and optional
/// fallback `home`:
/// 1. `$BOARD_PLUGINS_DIR`: non-empty selects it; empty disables user-global plugins.
/// 2. `$XDG_CONFIG_HOME/board/plugins` when `XDG_CONFIG_HOME` is an absolute path.
/// 3. `$HOME/.config/board/plugins` when `HOME` (or `home`) is non-empty.
pub fn user_plugins_dir(environment: &Environment, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = environment.inherited.get(PLUGINS_DIR_VARIABLE) {
        return (!dir.is_empty()).then(|| PathBuf::from(dir));
    }
    if let Some(xdg) = environment
        .config
        .as_deref()
        .or_else(|| {
            environment
                .inherited
                .get("XDG_CONFIG_HOME")
                .map(OsString::as_os_str)
        })
        .map(Path::new)
        .filter(|path| path.is_absolute())
    {
        return Some(xdg.join("board/plugins"));
    }
    let home_dir = environment
        .home
        .as_deref()
        .or_else(|| environment.inherited.get("HOME").map(OsString::as_os_str))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(Path::to_path_buf));
    home_dir.map(|home| home.join(".config/board/plugins"))
}

/// Details of a plugin folder that Board refused to load.
#[derive(Clone)]
pub(crate) struct RefusedFolder {
    pub(crate) name: PluginName,
    pub(crate) source: FolderSource,
    pub(crate) error: String,
}

/// One plugin resolved across the three layers.
#[derive(Clone)]
pub(crate) enum ResolvedPlugin {
    BuiltIn(&'static dyn Plugin),
    Dynamic(Arc<DynamicFolder>),
    Refused(Arc<RefusedFolder>),
}

impl std::fmt::Debug for ResolvedPlugin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("ResolvedPlugin")
            .field(&self.name())
            .finish()
    }
}

impl ResolvedPlugin {
    pub(crate) fn name(&self) -> PluginName {
        match self {
            Self::BuiltIn(plugin) => plugin.manifest().name,
            Self::Dynamic(folder) => folder.manifest.name.clone(),
            Self::Refused(refused) => refused.name.clone(),
        }
    }

    pub(crate) fn manifest(&self) -> Option<Manifest> {
        match self {
            Self::BuiltIn(plugin) => Some(plugin.manifest()),
            Self::Dynamic(folder) => Some(folder.manifest.clone()),
            Self::Refused(_) => None,
        }
    }

    pub(crate) fn schemas(&self) -> Vec<(RecordType, Value)> {
        match self {
            Self::BuiltIn(plugin) => plugin.schemas(),
            Self::Dynamic(folder) => folder.schemas.clone(),
            Self::Refused(_) => Vec::new(),
        }
    }

    pub(crate) fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        match self {
            Self::BuiltIn(plugin) => plugin.call(host, capability, input),
            Self::Dynamic(folder) => folder.call(host, capability, &input),
            Self::Refused(refused) => Err(PluginError {
                code: format!("{}::run::refused", refused.name),
                message: refused.error.clone(),
                fields: serde_json::Map::new(),
                hint: None,
            }),
        }
    }

    pub(crate) fn is_board_local(&self) -> bool {
        matches!(
            self,
            Self::Dynamic(folder) if folder.source == FolderSource::BoardLocal
        ) || matches!(
            self,
            Self::Refused(refused) if refused.source == FolderSource::BoardLocal
        )
    }

    pub(crate) fn refused_name(&self) -> Option<&PluginName> {
        match self {
            Self::Refused(refused) => Some(&refused.name),
            Self::BuiltIn(_) | Self::Dynamic(_) => None,
        }
    }

    pub(crate) fn refused_error(&self) -> Option<&str> {
        match self {
            Self::Refused(refused) => Some(refused.error.as_str()),
            Self::BuiltIn(_) | Self::Dynamic(_) => None,
        }
    }

    pub(crate) fn code_files(&self) -> Vec<(&str, &str)> {
        match self {
            Self::BuiltIn(plugin) => {
                let shipped = plugin.starlark();
                let modules = shipped.map_or(&[][..], |shipped| shipped.modules);
                shipped
                    .map(|shipped| ("main.star", shipped.source))
                    .into_iter()
                    .chain(modules.iter().copied())
                    .collect()
            }
            Self::Dynamic(folder) => folder.code_files(),
            Self::Refused(_) => Vec::new(),
        }
    }

    pub(crate) fn starlark_blob(
        &self,
        blob_id: &dyn Fn(&[u8]) -> ObjectId,
    ) -> Option<Result<ObjectId, CodeError>> {
        match self {
            Self::BuiltIn(plugin) => plugin
                .starlark()
                .and_then(|shipped| crate::starlark::shipped_blob(shipped, blob_id))
                .map(Ok),
            Self::Dynamic(folder) => folder.code_blob(blob_id),
            Self::Refused(_) => None,
        }
    }
}

/// Scans `root` for plugin subdirectories, inserting each into `found` keyed by
/// directory name when no higher-precedence layer has already registered it.
fn scan_dir(root: &Path, source: FolderSource, found: &mut BTreeMap<PluginName, ResolvedPlugin>) {
    match source {
        FolderSource::BoardLocal => {
            let Ok(meta) = std::fs::symlink_metadata(root) else {
                return;
            };
            if !meta.file_type().is_dir() {
                return;
            }
        }
        FolderSource::UserGlobal => {
            if !root.is_dir() {
                return;
            }
        }
    }
    let mut entries: Vec<(PluginName, PathBuf, bool)> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let raw_name = entry.file_name().to_str()?.to_owned();
            let plugin_name: PluginName = raw_name.parse().ok()?;
            match source {
                FolderSource::BoardLocal => {
                    let ft = entry.file_type().ok()?;
                    if ft.is_symlink() {
                        Some((plugin_name, path, true))
                    } else if ft.is_dir() {
                        Some((plugin_name, path, false))
                    } else {
                        None
                    }
                }
                FolderSource::UserGlobal => path.is_dir().then_some((plugin_name, path, false)),
            }
        })
        .collect();
    entries.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    for (entry_name, path, refused_symlink) in entries {
        if refused_symlink {
            let error = FolderError::Symlink {
                path: path.display().to_string(),
            };
            found.entry(entry_name.clone()).or_insert_with(|| {
                ResolvedPlugin::Refused(Arc::new(RefusedFolder {
                    name: entry_name,
                    source,
                    error: error.to_string(),
                }))
            });
            continue;
        }
        match load_folder(&path, &entry_name, source) {
            Ok(Some(folder)) => {
                found
                    .entry(entry_name)
                    .or_insert_with(|| ResolvedPlugin::Dynamic(Arc::new(folder)));
            }
            Ok(None) => {}
            Err(error) => {
                found.entry(entry_name.clone()).or_insert_with(|| {
                    ResolvedPlugin::Refused(Arc::new(RefusedFolder {
                        name: entry_name,
                        source,
                        error: error.to_string(),
                    }))
                });
            }
        }
    }
}

/// Resolves all available plugins in strict 3-layer precedence order:
/// 1. Board-local folders (`<board_root>/plugins/<name>/`)
/// 2. User-global folders (`<user_dir>/<name>/`)
/// 3. Built-in shipped plugins (`built_in`)
///
/// Deduplicated by plugin folder / built-in name, sorted by name.
pub(crate) fn resolve_plugins(
    board_root: Option<&Path>,
    user_dir: Option<&Path>,
    built_in: BuiltIn,
) -> Vec<ResolvedPlugin> {
    let mut found = BTreeMap::new();
    if let Some(root) = board_root {
        scan_dir(&root.join("plugins"), FolderSource::BoardLocal, &mut found);
    }
    if let Some(dir) = user_dir {
        scan_dir(dir, FolderSource::UserGlobal, &mut found);
    }
    for plugin in built_in.0 {
        let name = plugin.manifest().name;
        found
            .entry(name)
            .or_insert(ResolvedPlugin::BuiltIn(*plugin));
    }
    found.into_values().collect()
}

/// Converts usable (non-refused) `resolved` plugins into [`Installed`] entries
/// whose `index` indexes `resolved`.
pub(crate) fn offered_of(resolved: &[ResolvedPlugin]) -> Vec<Installed> {
    (resolved.iter().enumerate())
        .filter_map(|(index, plugin)| {
            let manifest = plugin.manifest()?;
            Some(board_plugin::built_in(index, manifest, &plugin.schemas()))
        })
        .collect()
}

/// Resolves the manifest for `plugin` (by name or former name) across all
/// three layers for command grafting.
pub fn resolve_manifest(
    board_root: Option<&Path>,
    user_dir: Option<&Path>,
    built_in: BuiltIn,
    plugin: &PluginName,
) -> Option<Manifest> {
    let resolved = resolve_plugins(board_root, user_dir, built_in);
    let manifests: Vec<Manifest> = resolved
        .iter()
        .filter_map(ResolvedPlugin::manifest)
        .collect();
    manifests
        .iter()
        .find(|manifest| manifest.name == *plugin)
        .or_else(|| {
            manifests
                .iter()
                .find(|manifest| manifest.former_names.contains(plugin))
        })
        .cloned()
}

/// Manifests of all usable user-global and built-in plugins in precedence
/// order, for unopened help and alias fallback.
pub fn available_manifests(user_dir: Option<&Path>, built_in: BuiltIn) -> Vec<Manifest> {
    resolve_plugins(None, user_dir, built_in)
        .iter()
        .filter_map(ResolvedPlugin::manifest)
        .collect()
}

/// Record schemas shipped by board-local (when `board_root` is given),
/// user-global, and built-in plugins in precedence order.
pub fn available_schemas(
    board_root: Option<&Path>,
    user_dir: Option<&Path>,
    built_in: BuiltIn,
) -> Vec<(RecordType, Value)> {
    resolve_plugins(board_root, user_dir, built_in)
        .iter()
        .flat_map(ResolvedPlugin::schemas)
        .collect()
}

impl Board {
    /// Sets the user-global plugins directory used by this board's plugin
    /// operations. `None` disables user-global plugins.
    pub fn with_user_plugins(&mut self, dir: Option<PathBuf>) {
        self.user_plugins_dir = dir;
    }

    /// Resolves all available plugins for this board in 3-layer precedence order.
    pub(crate) fn resolved_plugins(&self) -> Vec<ResolvedPlugin> {
        resolve_plugins(
            Some(self.repository().path()),
            self.user_plugins_dir.as_deref(),
            self.built_in,
        )
    }

    /// The effective enabled plugin names: `.board/board.json`'s `plugins`
    /// plus every valid (non-refused) board-local folder plugin.
    pub(crate) fn effective_enabled(&self, resolved: &[ResolvedPlugin]) -> Vec<PluginName> {
        let mut enabled = self.config().plugins.clone();
        for plugin in resolved {
            if plugin.is_board_local() && plugin.refused_error().is_none() {
                let name = plugin.name();
                if !enabled.contains(&name) {
                    enabled.push(name);
                }
            }
        }
        enabled
    }
}
