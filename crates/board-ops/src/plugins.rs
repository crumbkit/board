//! `plugin list` and `plugin find` (docs/plugins.md, Finding plugins).

use std::path::{Path, PathBuf};

use board_model::{CapabilityName, Code, Fields, PluginName, RecordType, Refusal};
use board_plugin::{
    CallError, DiscoveryError, Environment, Installed, Limits, Manifest, ManifestError, MetaFilter,
    Origin, installed,
};
use board_tree::Reader;
use serde_json::Value;

use crate::types::Held;
use crate::{Board, BuiltIn, KnownBoards, Signing};

/// Where plugins are installed, what they inherit and what a run may take.
#[derive(Clone, Debug, Default)]
pub struct Plugins<'a> {
    pub directory: Option<&'a Path>,
    pub environment: Environment,
    pub limits: Limits,
    /// Where a built-in plugin's queries keep the index.
    pub cache: Option<&'a Path>,
    /// The known boards, which a built-in plugin's `--personal` and
    /// `decide` read as the plugin's own `board` would; none names none.
    pub known: Option<&'a KnownBoards>,
    /// How the owner's approval of a built-in plugin's decide is checked.
    pub signing: Signing,
    /// Whether a process plugin a nested call starts leads its own process
    /// group, as `board_plugin::Context::leads` says.
    pub leads: bool,
}

/// A call that failed: the plugin's or Board's refusal.
#[derive(Debug, thiserror::Error)]
pub enum CallFailed {
    #[error(
        "the {plugin} plugin ships {} {}, and the board does not hold the same schema at {}",
        problem.record_type,
        shipped.as_ref().map_or_else(|| "built into Board".to_owned(), |shipped| format!("at {}", shipped.display())),
        problem.path
    )]
    Schema {
        plugin: PluginName,
        shipped: Option<PathBuf>,
        problem: Box<SchemaProblem>,
    },
    #[error("{}", crate::checkout::Refused::ProcessPlugin(.plugin).refusal().message)]
    AtCheckout { plugin: PluginName },
    #[error(transparent)]
    Call {
        #[from]
        source: CallError,
    },
}

impl CallFailed {
    /// This failure as Board reports it: Board's code or the
    /// plugin's own, with the end of the plugin's stderr when it ran.
    pub fn refusal(&self) -> Refusal {
        match self {
            Self::Schema {
                plugin, problem, ..
            } => Refusal::new(
                problem.code,
                self,
                &Fields {
                    plugin: Some(plugin.clone()),
                    record_type: Some(problem.record_type.clone()),
                    schema: Some(problem.path.clone()),
                    ..Fields::default()
                },
            ),
            Self::AtCheckout { plugin } => {
                *crate::checkout::Refused::ProcessPlugin(plugin).refusal()
            }
            Self::Call { source } => source.refusal(),
        }
    }
}

/// Every built-in and installed plugin, and every enabled one that is
/// neither, in name order.
#[derive(Debug)]
pub struct PluginListReport {
    pub plugins: Vec<PluginEntry>,
}

impl PluginListReport {
    /// The plugins built into Board and those in `plugins`, a plugins
    /// directory, as `plugin list` lists them where no board opens: each
    /// with `enabled` false, in name order, and each shipped plugin's
    /// starlark code in the owner tier, as a fresh board lists it.
    pub fn unopened(built_in: BuiltIn, plugins: Option<&Path>) -> Result<Self, DiscoveryError> {
        let listed = (offered(built_in, plugins)?.into_iter())
            .map(|installed| entry(installed, false, Vec::new()))
            .collect();
        let mut report = Self { plugins: listed };
        let shipped = (built_in.0.iter())
            .filter_map(|plugin| plugin.starlark())
            .map(|shipped| crate::starlark::Coded {
                name: shipped.plugin.to_owned(),
                origin: crate::starlark::CodeOrigin::Shipped,
                tier: Some(board_plugin_code::Tier::Owner),
                blob: Some(board_tree::default_blob_id(shipped.source.as_bytes()).to_string()),
                customises: Some(shipped.plugin.to_owned()),
                problem: None,
            })
            .collect();
        report.coded(shipped);
        Ok(report)
    }

    /// Adds what `codes` says of each plugin's starlark code: its tier and
    /// blob on the plugin it belongs to, and an entry for each plugin the
    /// board holds that Board does not ship, in name order.
    pub fn coded(&mut self, codes: Vec<crate::starlark::Coded>) {
        for coded in codes {
            let problem = (coded.problem.as_ref()).and_then(|refusal| match refusal.code {
                board_model::RefusalCode::Board(code) => Some(code),
                board_model::RefusalCode::Plugin(_) => None,
            });
            let starlark = Starlark {
                tier: coded.tier,
                blob: coded.blob,
                problem,
            };
            match self
                .plugins
                .iter_mut()
                .find(|plugin| plugin.name == coded.name)
            {
                Some(plugin) => plugin.starlark = Some(starlark),
                None => self.plugins.push(PluginEntry {
                    name: coded.name,
                    shadows: None,
                    enabled: false,
                    state: PluginState::Starlark,
                    schemas: Vec::new(),
                    starlark: Some(starlark),
                }),
            }
        }
        self.plugins.sort_by(|a, b| a.name.cmp(&b.name));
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
    pub starlark: Option<Starlark>,
}

/// A plugin's starlark code as `plugin list` shows it.
#[derive(Debug)]
pub struct Starlark {
    /// The tier it runs in; none when it cannot be read.
    pub tier: Option<board_plugin_code::Tier>,
    /// The blob of its source: the board's copy, else the shipped source.
    pub blob: Option<String>,
    /// Why it cannot be read.
    pub problem: Option<Code>,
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
    /// Whether a call still runs: the board's copy is a newer Board's, which
    /// the call runs against with a warning.
    pub fn warns(&self) -> bool {
        self.code == Code::PluginSchemaNewer
    }

    /// The warning a call that runs anyway prints, for `plugin`.
    pub(crate) fn warning(&self, plugin: &PluginName) -> String {
        format!(
            "{}: the board holds the {plugin} plugin's {} at {} as Board {} wrote it, which is newer than this Board, so the call ran against the board's copy; run `board upgrade check`, which prints the step that installs the newer Board",
            self.code.as_str(),
            self.record_type,
            self.path,
            self.newer.as_deref().unwrap_or("a newer release"),
        )
    }
}

#[derive(Debug)]
pub enum PluginState {
    Installed(Manifest),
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
            Ok(manifest) => PluginState::Installed(manifest),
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
                    manifest,
                    enabled: plugin.enabled,
                })
            }
            PluginState::BadManifest(_) | PluginState::NotInstalled | PluginState::Starlark => None,
        })
        .collect();
    PluginFindReport { plugins: found }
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
                    self.problems(reader, &installed.origin, &installed.schemas)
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

    /// What is wrong with how the board holds each of `schemas`, those the
    /// plugin at `origin` ships, as [`Board::problem`] finds it. A schema
    /// the board lacks is no problem when it holds the other type of the
    /// pair a built-in plugin's [`crate::Plugin::renamed_types`] names.
    pub(crate) fn problems(
        &self,
        reader: &mut Reader<'_>,
        origin: &Origin,
        schemas: &[(RecordType, Value)],
    ) -> Vec<SchemaProblem> {
        let renamed = match origin {
            Origin::BuiltIn { index, .. } => {
                (self.built_in.0.get(*index)).map_or(&[][..], |plugin| plugin.renamed_types())
            }
            Origin::Directory(_) => &[],
        };
        let mut problems: Vec<SchemaProblem> = (schemas.iter())
            .filter_map(|(record_type, shipped)| self.problem(reader, record_type, shipped))
            .collect();
        let flagged: Vec<String> = (problems.iter())
            .map(|problem| problem.record_type.as_str().to_owned())
            .collect();
        let twin = |name: &str| {
            (renamed.iter()).find_map(|&(old, new)| match name {
                _ if name == old => Some(new),
                _ if name == new => Some(old),
                _ => None,
            })
        };
        problems.retain(|problem| {
            !(problem.code == Code::PluginSchemaMissing
                && twin(problem.record_type.as_str())
                    .is_some_and(|twin| !flagged.iter().any(|name| name == twin)))
        });
        problems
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

#[cfg(test)]
mod tests;
