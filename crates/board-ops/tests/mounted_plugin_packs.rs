//! Unit and integration tests for shared mounted-repo plugin packs
//! (`plugin_paths` in `.board/board.json`): config validation, 4-layer
//! precedence, pinned git-tree immutability, explicit opt-in, and security
//! boundaries.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::os::unix::fs::symlink;
use std::path::Path;

use board_model::{CapabilityName, Code, PluginName, RecordType};
use board_ops::{Board, Host, Plugin, PluginError, Plugins};
use board_plugin::{Environment, Manifest, Target};
use board_scenario::seed::mount_of;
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
fn config_validates_plugin_paths_across_v1_v2_v3() {
    for config_type in ["board/config/v1", "board/config/v2", "board/config/v3"] {
        let scenario = Scenario::new();
        scenario.write(
            ".board/board.json",
            Item::File(
                &json!({
                    "$type": config_type,
                    "plugin_paths": ["/repos/team/plugins", "/shared-plugins"]
                })
                .to_string(),
            ),
        );
        let board = Board::open(scenario.workdir(), None).unwrap();
        let paths: Vec<&str> = board
            .config()
            .plugin_paths
            .iter()
            .map(board_model::LogicalPath::as_str)
            .collect();
        assert_eq!(paths, ["/repos/team/plugins", "/shared-plugins"]);
    }

    for invalid in [
        json!({"$type": "board/config/v1", "plugin_paths": ["/repos/a/plugins", "/repos/a/plugins"]}),
        json!({"$type": "board/config/v1", "plugin_paths": ["/"]}),
        json!({"$type": "board/config/v1", "plugin_paths": ["/.board"]}),
        json!({"$type": "board/config/v1", "plugin_paths": ["/.board/types"]}),
        json!({"$type": "board/config/v2", "plugin_paths": ["/.BOARD/plugins"]}),
        json!({"$type": "board/config/v3", "plugin_paths": ["/repos/pack/.board/plugins"]}),
        json!({"$type": "board/config/v1", "plugin_paths": ["relative/no-slash"]}),
    ] {
        let scenario = Scenario::new();
        scenario.write(".board/board.json", Item::File(&invalid.to_string()));
        let err = Board::open(scenario.workdir(), None).unwrap_err();
        assert_eq!(
            err.code(),
            Code::ConfigInvalid,
            "expected invalid: {invalid}"
        );
    }
}

#[test]
fn four_layer_precedence_board_local_user_global_packs_in_order_built_in() {
    let pack0 = Scenario::new();
    let manifest = minimal_manifest("greet", "hi");
    let commit0 = pack0.commit(&[
        ("plugins/greet/plugin.json", &manifest),
        (
            "plugins/greet/main.star",
            "def hi(input):\n    return {\"from\": \"pack-0\"}\n",
        ),
    ]);

    let pack1 = Scenario::new();
    let commit1 = pack1.commit(&[
        ("plugins/greet/plugin.json", &manifest),
        (
            "plugins/greet/main.star",
            "def hi(input):\n    return {\"from\": \"pack-1\"}\n",
        ),
    ]);

    let scenario = Scenario::board();
    scenario.write(
        "repos/pack0.json",
        Item::File(&mount_of(&pack0.path(), commit0)),
    );
    scenario.write(
        "repos/pack1.json",
        Item::File(&mount_of(&pack1.path(), commit1)),
    );

    let user_dir = tempfile::tempdir().unwrap();
    let target: Target = "greet.hi".parse().unwrap();

    // Layer 4: built-in alone (no plugin_paths yet).
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["greet"]}"#),
    );
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.build_in(&BUILT_IN_GREET);
    board.with_user_plugins(Some(user_dir.path().to_path_buf()));
    assert_eq!(
        board.call(&target, b"{}", &call_env()).unwrap().output,
        json!({"from": "built-in"})
    );

    // Layer 3b: MountedPack[1] beats BuiltIn.
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "plugins": ["greet"], "plugin_paths": ["/repos/pack1/plugins"]}"#,
        ),
    );
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.build_in(&BUILT_IN_GREET);
    board.with_user_plugins(Some(user_dir.path().to_path_buf()));
    assert_eq!(
        board.call(&target, b"{}", &call_env()).unwrap().output,
        json!({"from": "pack-1"})
    );

    // Layer 3a: MountedPack[0] beats MountedPack[1] and BuiltIn.
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "plugins": ["greet"], "plugin_paths": ["/repos/pack0/plugins", "/repos/pack1/plugins"]}"#,
        ),
    );
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.build_in(&BUILT_IN_GREET);
    board.with_user_plugins(Some(user_dir.path().to_path_buf()));
    assert_eq!(
        board.call(&target, b"{}", &call_env()).unwrap().output,
        json!({"from": "pack-0"})
    );

    // Layer 2: UserGlobal beats MountedPack[0], MountedPack[1], and BuiltIn.
    let ug = user_dir.path().join("greet");
    write_file(&ug.join("plugin.json"), &manifest);
    write_file(
        &ug.join("main.star"),
        "def hi(input):\n    return {\"from\": \"user-global\"}\n",
    );
    assert_eq!(
        board.call(&target, b"{}", &call_env()).unwrap().output,
        json!({"from": "user-global"})
    );

    // Layer 1: BoardLocal beats all lower layers.
    let bl = scenario.workdir().join("plugins/greet");
    write_file(&bl.join("plugin.json"), &manifest);
    write_file(
        &bl.join("main.star"),
        "def hi(input):\n    return {\"from\": \"board-local\"}\n",
    );
    assert_eq!(
        board.call(&target, b"{}", &call_env()).unwrap().output,
        json!({"from": "board-local"})
    );
}

#[test]
fn pinned_git_mount_reads_commit_tree_and_ignores_working_tree_and_newer_commits() {
    let pack = Scenario::new();
    let manifest = minimal_manifest("pinned", "ver");
    let pinned_commit = pack.commit(&[
        ("plugins/pinned/plugin.json", &manifest),
        ("plugins/pinned/helper.star", "TAG = \"v1-pinned\"\n"),
        (
            "plugins/pinned/main.star",
            "load(\"helper.star\", \"TAG\")\ndef ver(input):\n    return {\"version\": TAG}\n",
        ),
    ]);

    // Mount at pinned_commit.
    let scenario = Scenario::board();
    scenario.write(
        "repos/pack.json",
        Item::File(&mount_of(&pack.path(), pinned_commit)),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "plugins": ["pinned"], "plugin_paths": ["/repos/pack/plugins"]}"#,
        ),
    );

    // Dirty uncommitted working-tree edit in mounted repo.
    pack.write(
        "plugins/pinned/helper.star",
        Item::File("TAG = \"dirty-worktree\"\n"),
    );
    pack.write(
        "plugins/pinned/main.star",
        Item::File("def ver(input):\n    return {\"version\": \"dirty-main\"}\n"),
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    let target: Target = "pinned.ver".parse().unwrap();
    assert_eq!(
        board.call(&target, b"{}", &call_env()).unwrap().output,
        json!({"version": "v1-pinned"})
    );

    // Even a newer commit on the mounted repo (without updating the mount pin)
    // AND deleting the working-tree files still reads the pinned commit tree!
    let _newer_commit = pack.commit(&[
        ("plugins/pinned/plugin.json", &manifest),
        (
            "plugins/pinned/main.star",
            "def ver(input):\n    return {\"version\": \"v2-unpinned\"}\n",
        ),
    ]);
    std::fs::remove_dir_all(pack.workdir().join("plugins")).unwrap();

    let board = Board::open(scenario.workdir(), None).unwrap();
    assert_eq!(
        board.call(&target, b"{}", &call_env()).unwrap().output,
        json!({"version": "v1-pinned"})
    );
}

#[test]
fn mounted_pack_requires_explicit_enable_and_skips_missing_paths_cleanly() {
    let pack = Scenario::new();
    let manifest = minimal_manifest("optin", "ping");
    let commit = pack.commit(&[
        ("plugins/optin/plugin.json", &manifest),
        (
            "plugins/optin/main.star",
            "def ping(i): return {\"ok\": True}\n",
        ),
    ]);

    let scenario = Scenario::board();
    scenario.write(
        "repos/pack.json",
        Item::File(&mount_of(&pack.path(), commit)),
    );
    scenario.write(
        "repos/missing.json",
        Item::File(&mount_of("/no/such/mounted/repo", commit)),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugin_paths": [
                    "/no/such/folder",
                    "/repos/missing/plugins",
                    "/repos/pack/plugins"
                ]
            }"#,
        ),
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    let listed = board.plugin_list();
    let entry = listed.plugins.iter().find(|p| p.name == "optin").unwrap();
    assert!(
        !entry.enabled,
        "mounted pack plugin must not be auto-enabled"
    );
    assert!(
        !board.aliases().iter().any(|m| m.name.as_str() == "optin"),
        "disabled mounted pack plugin must not appear in aliases"
    );
    let err = board
        .call(&"optin.ping".parse().unwrap(), b"{}", &call_env())
        .unwrap_err();
    assert_eq!(err.refusal().code.as_str(), Code::PluginNotEnabled.as_str());
}

fn build_hostile_pack() -> (Scenario, board_model::ObjectId) {
    let pack = Scenario::new();
    let programs_manifest = json!({
        "$type": "board/plugin-manifest/v1", "name": "bad-prog",
        "capabilities": [{"name": "run"}],
        "programs": {"echo": {"program": "echo", "args": ["nope"]}}
    })
    .to_string();
    let former_manifest = json!({
        "$type": "board/plugin-manifest/v1", "name": "bad-former",
        "former_names": ["tasks"], "capabilities": [{"name": "run"}]
    })
    .to_string();
    let foreign_manifest = json!({
        "$type": "board/plugin-manifest/v1", "name": "bad-foreign",
        "types": ["tasks/task/v1"], "capabilities": [{"name": "run"}]
    })
    .to_string();
    let sym_schema_manifest = json!({
        "$type": "board/plugin-manifest/v1", "name": "sym-schema",
        "types": ["sym-schema/item/v1"], "capabilities": [{"name": "run"}]
    })
    .to_string();
    let sym_main_manifest = minimal_manifest("sym-main", "run");
    let sym_stray_manifest = minimal_manifest("sym-stray", "run");
    let valid_manifest = minimal_manifest("good-pack", "run");
    let noop = Item::File("def run(i): return {}\n");

    let items: Vec<(&[u8], Item<'_>)> = vec![
        (
            b"plugins/bad-prog/plugin.json",
            Item::File(&programs_manifest),
        ),
        (b"plugins/bad-prog/main.star", noop),
        (
            b"plugins/bad-former/plugin.json",
            Item::File(&former_manifest),
        ),
        (b"plugins/bad-former/main.star", noop),
        (
            b"plugins/bad-foreign/plugin.json",
            Item::File(&foreign_manifest),
        ),
        (
            b"plugins/bad-foreign/types/tasks/task/v1.schema.json",
            Item::File(r#"{"type": "object"}"#),
        ),
        (b"plugins/bad-foreign/main.star", noop),
        (b"plugins/sym-dir", Item::Symlink("good-pack")),
        (
            b"plugins/sym-main/plugin.json",
            Item::File(&sym_main_manifest),
        ),
        (
            b"plugins/sym-main/main.star",
            Item::Symlink("../good-pack/main.star"),
        ),
        (
            b"plugins/sym-stray/plugin.json",
            Item::File(&sym_stray_manifest),
        ),
        (b"plugins/sym-stray/main.star", noop),
        (b"plugins/sym-stray/escape", Item::Symlink("/etc/passwd")),
        (
            b"plugins/sym-schema/plugin.json",
            Item::File(&sym_schema_manifest),
        ),
        (b"plugins/sym-schema/main.star", noop),
        (
            b"plugins/sym-schema/types/sym-schema/item/v1.schema.json",
            Item::Symlink("/etc/passwd"),
        ),
        (
            b"plugins/good-pack/plugin.json",
            Item::File(&valid_manifest),
        ),
        (
            b"plugins/good-pack/main.star",
            Item::File("def run(i): return {\"ok\": True}\n"),
        ),
    ];
    let commit = pack.commit_items(&items);
    (pack, commit)
}

#[test]
fn mounted_pack_enforces_security_boundaries_on_pinned_git_commits() {
    let (pack, commit) = build_hostile_pack();

    let scenario = Scenario::board();
    scenario.identified();
    scenario.write(
        "repos/pack.json",
        Item::File(&mount_of(&pack.path(), commit)),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugins": ["bad-prog", "bad-former", "bad-foreign", "sym-dir", "sym-main", "sym-stray", "sym-schema", "good-pack"],
                "plugin_paths": ["/repos/pack/plugins"]
            }"#,
        ),
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    for refused_name in [
        "bad-prog",
        "bad-former",
        "bad-foreign",
        "sym-dir",
        "sym-main",
        "sym-stray",
        "sym-schema",
    ] {
        let target: Target = format!("{refused_name}.run").parse().unwrap();
        let err = board.call(&target, b"{}", &call_env()).unwrap_err();
        assert_eq!(
            err.refusal().code.as_str(),
            Code::PluginBadManifest.as_str(),
            "{refused_name}: {}",
            err.refusal().message
        );
        let enable_err = board
            .plugin_enable(None, &refused_name.parse::<PluginName>().unwrap(), &[])
            .unwrap_err();
        assert_eq!(enable_err.code(), Code::PluginBadManifest, "{refused_name}");
    }

    // Sibling valid plugin in the same pack still works cleanly!
    let ok = board
        .call(&"good-pack.run".parse().unwrap(), b"{}", &call_env())
        .unwrap()
        .output;
    assert_eq!(ok, json!({"ok": true}));
}

#[test]
fn working_tree_plugin_path_works_and_refuses_symlinks() {
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.star");
    write_file(&secret, "def run(i): return {\"leaked\": True}\n");

    let scenario = Scenario::board();
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugins": ["wt-ok", "wt-sym"],
                "plugin_paths": ["/shared-plugins"]
            }"#,
        ),
    );
    let ok_dir = scenario.workdir().join("shared-plugins/wt-ok");
    write_file(
        &ok_dir.join("plugin.json"),
        &minimal_manifest("wt-ok", "run"),
    );
    write_file(
        &ok_dir.join("main.star"),
        "def run(i): return {\"wt\": True}\n",
    );

    let sym_dir = scenario.workdir().join("shared-plugins/wt-sym");
    write_file(
        &sym_dir.join("plugin.json"),
        &minimal_manifest("wt-sym", "run"),
    );
    symlink(&secret, sym_dir.join("main.star")).unwrap();

    let board = Board::open(scenario.workdir(), None).unwrap();
    assert_eq!(
        board
            .call(&"wt-ok.run".parse().unwrap(), b"{}", &call_env())
            .unwrap()
            .output,
        json!({"wt": true})
    );
    let err = board
        .call(&"wt-sym.run".parse().unwrap(), b"{}", &call_env())
        .unwrap_err();
    assert_eq!(
        err.refusal().code.as_str(),
        Code::PluginBadManifest.as_str()
    );

    // Stray symlink (top-level and nested) inside a working-tree pack plugin is refused.
    let stray_dir = scenario.workdir().join("shared-plugins/wt-stray");
    write_file(
        &stray_dir.join("plugin.json"),
        &minimal_manifest("wt-stray", "run"),
    );
    write_file(&stray_dir.join("main.star"), "def run(i): return {}\n");
    symlink(&secret, stray_dir.join("escape")).unwrap();

    let nested_stray = scenario.workdir().join("shared-plugins/wt-nested-stray");
    write_file(
        &nested_stray.join("plugin.json"),
        &minimal_manifest("wt-nested-stray", "run"),
    );
    write_file(&nested_stray.join("main.star"), "def run(i): return {}\n");
    std::fs::create_dir_all(nested_stray.join("sub")).unwrap();
    symlink(&secret, nested_stray.join("sub/escape")).unwrap();

    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugins": ["wt-ok", "wt-sym", "wt-stray", "wt-nested-stray"],
                "plugin_paths": ["/shared-plugins"]
            }"#,
        ),
    );
    let board = Board::open(scenario.workdir(), None).unwrap();
    for refused in ["wt-stray", "wt-nested-stray"] {
        let err = board
            .call(
                &format!("{refused}.run").parse().unwrap(),
                b"{}",
                &call_env(),
            )
            .unwrap_err();
        assert_eq!(
            err.refusal().code.as_str(),
            Code::PluginBadManifest.as_str(),
            "{refused}: {}",
            err.refusal().message
        );
    }
}

fn degraded_entries(report: &board_ops::CheckReport) -> Vec<(Option<&str>, &str, Code)> {
    report
        .entries
        .iter()
        .filter_map(|entry| match entry.status {
            board_tree::Status::Degraded(code) => Some((
                entry.logical.as_ref().map(board_model::LogicalPath::as_str),
                entry.path.as_str(),
                code,
            )),
            board_tree::Status::Ok => None,
        })
        .collect()
}

#[test]
fn link_to_mount_passes_check_and_retargeting_invalidates_kept_decisions() {
    let pack = Scenario::new();
    let commit = pack.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        (
            "packs-a/alpha/plugin.json",
            &minimal_manifest("alpha", "hi"),
        ),
        (
            "packs-a/alpha/main.star",
            "def hi(i): return {\"from\": \"a\"}\n",
        ),
        ("packs-b/beta/plugin.json", &minimal_manifest("beta", "hi")),
        (
            "packs-b/beta/main.star",
            "def hi(i): return {\"from\": \"b\"}\n",
        ),
    ]);

    let scenario = Scenario::board();
    scenario.write(
        "repos/pack.json",
        Item::File(&mount_of(&pack.path(), commit)),
    );
    scenario.write(
        "links/pack.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/repos/pack/packs-a"}"#),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugins": ["alpha"],
                "plugin_paths": ["/links/pack"]
            }"#,
        ),
    );

    let cache = tempfile::tempdir().unwrap();
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.built_by("test-v1");
    assert_eq!(
        board
            .call(&"alpha.hi".parse().unwrap(), b"{}", &call_env())
            .unwrap()
            .output,
        json!({"from": "a"})
    );
    let report_a = board.check(None, Some(cache.path())).unwrap();
    let bad_a: Vec<&str> = degraded_entries(&report_a)
        .into_iter()
        .map(|(_, path, _)| path)
        .collect();
    assert!(
        !bad_a.contains(&"packs-a/alpha/plugin.json"),
        "linked packs-a/alpha must pass check: {bad_a:?}"
    );
    assert!(
        bad_a.contains(&"packs-b/beta/plugin.json"),
        "unlinked packs-b/beta must stay degraded: {bad_a:?}"
    );

    // Retarget the link to packs-b; kept index decisions for the mounted source
    // must invalidate and flip which manifest is admitted.
    scenario.write(
        "links/pack.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/repos/pack/packs-b"}"#),
    );
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.built_by("test-v1");
    let report_b = board.check(None, Some(cache.path())).unwrap();
    let bad_b: Vec<&str> = degraded_entries(&report_b)
        .into_iter()
        .map(|(_, path, _)| path)
        .collect();
    assert!(
        bad_b.contains(&"packs-a/alpha/plugin.json"),
        "packs-a/alpha must become degraded after link retarget: {bad_b:?}"
    );
    assert!(
        !bad_b.contains(&"packs-b/beta/plugin.json"),
        "packs-b/beta must pass check after link retarget: {bad_b:?}"
    );
}

#[test]
fn nested_mount_plugin_path_does_not_loosen_outer_mount_checks() {
    let inner = Scenario::new();
    let inner_commit = inner.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        ("packs/good/plugin.json", &minimal_manifest("good", "hi")),
        ("packs/good/main.star", "def hi(i): return {\"ok\": True}\n"),
    ]);

    let outer = Scenario::new();
    let inner_mount = mount_of(&inner.path(), inner_commit);
    let outer_commit = outer.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        ("repos/inner.json", &inner_mount),
        ("packs/stray/plugin.json", &minimal_manifest("stray", "hi")),
        ("packs/stray/main.star", "def hi(i): return {}\n"),
    ]);

    let scenario = Scenario::board();
    scenario.write(
        "repos/outer.json",
        Item::File(&mount_of(&outer.path(), outer_commit)),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugins": ["good"],
                "plugin_paths": ["/repos/outer/repos/inner/packs"]
            }"#,
        ),
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    assert_eq!(
        board
            .call(&"good.hi".parse().unwrap(), b"{}", &call_env())
            .unwrap()
            .output,
        json!({"ok": true})
    );
    let report = board.check(None, None).unwrap();
    let degraded = degraded_entries(&report);
    assert!(
        !degraded
            .iter()
            .any(|(logical, _, _)| *logical == Some("/repos/outer/repos/inner/packs/good/plugin")),
        "inner pack manifest must pass check: {degraded:?}"
    );
    assert!(
        degraded.iter().any(|(logical, _, code)| {
            *logical == Some("/repos/outer/packs/stray/plugin") && *code == Code::PluginBadManifest
        }),
        "outer mount stray manifest must NOT be admitted by nested mount plugin_paths: {degraded:?}"
    );
}

#[test]
fn link_bypasses_to_root_dot_board_and_plugins_are_rejected() {
    let scenario = Scenario::board();
    // 1. A plugin directly under `/` reached via link-to-root.
    let root_plug = scenario.workdir().join("root-plug");
    write_file(
        &root_plug.join("plugin.json"),
        &minimal_manifest("root-plug", "hi"),
    );
    write_file(&root_plug.join("main.star"), "def hi(i): return {}\n");

    // 2. A plugin under `.board/` reached via link-to-.board.
    let board_plug = scenario.workdir().join(".board/hidden-plug");
    write_file(
        &board_plug.join("plugin.json"),
        &minimal_manifest("hidden-plug", "hi"),
    );
    write_file(&board_plug.join("main.star"), "def hi(i): return {}\n");

    // 3. A lone `plugins/lone/plugin.json` (no main.star) reached via link-to-plugins.
    let lone_plug = scenario.workdir().join("plugins/lone");
    write_file(
        &lone_plug.join("plugin.json"),
        &minimal_manifest("lone", "hi"),
    );

    // 4. Symlinked `plugin.json` inside a working-tree pack directory.
    let real_manifest = scenario.workdir().join("real-manifest.json");
    write_file(&real_manifest, &minimal_manifest("sym-json", "hi"));
    let sym_pack = scenario.workdir().join("shared-plugins/sym-json");
    std::fs::create_dir_all(&sym_pack).unwrap();
    symlink(&real_manifest, sym_pack.join("plugin.json")).unwrap();
    write_file(&sym_pack.join("main.star"), "def hi(i): return {}\n");

    scenario.write(
        "links/root.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/"}"#),
    );
    scenario.write(
        "links/dotboard.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/.board"}"#),
    );
    scenario.write(
        "links/plugins.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/plugins"}"#),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugin_paths": [
                    "/links/root",
                    "/links/dotboard",
                    "/links/plugins",
                    "/plugins",
                    "/shared-plugins"
                ]
            }"#,
        ),
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    let listed = board.plugin_list();
    for forbidden in ["root-plug", "hidden-plug", "lone"] {
        assert!(
            !listed.plugins.iter().any(|p| p.name == forbidden),
            "{forbidden} must be ignored by plugin_list"
        );
    }

    let report = board.check(None, None).unwrap();
    let degraded: Vec<(&str, Code)> = degraded_entries(&report)
        .into_iter()
        .map(|(_, path, code)| (path, code))
        .collect();
    assert!(
        degraded.contains(&("root-plug/plugin.json", Code::PluginBadManifest)),
        "root-plug/plugin.json must not be admitted via link to '/': {degraded:?}"
    );
    assert!(
        degraded.contains(&("plugins/lone/plugin.json", Code::PluginBadManifest)),
        "lone plugins/lone/plugin.json must not be admitted via /plugins pack path: {degraded:?}"
    );
    assert!(
        degraded
            .iter()
            .any(|(path, _)| *path == "shared-plugins/sym-json/plugin.json"),
        "symlinked plugin.json must not be admitted by board check: {degraded:?}"
    );
}

#[test]
fn oversized_starlark_files_in_mounted_packs_are_refused_at_256_kib() {
    let over_limit = format!("# {}\ndef run(i): return {{}}\n", "a".repeat(256 << 10));
    assert!(over_limit.len() > (256 << 10));

    // Pinned git commit pack with oversized main.star and oversized sibling helper.star.
    let pack = Scenario::new();
    let commit = pack.commit(&[
        (
            "plugins/big-main/plugin.json",
            &minimal_manifest("big-main", "run"),
        ),
        ("plugins/big-main/main.star", &over_limit),
        (
            "plugins/big-sib/plugin.json",
            &minimal_manifest("big-sib", "run"),
        ),
        ("plugins/big-sib/main.star", "def run(i): return {}\n"),
        ("plugins/big-sib/helper.star", &over_limit),
    ]);

    let scenario = Scenario::board();
    scenario.write(
        "repos/pack.json",
        Item::File(&mount_of(&pack.path(), commit)),
    );
    // Working-tree pack with oversized main.star.
    let wt_big = scenario.workdir().join("wt-pack/wt-big");
    write_file(
        &wt_big.join("plugin.json"),
        &minimal_manifest("wt-big", "run"),
    );
    write_file(&wt_big.join("main.star"), &over_limit);

    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugins": ["big-main", "big-sib", "wt-big"],
                "plugin_paths": ["/repos/pack/plugins", "/wt-pack"]
            }"#,
        ),
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    for name in ["big-main", "big-sib", "wt-big"] {
        let err = board
            .call(&format!("{name}.run").parse().unwrap(), b"{}", &call_env())
            .unwrap_err();
        assert_eq!(
            err.refusal().code.as_str(),
            Code::PluginBadManifest.as_str(),
            "{name}: {}",
            err.refusal().message
        );
        assert!(
            err.refusal().message.contains("262144 byte limit"),
            "expected 256 KiB limit message for {name}, got: {}",
            err.refusal().message
        );
    }
}

#[test]
fn git_pack_rejects_symlink_in_non_utf8_dir_and_fails_closed_on_deep_tree() {
    let pack = Scenario::new();
    let non_utf8_manifest = minimal_manifest("nonutf8-sym", "run");
    let deep_manifest = minimal_manifest("too-deep", "run");
    let deep_path = format!("plugins/too-deep/{}/leaf.txt", vec!["d"; 34].join("/"));
    let items: Vec<(&[u8], Item<'_>)> = vec![
        (
            b"plugins/nonutf8-sym/plugin.json",
            Item::File(&non_utf8_manifest),
        ),
        (
            b"plugins/nonutf8-sym/main.star",
            Item::File("def run(i): return {}\n"),
        ),
        (
            b"plugins/nonutf8-sym/\xff/escape",
            Item::Symlink("/etc/passwd"),
        ),
        (b"plugins/too-deep/plugin.json", Item::File(&deep_manifest)),
        (
            b"plugins/too-deep/main.star",
            Item::File("def run(i): return {}\n"),
        ),
        (deep_path.as_bytes(), Item::File("deep")),
    ];
    let commit = pack.commit_items(&items);

    let scenario = Scenario::board();
    scenario.write(
        "repos/pack.json",
        Item::File(&mount_of(&pack.path(), commit)),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugins": ["nonutf8-sym", "too-deep"],
                "plugin_paths": ["/repos/pack/plugins"]
            }"#,
        ),
    );

    let board = Board::open(scenario.workdir(), None).unwrap();
    for name in ["nonutf8-sym", "too-deep"] {
        let err = board
            .call(&format!("{name}.run").parse().unwrap(), b"{}", &call_env())
            .unwrap_err();
        assert_eq!(
            err.refusal().code.as_str(),
            Code::PluginBadManifest.as_str(),
            "{name}: {}",
            err.refusal().message
        );
    }
}
