//! Three-layer plugin resolution: board-local folders (`/plugins/<name>/`),
//! user-global folders (`$BOARD_PLUGINS_DIR`, `$XDG_CONFIG_HOME/board/plugins`,
//! or `$HOME/.config/board/plugins`), and built-in shipped plugins.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use board_model::{CapabilityName, ObjectId, PluginName, RecordType};
use board_plugin::{Environment, Installed, Manifest};
use serde_json::Value;

use crate::starlark::{DynamicFolder, FolderSource, load_folder};
use crate::{Board, BuiltIn, Host, Plugin, PluginError};

/// Environment variable overriding the user-global plugins directory.
/// Setting it to an empty string disables user-global plugin discovery.
pub const PLUGINS_DIR_VARIABLE: &str = "BOARD_PLUGINS_DIR";

/// Resolves the user-global plugins directory from `environment` and optional
/// fallback `home`:
/// 1. `$BOARD_PLUGINS_DIR`: non-empty selects it; empty disables user-global plugins.
/// 2. `$XDG_CONFIG_HOME/board/plugins` when `XDG_CONFIG_HOME` is non-empty.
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
        .filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(xdg).join("board/plugins"));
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
    pub(crate) source: FolderSource,
    pub(crate) manifest: Manifest,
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
            .field(&self.manifest().name)
            .finish()
    }
}

impl ResolvedPlugin {
    pub(crate) fn manifest(&self) -> Manifest {
        match self {
            Self::BuiltIn(plugin) => plugin.manifest(),
            Self::Dynamic(folder) => folder.manifest.clone(),
            Self::Refused(refused) => refused.manifest.clone(),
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
                code: format!("{}::run::refused", refused.manifest.name),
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

    pub(crate) fn starlark_blob(&self, blob_id: &dyn Fn(&[u8]) -> ObjectId) -> Option<ObjectId> {
        match self {
            Self::BuiltIn(plugin) => plugin
                .starlark()
                .and_then(|shipped| crate::starlark::shipped_blob(shipped, blob_id)),
            Self::Dynamic(folder) => folder.code_blob(blob_id),
            Self::Refused(_) => None,
        }
    }
}

/// Scans `root` for plugin subdirectories, inserting each into `found` when
/// no higher-precedence layer has already registered that plugin name.
fn scan_dir(root: &Path, source: FolderSource, found: &mut BTreeMap<PluginName, ResolvedPlugin>) {
    if !root.is_dir() {
        return;
    }
    let mut entries: Vec<(String, PathBuf)> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = entry.file_name().to_str()?.to_owned();
            Some((name, path))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (entry_name, path) in entries {
        match load_folder(&path, &entry_name, source) {
            Ok(Some(folder)) => {
                let name = folder.manifest.name.clone();
                found
                    .entry(name)
                    .or_insert_with(|| ResolvedPlugin::Dynamic(Arc::new(folder)));
            }
            Ok(None) => {}
            Err(boxed) => {
                let (manifest, error) = *boxed;
                let name = manifest.name.clone();
                found.entry(name).or_insert_with(|| {
                    ResolvedPlugin::Refused(Arc::new(RefusedFolder {
                        source,
                        manifest,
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
/// Deduplicated by `manifest.name`, sorted by name.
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

/// Converts `resolved` plugins into [`Installed`] entries whose `index`
/// indexes `resolved`.
pub(crate) fn offered_of(resolved: &[ResolvedPlugin]) -> Vec<Installed> {
    (resolved.iter().enumerate())
        .map(|(index, plugin)| board_plugin::built_in(index, plugin.manifest(), &plugin.schemas()))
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
    let manifests: Vec<Manifest> = resolved.iter().map(ResolvedPlugin::manifest).collect();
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

/// Manifests of all user-global and built-in plugins in precedence order,
/// for unopened help and alias fallback.
pub fn available_manifests(user_dir: Option<&Path>, built_in: BuiltIn) -> Vec<Manifest> {
    resolve_plugins(None, user_dir, built_in)
        .iter()
        .map(ResolvedPlugin::manifest)
        .collect()
}

/// Record schemas shipped by user-global and built-in plugins in precedence order.
pub fn available_schemas(user_dir: Option<&Path>, built_in: BuiltIn) -> Vec<(RecordType, Value)> {
    resolve_plugins(None, user_dir, built_in)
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
    /// plus every board-local folder plugin (implicitly enabled).
    pub(crate) fn effective_enabled(&self, resolved: &[ResolvedPlugin]) -> Vec<PluginName> {
        let mut enabled = self.config().plugins.clone();
        for plugin in resolved {
            if plugin.is_board_local() {
                let name = plugin.manifest().name;
                if !enabled.contains(&name) {
                    enabled.push(name);
                }
            }
        }
        enabled
    }
}
