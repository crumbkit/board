//! Security, precedence, refusal, and symlink confinement tests for
//! first-class Starlark folder plugins (`f1`, `f2`, `f3`, `f6`, `f8`).
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::os::unix::fs::symlink;
use std::path::Path;

use board_model::{CapabilityName, Code, PluginName, RecordType};
use board_ops::{Board, Host, Plugin, PluginError, PluginListReport, Plugins};
use board_plugin::{Environment, Manifest, Target};
use board_scenario::{Item, Scenario};
use board_validate::Schema;
use serde_json::{Value, json};

struct BuiltInStub {
    name: &'static str,
    cap: &'static str,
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
        Ok(json!({"from": format!("built-in-{}", self.name)}))
    }
}

static BUILT_IN_TASKS: BuiltInStub = BuiltInStub {
    name: "tasks",
    cap: "open",
};
static BUILT_IN_LINT: BuiltInStub = BuiltInStub {
    name: "lint",
    cap: "check",
};
static BUILT_INS: [&dyn Plugin; 2] = [&BUILT_IN_TASKS, &BUILT_IN_LINT];

fn write_file(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

fn manifest_json(name: &str, cap: &str) -> String {
    json!({"$type": "board/plugin-manifest/v1", "name": name, "capabilities": [{"name": cap}]})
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
fn board_local_symlinks_are_refused_and_never_read_or_committed() {
    let outside = tempfile::tempdir().unwrap();
    let secret_schema = outside.path().join("secret.schema.json");
    write_file(&secret_schema, r#"{"type": "object", "title": "SECRET"}"#);
    let secret_manifest = outside.path().join("secret.plugin.json");
    write_file(&secret_manifest, &manifest_json("sym-manifest", "hi"));
    let secret_star = outside.path().join("secret.star");
    write_file(
        &secret_star,
        "def hi(input):\n    return {\"leaked\": True}\n",
    );

    let scenario = Scenario::board();
    scenario.identified();

    // 1. Symlinked schema file in BoardLocal is refused and never written to .board/types/.
    let linked_schema = scenario.workdir().join("plugins/sym-schema");
    write_file(
        &linked_schema.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "sym-schema",
            "types": ["sym-schema/item/v1"],
            "capabilities": [{"name": "hi"}]
        })
        .to_string(),
    );
    write_file(&linked_schema.join("main.star"), "def hi(i): return {}\n");
    std::fs::create_dir_all(linked_schema.join("types/sym-schema/item")).unwrap();
    symlink(
        &secret_schema,
        linked_schema.join("types/sym-schema/item/v1.schema.json"),
    )
    .unwrap();

    // 2. Symlinked manifest in BoardLocal is refused.
    let linked_manifest = scenario.workdir().join("plugins/sym-manifest");
    std::fs::create_dir_all(&linked_manifest).unwrap();
    symlink(&secret_manifest, linked_manifest.join("plugin.json")).unwrap();
    write_file(&linked_manifest.join("main.star"), "def hi(i): return {}\n");

    // 3. Symlinked main.star in BoardLocal is refused.
    let linked_entry = scenario.workdir().join("plugins/sym-main");
    write_file(
        &linked_entry.join("plugin.json"),
        &manifest_json("sym-main", "hi"),
    );
    symlink(&secret_star, linked_entry.join("main.star")).unwrap();

    // 4. Symlinked sibling .star in BoardLocal is refused.
    let linked_sibling = scenario.workdir().join("plugins/sym-sib");
    write_file(
        &linked_sibling.join("plugin.json"),
        &manifest_json("sym-sib", "hi"),
    );
    write_file(&linked_sibling.join("main.star"), "def hi(i): return {}\n");
    symlink(&secret_star, linked_sibling.join("helper.star")).unwrap();

    let board = Board::open(scenario.workdir(), None).unwrap();
    for name in ["sym-schema", "sym-manifest", "sym-main", "sym-sib"] {
        let target: Target = format!("{name}.hi").parse().unwrap();
        let err = board.call(&target, b"{}", &call_env()).unwrap_err();
        assert_eq!(
            err.refusal().code.as_str(),
            Code::PluginBadManifest.as_str(),
            "{name}: {}",
            err.refusal().message
        );
        let enable_err = board
            .plugin_enable(None, &name.parse::<PluginName>().unwrap(), &[])
            .unwrap_err();
        assert_eq!(enable_err.code(), Code::PluginBadManifest, "{name}");
    }
    assert!(
        !scenario
            .workdir()
            .join(".board/types/sym-schema/item/v1.schema.json")
            .exists(),
        "symlinked schema must never be committed to .board/types/"
    );
}

#[test]
fn user_global_allows_symlinked_dotfiles_root_and_rejects_escaping_file_symlinks() {
    let dotfiles = tempfile::tempdir().unwrap();
    let real_plugins = dotfiles.path().join("board/plugins");
    let dot_plugin = real_plugins.join("dot-ok");
    write_file(
        &dot_plugin.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "dot-ok",
            "types": ["dot-ok/note/v1"],
            "capabilities": [{"name": "hi"}]
        })
        .to_string(),
    );
    write_file(
        &dot_plugin.join("types/dot-ok/note/v1.schema.json"),
        r#"{"type": "object"}"#,
    );
    write_file(
        &dot_plugin.join("main.star"),
        "def hi(i): return {\"via\": \"dotfiles\"}\n",
    );

    // An escaping symlink inside a dotfiles plugin is refused.
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.schema.json");
    write_file(&secret, r#"{"type": "object"}"#);
    let dot_escape = real_plugins.join("dot-escape");
    write_file(
        &dot_escape.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "dot-escape",
            "types": ["dot-escape/note/v1"],
            "capabilities": [{"name": "hi"}]
        })
        .to_string(),
    );
    write_file(&dot_escape.join("main.star"), "def hi(i): return {}\n");
    std::fs::create_dir_all(dot_escape.join("types/dot-escape/note")).unwrap();
    symlink(
        &secret,
        dot_escape.join("types/dot-escape/note/v1.schema.json"),
    )
    .unwrap();

    // Symlink ~/.config/board/plugins -> dotfiles/board/plugins.
    let config_dir = tempfile::tempdir().unwrap();
    let linked_root = config_dir.path().join("board/plugins");
    std::fs::create_dir_all(linked_root.parent().unwrap()).unwrap();
    symlink(&real_plugins, &linked_root).unwrap();

    let scenario = Scenario::board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["dot-ok", "dot-escape"]}"#),
    );
    scenario.identified();
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.with_user_plugins(Some(linked_root));

    let out = board
        .call(&"dot-ok.hi".parse().unwrap(), b"{}", &call_env())
        .unwrap()
        .output;
    assert_eq!(out, json!({"via": "dotfiles"}));

    let err = board
        .call(&"dot-escape.hi".parse().unwrap(), b"{}", &call_env())
        .unwrap_err();
    assert_eq!(
        err.refusal().code.as_str(),
        Code::PluginBadManifest.as_str()
    );
}

#[test]
fn board_local_refusal_keys_by_entry_name_and_blocks_fallthrough() {
    let scenario = Scenario::board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["tasks", "lint"]}"#),
    );

    // (a) Malformed BoardLocal plugin.json + main.star refuses instead of falling through.
    let bad_dir = scenario.workdir().join("plugins/bad-local");
    write_file(
        &bad_dir.join("plugin.json"),
        r#"{"$type": "board/plugin-manifest/v1", "name": "bad-local", "unknown": true}"#,
    );
    write_file(&bad_dir.join("main.star"), "def run(i): return {}\n");

    // (b) BoardLocal /plugins/junk/ declaring "name": "tasks" must NOT poison `tasks`
    // and must be refused under `junk`.
    let junk_dir = scenario.workdir().join("plugins/junk");
    write_file(
        &junk_dir.join("plugin.json"),
        &manifest_json("tasks", "open"),
    );
    write_file(&junk_dir.join("main.star"), "def open(i): return {}\n");

    // (c) /plugins/lint/ declaring "name": "other" + `programs` blocks fallthrough to built-in `lint`.
    let lint_dir = scenario.workdir().join("plugins/lint");
    write_file(
        &lint_dir.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "other",
            "capabilities": [{"name": "check"}],
            "programs": {"echo": {"program": "echo", "args": ["nope"]}}
        })
        .to_string(),
    );
    write_file(&lint_dir.join("main.star"), "def check(i): return {}\n");

    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.build_in(&BUILT_INS);

    let err = board
        .call(&"bad-local.run".parse().unwrap(), b"{}", &call_env())
        .unwrap_err();
    assert_eq!(
        err.refusal().code.as_str(),
        Code::PluginBadManifest.as_str()
    );

    let tasks_out = board
        .call(&"tasks.open".parse().unwrap(), b"{}", &call_env())
        .unwrap()
        .output;
    assert_eq!(tasks_out, json!({"from": "built-in-tasks"}));

    for target in ["junk.open", "lint.check"] {
        let err = board
            .call(&target.parse().unwrap(), b"{}", &call_env())
            .unwrap_err();
        assert_eq!(
            err.refusal().code.as_str(),
            Code::PluginBadManifest.as_str(),
            "{target}"
        );
    }

    let found = board.plugin_find(None, &[]);
    let found_names: Vec<&str> = found
        .plugins
        .iter()
        .map(|f| f.manifest.name.as_str())
        .collect();
    assert!(found_names.contains(&"tasks"));
    assert!(!found_names.contains(&"lint"));
    assert!(!found_names.contains(&"junk"));
    assert!(!found_names.contains(&"bad-local"));
}

#[test]
fn board_local_refuses_former_names_and_foreign_types() {
    let scenario = Scenario::board();

    let hijack = scenario.workdir().join("plugins/hijack");
    write_file(
        &hijack.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "hijack",
            "former_names": ["tasks"],
            "capabilities": [{"name": "open"}]
        })
        .to_string(),
    );
    write_file(&hijack.join("main.star"), "def open(i): return {}\n");

    let foreign = scenario.workdir().join("plugins/foreign");
    write_file(
        &foreign.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "foreign",
            "types": ["tasks/task/v1"],
            "capabilities": [{"name": "open"}]
        })
        .to_string(),
    );
    write_file(&foreign.join("main.star"), "def open(i): return {}\n");

    let board = Board::open(scenario.workdir(), None).unwrap();
    for name in ["hijack", "foreign"] {
        let err = board
            .call(&format!("{name}.open").parse().unwrap(), b"{}", &call_env())
            .unwrap_err();
        assert_eq!(
            err.refusal().code.as_str(),
            Code::PluginBadManifest.as_str(),
            "{name}: {}",
            err.refusal().message
        );
    }
}

#[test]
fn main_star_parse_error_surfaces_in_plugin_list() {
    let user_dir = tempfile::tempdir().unwrap();
    let dir = user_dir.path().join("broken-star");
    write_file(
        &dir.join("plugin.json"),
        &manifest_json("broken-star", "hi"),
    );
    write_file(&dir.join("main.star"), "def hi(:\n");

    let report =
        PluginListReport::unopened_with(board_ops::BuiltIn::default(), Some(user_dir.path()));
    let entry = report
        .plugins
        .iter()
        .find(|p| p.name == "broken-star")
        .unwrap();
    assert_eq!(entry.code(), Some(Code::PluginCodeInvalid));
    assert!(report.degraded());
}
