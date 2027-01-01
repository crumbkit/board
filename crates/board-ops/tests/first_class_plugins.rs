//! User-global and board-local Starlark folder plugins in `board-ops`:
//! path resolution, 3-layer precedence, implicit board-local enablement,
//! sibling `.star` modules, and security boundaries.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use board_model::{CapabilityName, Code, PluginName, RecordType};
use board_ops::{
    Board, BuiltIn, Host, PLUGINS_DIR_VARIABLE, Plugin, PluginError, PluginListReport, Plugins,
    user_plugins_dir,
};
use board_plugin::{Environment, Manifest, Target};
use board_scenario::{Item, Scenario};
use board_validate::Schema;
use serde_json::{Value, json};

struct BuiltInStub;

impl Plugin for BuiltInStub {
    fn manifest(&self) -> Manifest {
        let raw = json!({
            "$type": "board/plugin-manifest/v1",
            "name": "greet",
            "capabilities": [{"name": "hi"}]
        });
        Manifest::built_in(raw, Schema::compile).unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        Vec::new()
    }

    fn call(&self, _: &dyn Host, _: &CapabilityName, _: Value) -> Result<Value, PluginError> {
        Ok(json!({"from": "built-in"}))
    }
}

static BUILT_IN_GREET: [&dyn Plugin; 1] = [&BuiltInStub];

fn write_file(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

fn minimal_manifest(name: &str, cap: &str) -> String {
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "capabilities": [{"name": cap}]
    })
    .to_string()
}

fn call_env() -> Plugins<'static> {
    Plugins {
        environment: Environment {
            path: Some("/usr/bin:/bin".into()),
            ..Environment::default()
        },
        cache: None,
        known: None,
    }
}

#[test]
fn user_plugins_dir_follows_env_precedence_and_empty_disables() {
    let env_with = |pairs: &[(&str, &str)], config: Option<&str>, home: Option<&str>| Environment {
        config: config.map(OsString::from),
        home: home.map(OsString::from),
        inherited: pairs
            .iter()
            .map(|(k, v)| (OsString::from(*k), OsString::from(*v)))
            .collect(),
        ..Environment::default()
    };

    // BOARD_PLUGINS_DIR non-empty overrides XDG_CONFIG_HOME and HOME.
    let env = env_with(
        &[(PLUGINS_DIR_VARIABLE, "/custom/plugins")],
        Some("/xdg"),
        Some("/home/u"),
    );
    assert_eq!(
        user_plugins_dir(&env, Some(Path::new("/fallback"))),
        Some(PathBuf::from("/custom/plugins"))
    );

    // BOARD_PLUGINS_DIR="" explicitly disables user-global plugins.
    let env = env_with(&[(PLUGINS_DIR_VARIABLE, "")], Some("/xdg"), Some("/home/u"));
    assert_eq!(user_plugins_dir(&env, Some(Path::new("/fallback"))), None);

    // XDG_CONFIG_HOME non-empty overrides HOME.
    let env = env_with(&[], Some("/xdg"), Some("/home/u"));
    assert_eq!(
        user_plugins_dir(&env, Some(Path::new("/fallback"))),
        Some(PathBuf::from("/xdg/board/plugins"))
    );

    // Empty or relative XDG_CONFIG_HOME falls back to HOME/.config/board/plugins.
    let env = env_with(&[], Some(""), Some("/home/u"));
    assert_eq!(
        user_plugins_dir(&env, None),
        Some(PathBuf::from("/home/u/.config/board/plugins"))
    );
    let env = env_with(&[], Some("relative/xdg"), Some("/home/u"));
    assert_eq!(
        user_plugins_dir(&env, None),
        Some(PathBuf::from("/home/u/.config/board/plugins"))
    );

    // Nothing set -> None (isolated test fixture).
    assert_eq!(user_plugins_dir(&Environment::default(), None), None);
}

#[test]
fn three_layer_precedence_board_local_over_user_global_over_built_in() {
    let scenario = Scenario::board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["greet"]}"#),
    );
    let user_dir = tempfile::tempdir().unwrap();
    let target: Target = "greet.hi".parse().unwrap();

    // Layer 3: built-in alone.
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.build_in(&BUILT_IN_GREET);
    board.with_user_plugins(Some(user_dir.path().to_path_buf()));
    let out = board.call(&target, b"{}", &call_env()).unwrap().output;
    assert_eq!(out, json!({"from": "built-in"}));

    // Layer 2: user-global overrides built-in.
    let ug = user_dir.path().join("greet");
    write_file(&ug.join("plugin.json"), &minimal_manifest("greet", "hi"));
    write_file(
        &ug.join("main.star"),
        "def hi(input):\n    return {\"from\": \"user-global\"}\n",
    );
    let out = board.call(&target, b"{}", &call_env()).unwrap().output;
    assert_eq!(out, json!({"from": "user-global"}));

    // Layer 1: board-local overrides both user-global and built-in.
    let bl = scenario.workdir().join("plugins/greet");
    write_file(&bl.join("plugin.json"), &minimal_manifest("greet", "hi"));
    write_file(&bl.join("helper.star"), "TAG = \"board-local\"\n");
    write_file(
        &bl.join("main.star"),
        "load(\"helper.star\", \"TAG\")\ndef hi(input):\n    return {\"from\": TAG}\n",
    );
    let out = board.call(&target, b"{}", &call_env()).unwrap().output;
    assert_eq!(out, json!({"from": "board-local"}));
}

#[test]
fn board_local_plugin_is_implicitly_enabled_and_refuses_programs() {
    let scenario = Scenario::board();
    let bl = scenario.workdir().join("plugins/my-view");
    write_file(
        &bl.join("plugin.json"),
        &minimal_manifest("my-view", "summary"),
    );
    write_file(
        &bl.join("main.star"),
        "def summary(input):\n    return {\"ok\": True}\n",
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    // Not in .board/board.json, yet immediately callable and aliased!
    assert_eq!(board.config().plugins.len(), 0);
    assert!(board.aliases().iter().any(|m| m.name.as_str() == "my-view"));
    let target: Target = "my-view.summary".parse().unwrap();
    let out = board.call(&target, b"{}", &call_env()).unwrap().output;
    assert_eq!(out, json!({"ok": true}));

    // Board-local plugin declaring `programs` is refused on call, enable, and list.
    let evil = scenario.workdir().join("plugins/evil");
    write_file(
        &evil.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "evil",
            "capabilities": [{"name": "run"}],
            "programs": {"echo": {"program": "echo", "args": ["nope"]}}
        })
        .to_string(),
    );
    write_file(&evil.join("main.star"), "def run(input):\n    return {}\n");

    let err = board
        .call(&"evil.run".parse().unwrap(), b"{}", &call_env())
        .unwrap_err();
    let refusal = err.refusal();
    assert_eq!(refusal.code.as_str(), Code::PluginBadManifest.as_str());
    assert!(
        refusal.message.contains("may not declare `programs`"),
        "{}",
        refusal.message
    );

    let enable_err = board
        .plugin_enable(None, &"evil".parse::<PluginName>().unwrap(), &[])
        .unwrap_err();
    assert_eq!(enable_err.code(), Code::PluginBadManifest);

    let listed = board.plugin_list();
    let entry = listed.plugins.iter().find(|p| p.name == "evil").unwrap();
    assert_eq!(entry.code(), Some(Code::PluginBadManifest));
    assert!(listed.degraded());
}

#[test]
fn user_global_plugin_enables_schemas_runs_programs_and_appears_unopened() {
    let user_dir = tempfile::tempdir().unwrap();
    let dir = user_dir.path().join("runner");
    write_file(
        &dir.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "runner",
            "types": ["runner/item/v1"],
            "capabilities": [{"name": "echo"}],
            "programs": {
                "say": {
                    "program": "echo",
                    "args": ["hello-from-program"]
                }
            }
        })
        .to_string(),
    );
    write_file(
        &dir.join("types/runner/item/v1.schema.json"),
        r#"{"type": "object", "properties": {"label": {"type": "string"}}}"#,
    );
    write_file(
        &dir.join("main.star"),
        "def echo(input):\n    out, err = board.run(programs.say)\n    if err != None:\n        refuse(\"runner::run::failed\", err[\"message\"])\n    return {\"stdout\": out[\"stdout\"].strip()}\n",
    );

    // Unopened list includes user-global plugins.
    let unopened = PluginListReport::unopened_with(BuiltIn::default(), Some(user_dir.path()));
    assert!(unopened.plugins.iter().any(|p| p.name == "runner"));

    // Enable writes shipped schema and adds to .board/board.json.
    let scenario = Scenario::board();
    scenario.identified();
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.with_user_plugins(Some(user_dir.path().to_path_buf()));
    let runner: PluginName = "runner".parse().unwrap();
    board.plugin_enable(None, &runner, &[]).unwrap();
    assert!(
        scenario
            .workdir()
            .join(".board/types/runner/item/v1.schema.json")
            .is_file()
    );

    // Reopen and call: runs the declared program cleanly!
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.with_user_plugins(Some(user_dir.path().to_path_buf()));
    let out = board
        .call(&"runner.echo".parse().unwrap(), b"{}", &call_env())
        .unwrap()
        .output;
    assert_eq!(out, json!({"stdout": "hello-from-program"}));
}
