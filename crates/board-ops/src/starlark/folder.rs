//! A plugin shipped as a folder, `plugins/<name>/` (docs/plugins/starlark.md,
//! Shipped folders): its `plugin.json`, the schema of each type it lists,
//! and its `main.star` when it offers capabilities, which board-plugins'
//! build script embeds in the binary.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use board_model::{CapabilityName, RecordType, parse_json};
use board_plugin::Manifest;
use board_validate::Schema;
use serde_json::{Map, Value};

use super::load::Shipped;
use super::run::{Offered, run_shipped};
use crate::{Host, Plugin, PluginError};

pub(super) struct Cache<K, V>(OnceLock<RwLock<HashMap<K, V>>>);

impl<K: Eq + Hash, V: Clone> Cache<K, V> {
    pub(super) const fn new() -> Self {
        Self(OnceLock::new())
    }

    pub(super) fn get_or_init(&self, key: K, build: impl FnOnce() -> V) -> V {
        let lock = self.0.get_or_init(RwLock::default);
        let map = lock.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(hit) = map.get(&key) {
            return hit.clone();
        }
        drop(map);
        let value = build();
        let mut map = lock.write().unwrap_or_else(PoisonError::into_inner);
        map.entry(key).or_insert(value).clone()
    }
}

pub(super) type SliceKey = (usize, usize);
type Schemas = Arc<[(RecordType, Value)]>;
static MANIFESTS: Cache<SliceKey, Arc<Manifest>> = Cache::new();
static SCHEMAS: Cache<SliceKey, Schemas> = Cache::new();

/// A shipped folder: its manifest's text, each type it lists with its
/// schema's text, and its starlark code when it offers capabilities.
#[derive(Debug)]
pub struct Folder {
    pub manifest: &'static str,
    pub schemas: &'static [(&'static str, &'static str)],
    pub code: Option<&'static Shipped>,
}

impl Folder {
    fn cached_manifest(&self) -> Arc<Manifest> {
        let key = (self.manifest.as_ptr() as usize, self.manifest.len());
        MANIFESTS.get_or_init(key, || {
            let value = parse_json(self.manifest.as_bytes()).expect("the build script read it");
            Arc::new(
                Manifest::built_in(value, Schema::later)
                    .expect("board-plugins' tests read every manifest"),
            )
        })
    }
}

impl Plugin for Folder {
    fn manifest(&self) -> Manifest {
        (*self.cached_manifest()).clone()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let key = (self.schemas.as_ptr() as usize, self.schemas.len());
        SCHEMAS
            .get_or_init(key, || {
                (self.schemas.iter())
                    .filter_map(|(t, s)| Some((t.parse().ok()?, parse_json(s.as_bytes()).ok()?)))
                    .collect()
            })
            .to_vec()
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        let manifest = self.cached_manifest();
        let Some(code) = self.code else {
            return Err(PluginError {
                code: format!("{}::run::no_code", manifest.name),
                message: format!(
                    "{} ships no main.star, so it runs no capability {capability}",
                    manifest.name
                ),
                fields: Map::new(),
                hint: None,
            });
        };
        let found = (manifest.capabilities.iter()).find(|offered| offered.name == *capability);
        let offered = Offered {
            timeout: found.and_then(|offered| offered.timeout),
            output: found.map(|offered| &offered.output),
            programs: Some(&manifest.programs),
        };
        run_shipped(host, code, (capability.as_str(), &input), offered)
    }

    fn starlark(&self) -> Option<&'static Shipped> {
        self.code
    }
}

#[cfg(test)]
mod tests;
