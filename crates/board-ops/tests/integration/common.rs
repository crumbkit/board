//! Shared fixtures and helpers for `board-ops` integration tests.

use std::path::Path;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError, Plugins};
use board_plugin::{Environment, Manifest};
use board_validate::Schema;
use serde_json::{Value, json};

pub(super) struct BuiltInStub {
    name: &'static str,
    cap: &'static str,
    from: &'static str,
}

impl BuiltInStub {
    pub(super) const fn new(name: &'static str, cap: &'static str, from: &'static str) -> Self {
        Self { name, cap, from }
    }
}

impl Plugin for BuiltInStub {
    fn manifest(&self) -> Manifest {
        let raw = json!({
            "$type": "board/plugin-manifest/v1",
            "name": self.name,
            "capabilities": [{"name": self.cap}]
        });
        Manifest::built_in(raw, Schema::compile).unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        Vec::new()
    }

    fn call(&self, _: &dyn Host, _: &CapabilityName, _: Value) -> Result<Value, PluginError> {
        Ok(json!({"from": self.from}))
    }
}

static BUILT_IN_GREET_STUB: BuiltInStub = BuiltInStub::new("greet", "hi", "built-in");
pub(super) static BUILT_IN_GREET: [&dyn Plugin; 1] = [&BUILT_IN_GREET_STUB];

pub(super) fn write_file(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

pub(super) fn minimal_manifest(name: &str, cap: &str) -> String {
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "capabilities": [{"name": cap}]
    })
    .to_string()
}

pub(super) fn call_env() -> Plugins<'static> {
    Plugins {
        environment: Environment {
            path: Some("/usr/bin:/bin".into()),
            ..Environment::default()
        },
        cache: None,
        known: None,
    }
}
