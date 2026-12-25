//! `plugin list` and `plugin find` (docs/plugins.md, Finding plugins).

use std::path::{Path, PathBuf};

use board_model::{CapabilityName, Code, PluginName, RecordType};
use board_plugin::{
    DiscoveryError, Environment, Installed, Limits, Manifest, ManifestError, MetaFilter, Origin,
    installed,
};
use board_tree::Reader;
use serde_json::{Value, json};

use crate::types::Held;

pub use crate::call::CallFailed;
use crate::{Board, BuiltIn, KnownBoards};

/// Where plugins are installed, what they inherit and what a run may take.
#[derive(Clone, Debug, Default)]
pub struct Plugins<'a> {
    pub directory: Option<&'a Path>,
    pub environment: Environment,
    pub limits: Limits,
    /// Where a built-in plugin's queries keep the index.
    pub cache: Option<&'a Path>,
    /// The known boards, which a built-in plugin's `--personal` reads as
    /// the plugin's own `board` would; none names none.
    pub known: Option<&'a KnownBoards>,
    /// Whether a process plugin a nested call starts leads its own process
    /// group, as `board_plugin::Context::leads` says.
    pub leads: bool,
}

/// Every built-in, installed and enabled plugin, in name order.
#[derive(Debug)]
pub struct PluginListReport {
    pub plugins: Vec<PluginEntry>,
}

impl PluginListReport {
    /// The plugins built into Board and those in `plugins`, a plugins
    /// directory, as `plugin list` lists them where no board opens: each
    /// with `enabled` false and its shipped starlark code, in name order.
    pub fn unopened(built_in: BuiltIn, plugins: Option<&Path>) -> Result<Self, DiscoveryError> {
        let listed = (offered(built_in, plugins)?.into_iter())
            .map(|installed| entry(installed, false, Vec::new()))
            .collect();
        let mut report = Self { plugins: listed };
        report.coded(crate::starlark::shipped_codes(built_in));
        Ok(report)
    }

    /// Whether any plugin is broken or missing.
    pub fn degraded(&self) -> bool {
        self.plugins.iter().any(|plugin| plugin.code().is_some())
    }
}

#[derive(Debug)]
pub struct PluginEntry {
    /// The plugins directory's entry, or the name the board enables.
    pub name: String,
    /// The installed plugin that shares a built-in one's name.
    pub shadows: Option<PathBuf>,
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

    /// The warning `check` prints for an installed `plugin`, whose check
    /// runs beside a missing or different copy; `None` for any other
    /// problem.
    pub(crate) fn check_warning(&self, plugin: &PluginName) -> Option<String> {
        let (code, record_type) = (self.code.as_str(), &self.record_type);
        match self.code {
            Code::PluginSchemaMissing => Some(format!(
                "{code}: the board has no {record_type} schema, so its records are checked without one. Run `board plugin enable {plugin}` to write the schema"
            )),
            Code::PluginSchemaDiffers => Some(format!(
                "{code}: the board's {record_type} schema differs from the plugin's; records are checked against the board's copy. Run `board plugin enable {plugin}` to write the plugin's schema"
            )),
            _ => None,
        }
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
    BadManifest(ManifestError),
    NotInstalled,
    /// A board's own plugin, which has starlark code and no manifest.
    Starlark,
}

impl PluginEntry {
    pub fn code(&self) -> Option<Code> {
        if let Some(problem) = self.starlark.as_ref().and_then(|code| code.problem) {
            return Some(problem);
        }
        match &self.state {
            PluginState::Installed(_) if self.shadows.is_some() => Some(Code::PluginDuplicate),
            PluginState::Installed(_) => self.schemas.first().map(|problem| problem.code),
            PluginState::BadManifest(error) => Some(error.code()),
            PluginState::NotInstalled => Some(Code::PluginNotInstalled),
            PluginState::Starlark => None,
        }
    }
}

/// The installed plugins offering a matching capability, each holding only
/// what matched, in name order.
#[derive(Debug)]
pub struct PluginFindReport {
    pub plugins: Vec<Found>,
}

impl PluginFindReport {
    /// The plugins built into Board and those in `plugins` that offer
    /// `capability`, when given, and match every filter, as `plugin find`
    /// finds them where no board opens: each with `enabled` false.
    pub fn unopened(
        built_in: BuiltIn,
        plugins: Option<&Path>,
        capability: Option<&CapabilityName>,
        filters: &[MetaFilter],
    ) -> Result<Self, DiscoveryError> {
        let listed = PluginListReport::unopened(built_in, plugins)?;
        Ok(found(listed, capability, filters))
    }
}

#[derive(Debug)]
pub struct Found {
    pub manifest: Manifest,
    pub enabled: bool,
}

/// The plugins built into Board, then those in `plugins`, a plugins
/// directory, in name order. An installed plugin named like a built-in one
/// is left out, and the built-in one records its directory.
pub(crate) fn offered(
    built_in: BuiltIn,
    plugins: Option<&Path>,
) -> Result<Vec<Installed>, DiscoveryError> {
    let mut offered: Vec<Installed> = (built_in.0.iter().enumerate())
        .map(|(index, plugin)| board_plugin::built_in(index, plugin.manifest(), &plugin.schemas()))
        .collect();
    let installed = match plugins {
        Some(plugins) => installed(plugins)?,
        None => Vec::new(),
    };
    for plugin in installed {
        let same = offered.iter_mut().find(|same| same.name == plugin.name);
        match (same.map(|same| &mut same.origin), &plugin.origin) {
            (Some(Origin::BuiltIn { shadows, .. }), Origin::Directory(directory)) => {
                *shadows = Some(directory.clone());
            }
            _ => offered.push(plugin),
        }
    }
    offered.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(offered)
}

/// `installed` as `plugin list` lists it, with `enabled` and the
/// `schemas` the board lacks or holds differently.
fn entry(installed: Installed, enabled: bool, schemas: Vec<SchemaProblem>) -> PluginEntry {
    PluginEntry {
        enabled,
        name: installed.name,
        shadows: installed.origin.shadows().map(Path::to_path_buf),
        state: match installed.manifest {
            Ok(manifest) => PluginState::Installed(Box::new(manifest)),
            Err(error) => PluginState::BadManifest(error),
        },
        schemas,
        starlark: None,
    }
}

/// The plugins of `listed` whose capabilities offer `capability`, when
/// given, and match every filter. A broken plugin, and a built-in one
/// installed again, offers nothing.
fn found(
    listed: PluginListReport,
    capability: Option<&CapabilityName>,
    filters: &[MetaFilter],
) -> PluginFindReport {
    let found = (listed.plugins.into_iter())
        .filter(|plugin| plugin.shadows.is_none())
        .filter_map(|plugin| match plugin.state {
            PluginState::Installed(mut manifest) => {
                manifest.retain(capability, filters);
                (!manifest.capabilities.is_empty()).then_some(Found {
                    manifest: *manifest,
                    enabled: plugin.enabled,
                })
            }
            PluginState::BadManifest(_) | PluginState::NotInstalled | PluginState::Starlark => None,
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
    /// The plugins built into this board's Board, then those in `plugins`,
    /// in name order, as the free function `offered` lists them.
    pub(crate) fn offered(&self, plugins: Option<&Path>) -> Result<Vec<Installed>, DiscoveryError> {
        offered(self.built_in, plugins)
    }

    /// The plugins built into Board and those in `plugins`, a plugins
    /// directory; `None` when there is none, as without a home directory.
    /// Each lists as [`PluginListReport::unopened`] lists it, marked
    /// enabled when the board enables it, and an enabled plugin that is
    /// neither is added.
    pub fn plugin_list(&self, plugins: Option<&Path>) -> Result<PluginListReport, DiscoveryError> {
        let enabled = &self.config().plugins;
        let installed = self.offered(plugins)?;
        let reader = &mut self.repository().reader();
        let mut listed: Vec<PluginEntry> = installed
            .into_iter()
            .map(|installed| {
                let enabled = match &installed.manifest {
                    Ok(manifest) => manifest.enabling(enabled).is_some(),
                    Err(_) => enabled.iter().any(|name| name.as_str() == installed.name),
                };
                let schemas = if enabled {
                    self.problems(reader, &installed.schemas)
                } else {
                    Vec::new()
                };
                entry(installed, enabled, schemas)
            })
            .collect();
        // A former name an installed plugin lists is that plugin, not a missing one.
        let reached = |plugin: &PluginEntry, name: &PluginName| {
            plugin.name == name.as_str()
                || matches!(&plugin.state, PluginState::Installed(manifest) if manifest.former_names.contains(name))
        };
        let missing: Vec<&PluginName> = enabled
            .iter()
            .filter(|name| !listed.iter().any(|plugin| reached(plugin, name)))
            .collect();
        listed.extend(missing.into_iter().map(|name| PluginEntry {
            name: name.to_string(),
            shadows: None,
            enabled: true,
            state: PluginState::NotInstalled,
            schemas: Vec::new(),
            starlark: None,
        }));
        listed.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(PluginListReport { plugins: listed })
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
    /// match every filter, among those [`Board::plugin_list`] lists. A
    /// broken plugin, and a built-in one installed again, offers nothing.
    pub fn plugin_find(
        &self,
        plugins: Option<&Path>,
        capability: Option<&CapabilityName>,
        filters: &[MetaFilter],
    ) -> Result<PluginFindReport, DiscoveryError> {
        Ok(found(self.plugin_list(plugins)?, capability, filters))
    }
}

mod needs;
#[cfg(test)]
mod tests;
