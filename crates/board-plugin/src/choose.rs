//! Choosing the plugin and capability a call names (docs/plugins.md,
//! Finding plugins).

use board_model::{CapabilityName, PluginName, RecordType};
use serde_json::Value;

use crate::call::{CallError, Target};
use crate::former;
use crate::manifest::{Capability, Manifest};

/// A plugin built into Board.
#[derive(Debug)]
pub struct Installed {
    /// Its place in the caller's list of built-in plugins.
    pub index: usize,
    pub manifest: Manifest,
    /// Each type the manifest declares and the schema the plugin ships for
    /// it, in the manifest's order.
    pub schemas: Vec<(RecordType, Value)>,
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
        index,
        manifest,
        schemas,
    }
}

/// The plugin and capability a call runs.
#[derive(Debug)]
pub struct Chosen {
    /// Its place in the caller's list of built-in plugins.
    pub index: usize,
    pub manifest: Manifest,
    /// Each type the plugin ships and its schema, as `Installed` holds them.
    pub schemas: Vec<(RecordType, Value)>,
    capability: usize,
    /// What the call printed beside its output: each former name that
    /// reached the plugin, as `board::plugin::former_name` lines.
    pub warnings: Vec<String>,
}

impl Chosen {
    pub fn capability(&self) -> &Capability {
        &self.manifest.capabilities[self.capability]
    }
}

/// The built-in plugin and capability `target` names, which the board
/// must enable. By capability alone, exactly one enabled plugin may offer it.
pub fn choose(
    installed: Vec<Installed>,
    enabled: &[PluginName],
    target: &Target,
) -> Result<Chosen, CallError> {
    let offered = |manifest: &Manifest, name: &CapabilityName| {
        manifest
            .capabilities
            .iter()
            .position(|capability| capability.name == *name)
    };
    match target {
        Target::Named { plugin, capability } => {
            let (found, renamed) = former::named(installed, plugin, capability)?;
            let manifest = found.manifest;
            let index = offered(&manifest, capability).ok_or_else(|| {
                let (name, capability) = (manifest.name.clone(), capability.clone());
                let offered = (manifest.capabilities.iter())
                    .map(|offered| offered.name.clone())
                    .collect();
                let removed = (manifest.removed.iter())
                    .find(|gone| gone.former == *plugin && gone.capabilities.contains(&capability));
                match removed {
                    Some(gone) => CallError::Removed {
                        plugin: name,
                        capability,
                        gone: Box::new(gone.clone()),
                        offered,
                    },
                    None => CallError::NoCapability {
                        plugin: name,
                        capability,
                        offered,
                    },
                }
            })?;
            let Some(entry) = manifest.enabling(enabled) else {
                return Err(CallError::NotEnabled {
                    plugin: manifest.name,
                });
            };
            let mut chosen = Chosen {
                index: found.index,
                manifest,
                schemas: found.schemas,
                capability: index,
                warnings: Vec::new(),
            };
            chosen.warnings = former::warnings(&chosen, renamed.then_some(plugin), entry);
            Ok(chosen)
        }
        Target::Capability(capability) => {
            let nearest = nearest(
                capability,
                installed.iter().map(|installed| &installed.manifest),
            );
            let (on, off): (Vec<_>, Vec<_>) = installed
                .into_iter()
                .filter_map(|installed| {
                    let index = offered(&installed.manifest, capability)?;
                    Some(Chosen {
                        index: installed.index,
                        manifest: installed.manifest,
                        schemas: installed.schemas,
                        capability: index,
                        warnings: Vec::new(),
                    })
                })
                .partition(|chosen| chosen.manifest.enabling(enabled).is_some());
            let mut on = on.into_iter();
            match (on.next(), on.next(), off.into_iter().next()) {
                (Some(mut chosen), None, _) => {
                    if let Some(entry) = chosen.manifest.enabling(enabled) {
                        chosen.warnings = former::warnings(&chosen, None, entry);
                    }
                    Ok(chosen)
                }
                (Some(first), Some(second), _) => Err(CallError::Ambiguous {
                    capability: capability.clone(),
                    plugins: [first, second]
                        .into_iter()
                        .chain(on)
                        .map(|chosen| chosen.manifest.name)
                        .collect(),
                }),
                (None, _, Some(installed)) => Err(CallError::NotEnabled {
                    plugin: installed.manifest.name,
                }),
                (None, _, None) => Err(CallError::NotOffered {
                    capability: capability.clone(),
                    nearest,
                }),
            }
        }
    }
}

/// The capability of a built-in plugin whose name is nearest `capability`,
/// within two edits and fewer edits than `capability` has letters.
pub(crate) fn nearest<'a>(
    capability: &CapabilityName,
    manifests: impl Iterator<Item = &'a Manifest>,
) -> Option<CapabilityName> {
    let wanted = capability.as_str();
    manifests
        .flat_map(|manifest| &manifest.capabilities)
        .map(|offered| {
            (
                strsim::levenshtein(wanted, offered.name.as_str()),
                &offered.name,
            )
        })
        .filter(|(distance, _)| *distance <= 2 && *distance < wanted.len())
        .min()
        .map(|(_, name)| name.clone())
}
