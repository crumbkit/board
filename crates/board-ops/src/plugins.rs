//! `plugin list` and `plugin find` (docs/plugins.md, Finding plugins).

use std::path::Path;

use board_model::{CapabilityName, Code, PluginName, RecordType};
use board_plugin::{Environment, Installed, Manifest, MetaFilter};
use board_tree::Reader;
use serde_json::{Value, json};

use crate::types::Held;

pub use crate::call::CallFailed;
use crate::{Board, BuiltIn, KnownBoards};

/// What plugins inherit and where their queries keep the index.
#[derive(Clone, Debug, Default)]
pub struct Plugins<'a> {
    pub environment: Environment,
    /// Where a built-in plugin's queries keep the index.
    pub cache: Option<&'a Path>,
    /// The known boards, which a built-in plugin's `--personal` reads as
    /// the plugin's own `board` would; none names none.
    pub known: Option<&'a KnownBoards>,
}

/// Every built-in and enabled plugin, in name order.
#[derive(Debug)]
pub struct PluginListReport {
    pub plugins: Vec<PluginEntry>,
}

impl PluginListReport {
    /// The plugins built into Board, as `plugin list` lists them where no
    /// board opens: each with `enabled` false and its shipped starlark code,
    /// in name order.
    pub fn unopened(built_in: BuiltIn) -> Self {
        Self::unopened_with(built_in, None)
    }

    /// The plugins available where no board opens: user-global plugins in
    /// `user_plugins_dir` ahead of `built_in`, each with `enabled` false and
    /// its starlark code, in name order.
    pub fn unopened_with(built_in: BuiltIn, user_plugins_dir: Option<&Path>) -> Self {
        let resolved = resolve::resolve_plugins(None, user_plugins_dir, built_in);
        let listed = (resolved.iter())
            .map(|plugin| match plugin.manifest() {
                Some(manifest) => PluginEntry {
                    enabled: false,
                    name: manifest.name.to_string(),
                    state: PluginState::Installed(Box::new(manifest)),
                    schemas: Vec::new(),
                    starlark: None,
                },
                None => refused_entry(plugin, false),
            })
            .collect();
        let mut report = Self { plugins: listed };
        report.coded(crate::starlark::resolved_codes(
            &resolved,
            &board_tree::default_blob_id,
        ));
        report
    }

    /// Whether any plugin is broken or missing.
    pub fn degraded(&self) -> bool {
        self.plugins.iter().any(|plugin| plugin.code().is_some())
    }
}

#[derive(Debug)]
pub struct PluginEntry {
    /// The built-in plugin's name, or the name the board enables.
    pub name: String,
    /// Whether the board's configuration names it.
    pub enabled: bool,
    pub state: PluginState,
    /// Each schema an enabled plugin ships that the board lacks, holds
    /// differently or cannot read, in the manifest's order.
    pub schemas: Vec<SchemaProblem>,
    /// Its starlark code, when it has any.
    pub starlark: Option<crate::starlark::Starlark>,
}

/// A schema the board should hold for an enabled plugin.
#[derive(Debug)]
pub struct SchemaProblem {
    pub record_type: RecordType,
    /// Where the board keeps it, from the root.
    pub path: String,
    pub code: Code,
    /// The release of the newer Board that wrote the board's copy, for
    /// `board::plugin::schema_newer`.
    pub newer: Option<String>,
}

impl SchemaProblem {
    /// Whether a call still runs, with a warning: the board's copy is a
    /// newer Board's, which the call runs against, or the board lacks the
    /// schema or holds a different copy, which the call runs beside
    /// (docs/architecture/errors.md, Class).
    pub fn warns(&self) -> bool {
        matches!(
            self.code,
            Code::PluginSchemaNewer | Code::PluginSchemaMissing | Code::PluginSchemaDiffers
        )
    }

    /// The warning a call that runs anyway prints, for `plugin`.
    pub(crate) fn warning(&self, plugin: &PluginName) -> String {
        let (code, record_type, path) = (self.code.as_str(), &self.record_type, &self.path);
        match self.code {
            Code::PluginSchemaNewer => format!(
                "{code}: the board holds the {plugin} plugin's {record_type} at {path} as Board {} wrote it, which is newer than this Board, so the call ran against the board's copy; install that Board or a later one",
                self.newer.as_deref().unwrap_or("a newer release"),
            ),
            Code::PluginSchemaMissing => format!(
                "{code}: the board holds no copy of the {plugin} plugin's {record_type} schema at {path}, so the call ran and its records of that type are checked against no schema; run `board plugin enable {plugin}` to write the schema"
            ),
            _ => format!(
                "{code}: the board's copy of the {plugin} plugin's {record_type} schema at {path} differs from the one the plugin ships, so the call ran and its records are checked against the board's copy; run `board plugin enable {plugin}` to write the shipped schema"
            ),
        }
    }
}

#[derive(Debug)]
pub enum PluginState {
    Installed(Box<Manifest>),
    NotInstalled,
    /// A board's own plugin, which has starlark code and no manifest.
    Starlark,
    /// A plugin folder whose manifest or contents Board refused.
    Refused(String),
}

impl PluginEntry {
    pub fn code(&self) -> Option<Code> {
        if matches!(self.state, PluginState::Refused(_)) {
            return Some(Code::PluginBadManifest);
        }
        if let Some(problem) = self.starlark.as_ref().and_then(|code| code.problem) {
            return Some(problem);
        }
        match &self.state {
            PluginState::Installed(_) => self.schemas.first().map(|problem| problem.code),
            PluginState::NotInstalled => Some(Code::PluginNotInstalled),
            PluginState::Starlark => None,
            PluginState::Refused(_) => Some(Code::PluginBadManifest),
        }
    }
}

/// The built-in plugins offering a matching capability, each holding only
/// what matched, in name order.
#[derive(Debug)]
pub struct PluginFindReport {
    pub plugins: Vec<Found>,
}

impl PluginFindReport {
    /// The plugins built into Board that offer `capability`, when given,
    /// and match every filter, as `plugin find` finds them where no board
    /// opens: each with `enabled` false.
    pub fn unopened(
        built_in: BuiltIn,
        capability: Option<&CapabilityName>,
        filters: &[MetaFilter],
    ) -> Self {
        Self::unopened_with(built_in, None, capability, filters)
    }

    /// [`Self::unopened`], also including user-global plugins from
    /// `user_plugins_dir`.
    pub fn unopened_with(
        built_in: BuiltIn,
        user_plugins_dir: Option<&Path>,
        capability: Option<&CapabilityName>,
        filters: &[MetaFilter],
    ) -> Self {
        found(
            PluginListReport::unopened_with(built_in, user_plugins_dir),
            capability,
            filters,
        )
    }
}

#[derive(Debug)]
pub struct Found {
    pub manifest: Manifest,
    pub enabled: bool,
}

/// A refused plugin folder as `plugin list` lists it.
fn refused_entry(plugin: &ResolvedPlugin, enabled: bool) -> PluginEntry {
    let reason = plugin.refused_error().unwrap_or_default().to_owned();
    PluginEntry {
        name: plugin.name().to_string(),
        enabled,
        state: PluginState::Refused(reason),
        schemas: Vec::new(),
        starlark: Some(crate::starlark::Starlark {
            blob: None,
            problem: Some(Code::PluginBadManifest),
        }),
    }
}

/// The plugins of `listed` whose capabilities offer `capability`, when
/// given, and match every filter.
fn found(
    listed: PluginListReport,
    capability: Option<&CapabilityName>,
    filters: &[MetaFilter],
) -> PluginFindReport {
    let found = (listed.plugins.into_iter())
        .filter_map(|plugin| match plugin.state {
            PluginState::Installed(mut manifest) => {
                manifest.retain(capability, filters);
                (!manifest.capabilities.is_empty()).then_some(Found {
                    manifest: *manifest,
                    enabled: plugin.enabled,
                })
            }
            PluginState::NotInstalled | PluginState::Starlark | PluginState::Refused(_) => None,
        })
        .collect();
    PluginFindReport { plugins: found }
}

/// The hint for a stale or absent copy of a schema that the built-in
/// plugin `manifest` ships, which `check` must not replace. It names the
/// first capability that reads and takes no input, whose call outside a
/// check replaces the copies; a plugin with none gets any valid call.
pub(crate) fn refresh_hint(manifest: &Manifest) -> String {
    let plugin = &manifest.name;
    let reads = (manifest.capabilities.iter()).find(|capability| {
        let hints = capability.annotations.as_ref();
        hints.and_then(|hints| hints.read_only_hint) == Some(true)
            && capability.input.validate(&json!({})).is_ok()
    });
    let call = match reads {
        Some(capability) => format!("`board call {plugin}.{}`", capability.name),
        None => format!("any `board call` of the {plugin} plugin with valid input"),
    };
    format!(
        "run {call} outside `board check` and `board plugin findings` to replace the board's copies of the {plugin} plugin's schemas, then run the check again"
    )
}

impl Board {
    /// The plugins available to this board in 4-layer precedence order, as
    /// [`Installed`] entries.
    pub(crate) fn offered(&self) -> Vec<Installed> {
        offered_of(&self.resolved_plugins())
    }

    /// The plugins available to this board (board-local, user-global, mounted
    /// plugin packs, and built-in), each marked enabled when the board enables
    /// it (or it is board-local), plus any enabled plugin that is not
    /// installed.
    pub fn plugin_list(&self) -> PluginListReport {
        let resolved = self.resolved_plugins();
        let enabled = self.effective_enabled(&resolved);
        let reader = &mut self.repository().reader();
        let mut listed: Vec<PluginEntry> = resolved
            .iter()
            .map(|plugin| match plugin.manifest() {
                Some(manifest) => {
                    let is_enabled = manifest.enabling(&enabled).is_some();
                    let schemas = if is_enabled {
                        self.problems(reader, &plugin.schemas())
                    } else {
                        Vec::new()
                    };
                    PluginEntry {
                        enabled: is_enabled,
                        name: manifest.name.to_string(),
                        state: PluginState::Installed(Box::new(manifest)),
                        schemas,
                        starlark: None,
                    }
                }
                None => refused_entry(plugin, self.config().plugins.contains(&plugin.name())),
            })
            .collect();
        // A former name an installed plugin lists is that plugin, not a missing one.
        let reached = |plugin: &PluginEntry, name: &PluginName| {
            plugin.name == name.as_str()
                || matches!(&plugin.state, PluginState::Installed(manifest) if manifest.former_names.contains(name))
        };
        let missing: Vec<&PluginName> = self
            .config()
            .plugins
            .iter()
            .filter(|name| !listed.iter().any(|plugin| reached(plugin, name)))
            .collect();
        listed.extend(missing.into_iter().map(|name| PluginEntry {
            name: name.to_string(),
            enabled: true,
            state: PluginState::NotInstalled,
            schemas: Vec::new(),
            starlark: None,
        }));
        listed.sort_by(|a, b| a.name.cmp(&b.name));
        PluginListReport { plugins: listed }
    }

    /// What is wrong with how the board holds each of `schemas`, those a
    /// plugin ships, as [`Board::problem`] finds it.
    pub(crate) fn problems(
        &self,
        reader: &mut Reader<'_>,
        schemas: &[(RecordType, Value)],
    ) -> Vec<SchemaProblem> {
        (schemas.iter())
            .filter_map(|(record_type, shipped)| self.problem(reader, record_type, shipped))
            .collect()
    }

    /// The problems among `schemas`, those a built-in plugin ships, that a
    /// call of the plugin outside a check replaces with a commit: a copy the
    /// board lacks, or one that differs and no newer Board stamped.
    pub(crate) fn stale_problems(
        &self,
        reader: &mut Reader<'_>,
        schemas: &[(RecordType, Value)],
    ) -> Vec<SchemaProblem> {
        (self.problems(reader, schemas).into_iter())
            .filter(|problem| {
                matches!(
                    problem.code,
                    Code::PluginSchemaMissing | Code::PluginSchemaDiffers
                )
            })
            .collect()
    }

    /// What is wrong with how the board holds `shipped`, the schema a
    /// plugin ships for `record_type`, as `plugin enable` would find it.
    pub(crate) fn problem(
        &self,
        reader: &mut Reader<'_>,
        record_type: &RecordType,
        shipped: &Value,
    ) -> Option<SchemaProblem> {
        let (code, newer) = match Self::held(reader, record_type, shipped, &self.running.version) {
            Ok(Held::Same(_) | Held::Linked) => return None,
            Ok(Held::Absent) => (Code::PluginSchemaMissing, None),
            Ok(Held::Newer(release)) => (Code::PluginSchemaNewer, Some(release)),
            Ok(Held::Annotated | Held::Other | Held::Unparsed(_)) => {
                (Code::PluginSchemaDiffers, None)
            }
            Err(error) => (error.code(), None),
        };
        Some(SchemaProblem {
            record_type: record_type.clone(),
            path: record_type.schema_path(),
            code,
            newer: newer.map(|release| release.to_string()),
        })
    }

    /// The plugins offering `capability`, when given, whose capabilities
    /// match every filter, among those [`Board::plugin_list`] lists.
    pub fn plugin_find(
        &self,
        capability: Option<&CapabilityName>,
        filters: &[MetaFilter],
    ) -> PluginFindReport {
        found(self.plugin_list(), capability, filters)
    }
}

mod needs;
mod resolve;
pub use resolve::{
    PLUGINS_DIR_VARIABLE, available_manifests, available_schemas, resolve_manifest,
    user_plugins_dir,
};
pub(crate) use resolve::{ResolvedPlugin, offered_of};
#[cfg(test)]
mod tests;
