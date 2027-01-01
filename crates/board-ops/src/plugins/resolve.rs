//! Four-layer plugin resolution: board-local folders (`/plugins/<name>/`),
//! user-global folders (`$BOARD_PLUGINS_DIR`, `$XDG_CONFIG_HOME/board/plugins`,
//! or `$HOME/.config/board/plugins`), mounted plugin packs configured via
//! `plugin_paths` in `.board/board.json`, and built-in shipped plugins.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use board_model::{CapabilityName, LogicalPath, Object, ObjectId, PluginName, RecordType, Source};
use board_plugin::{Environment, Installed, Manifest};
use board_plugin_runtime::CodeError;
use board_tree::{Repository, TreeEntryKind};
use serde_json::Value;

use crate::starlark::{DynamicFolder, FolderError, FolderSource, load_folder, load_git_folder};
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
        FolderSource::BoardLocal | FolderSource::MountedPack => {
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
                FolderSource::BoardLocal | FolderSource::MountedPack => {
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
        if found.contains_key(&entry_name) {
            continue;
        }
        if refused_symlink {
            let error = FolderError::Symlink {
                path: path.display().to_string(),
            };
            found.insert(
                entry_name.clone(),
                ResolvedPlugin::Refused(Arc::new(RefusedFolder {
                    name: entry_name,
                    source,
                    error: error.to_string(),
                })),
            );
            continue;
        }
        match load_folder(&path, &entry_name, source) {
            Ok(Some(folder)) => {
                found.insert(entry_name, ResolvedPlugin::Dynamic(Arc::new(folder)));
            }
            Ok(None) => {}
            Err(error) => {
                found.insert(
                    entry_name.clone(),
                    ResolvedPlugin::Refused(Arc::new(RefusedFolder {
                        name: entry_name,
                        source,
                        error: error.to_string(),
                    })),
                );
            }
        }
    }
}

/// Resolves `rel` beneath `root` on disk, refusing any symlink component on
/// the way. Returns `None` if missing, a symlink, or not a directory.
fn confined_dir(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut current = root.to_path_buf();
    if !rel.is_empty() {
        for segment in rel.split('/') {
            current.push(segment);
            let meta = std::fs::symlink_metadata(&current).ok()?;
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return None;
            }
        }
    }
    let meta = std::fs::symlink_metadata(&current).ok()?;
    meta.file_type().is_dir().then_some(current)
}

/// Scans `pack_tree` inside a pinned git commit of `repo`, inserting each
/// plugin subdirectory into `found` when no higher-precedence layer has
/// already registered it.
fn scan_git_pack(
    repo: &Repository,
    pack_tree: ObjectId,
    pack_path: &LogicalPath,
    found: &mut BTreeMap<PluginName, ResolvedPlugin>,
) {
    let Ok(raw_entries) = repo.list_git_tree(pack_tree) else {
        return;
    };
    let mut entries: Vec<(PluginName, TreeEntryKind)> = raw_entries
        .into_iter()
        .filter_map(|entry| {
            let plugin_name: PluginName = entry.name.parse().ok()?;
            matches!(
                entry.kind,
                TreeEntryKind::Directory(_) | TreeEntryKind::Symlink
            )
            .then_some((plugin_name, entry.kind))
        })
        .collect();
    entries.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    for (entry_name, kind) in entries {
        if found.contains_key(&entry_name) {
            continue;
        }
        let display_path = format!("{pack_path}/{entry_name}");
        match kind {
            TreeEntryKind::Symlink => {
                let error = FolderError::Symlink { path: display_path };
                found.insert(
                    entry_name.clone(),
                    ResolvedPlugin::Refused(Arc::new(RefusedFolder {
                        name: entry_name,
                        source: FolderSource::MountedPack,
                        error: error.to_string(),
                    })),
                );
            }
            TreeEntryKind::Directory(plugin_tree) => {
                match load_git_folder(
                    repo,
                    plugin_tree,
                    &display_path,
                    &entry_name,
                    FolderSource::MountedPack,
                ) {
                    Ok(Some(folder)) => {
                        found.insert(entry_name, ResolvedPlugin::Dynamic(Arc::new(folder)));
                    }
                    Ok(None) => {}
                    Err(error) => {
                        found.insert(
                            entry_name.clone(),
                            ResolvedPlugin::Refused(Arc::new(RefusedFolder {
                                name: entry_name,
                                source: FolderSource::MountedPack,
                                error: error.to_string(),
                            })),
                        );
                    }
                }
            }
            TreeEntryKind::File(_) | TreeEntryKind::Other => {}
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

/// Finds the manifest for `plugin` (by name or former name) among `resolved`.
fn find_manifest(resolved: &[ResolvedPlugin], plugin: &PluginName) -> Option<Manifest> {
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

/// Resolves the manifest for `plugin` (by name or former name) across
/// board-local, user-global, and built-in layers when no [`Board`] is open.
pub fn resolve_manifest(
    board_root: Option<&Path>,
    user_dir: Option<&Path>,
    built_in: BuiltIn,
    plugin: &PluginName,
) -> Option<Manifest> {
    let resolved = resolve_plugins(board_root, user_dir, built_in);
    find_manifest(&resolved, plugin)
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

    /// Scans each configured `plugin_paths` entry in listed order, reading
    /// pinned mounts directly from their git commit trees and working-tree
    /// paths with strict symlink confinement.
    fn scan_mounted_packs(&self, found: &mut BTreeMap<PluginName, ResolvedPlugin>) {
        for pack_path in &self.config().plugin_paths {
            let Ok(location) = self.repositories().resolve(&Source::WorkingTree, pack_path) else {
                continue;
            };
            if location.object != Object::Directory {
                continue;
            }
            match location.board.source {
                Source::Commit(commit) => {
                    let Ok(repo) = self.repositories().repository(&location.board) else {
                        continue;
                    };
                    if let Ok(Some(TreeEntryKind::Directory(pack_tree))) =
                        repo.commit_subtree(commit, &location.path)
                    {
                        scan_git_pack(&repo, pack_tree, pack_path, found);
                    }
                }
                Source::WorkingTree => {
                    if let Some(dir) = confined_dir(&location.board.repository, &location.path) {
                        scan_dir(&dir, FolderSource::MountedPack, found);
                    }
                }
            }
        }
    }

    /// Resolves all available plugins for this board in strict 4-layer
    /// precedence order:
    /// 1. Board-local folders (`<board_root>/plugins/<name>/`)
    /// 2. User-global folders (`<user_dir>/<name>/`)
    /// 3. Mounted plugin packs (`config.plugin_paths`, in listed order)
    /// 4. Built-in shipped plugins (`self.built_in`)
    pub(crate) fn resolved_plugins(&self) -> Vec<ResolvedPlugin> {
        let mut found = BTreeMap::new();
        scan_dir(
            &self.repository().path().join("plugins"),
            FolderSource::BoardLocal,
            &mut found,
        );
        if let Some(dir) = self.user_plugins_dir.as_deref() {
            scan_dir(dir, FolderSource::UserGlobal, &mut found);
        }
        self.scan_mounted_packs(&mut found);
        for plugin in self.built_in.0 {
            let name = plugin.manifest().name;
            found
                .entry(name)
                .or_insert(ResolvedPlugin::BuiltIn(*plugin));
        }
        found.into_values().collect()
    }

    /// Resolves the manifest for `plugin` (by name or former name) across all
    /// four layers for this board, including mounted plugin packs.
    pub fn resolve_manifest(&self, plugin: &PluginName) -> Option<Manifest> {
        find_manifest(&self.resolved_plugins(), plugin)
    }

    /// Names (including former names) of all plugins resolved for this board
    /// across all four layers, including refused folders so top-level plugin
    /// invocations route to `board call` and surface why a plugin is disabled
    /// or refused.
    pub fn known_plugin_names(&self) -> Vec<PluginName> {
        let mut names = Vec::new();
        for plugin in self.resolved_plugins() {
            names.push(plugin.name());
            if let Some(manifest) = plugin.manifest() {
                names.extend(manifest.former_names);
            }
        }
        names
    }

    /// Record schemas shipped by all usable plugins available to this board
    /// across all four layers, in precedence order.
    pub fn available_schemas(&self) -> Vec<(RecordType, Value)> {
        self.resolved_plugins()
            .iter()
            .flat_map(ResolvedPlugin::schemas)
            .collect()
    }

    /// The effective enabled plugin names: `.board/board.json`'s `plugins`
    /// plus every valid (non-refused) board-local folder plugin. Mounted pack
    /// plugins require explicit opt-in via `.board/board.json`'s `plugins`.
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
