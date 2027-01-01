//! End-to-end CLI tests for shared mounted-repo plugin packs (`plugin_paths`
//! in `.board/board.json`): opt-in enablement, grafted top-level alias and
//! `board call` flags, sibling `.star` modules, `board schemas show`,
//! `board plugin list` / `find`, `board check`, pinned git immutability, and
//! security boundaries.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::ffi::OsString;
use std::path::Path;

use board_cli::{RunContext, Traced, report::Output, run_traced};
use board_ops::BuiltIn;
use board_plugin::Environment;
use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

fn run_cli(start: &Path, built_in: BuiltIn, args: &[&str]) -> Output {
    let context = RunContext {
        start: start.to_path_buf(),
        home: None,
        cache: None,
        plugins: None,
        boards: None,
        environment: Environment {
            path: Some("/usr/bin:/bin".into()),
            ..Environment::default()
        },
        terminal: true,
        shows_person: false,
        built_in,
    };
    let command_line = std::iter::once("board")
        .chain(args.iter().copied())
        .map(OsString::from);
    let mut stdin: &[u8] = b"";
    run_traced(command_line, &context, &mut stdin, &mut Traced::default())
}

fn json_out(output: &Output) -> Value {
    assert_eq!(
        output.code,
        0,
        "expected exit 0, got {}; stdout={}\nstderr={}",
        output.code,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn setup_teamcheck_pack() -> (Scenario, Scenario, String, String) {
    let pack = Scenario::new();
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "teamcheck",
        "version": "0.1.0",
        "description": "Team check plugin from a shared mounted pack.",
        "types": ["teamcheck/note/v1"],
        "capabilities": [{
            "name": "greet",
            "description": "Greet a teammate with a flag.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "who": {"type": "string"}
                },
                "required": ["who"]
            },
            "outputSchema": {
                "type": "object",
                "properties": {
                    "message": {"type": "string"}
                },
                "required": ["message"]
            }
        }]
    })
    .to_string();
    let note_schema = json!({
        "type": "object",
        "properties": {
            "body": {"type": "string"}
        },
        "required": ["body"]
    })
    .to_string();
    let pinned_commit = pack.commit(&[
        ("plugins/teamcheck/plugin.json", &manifest),
        (
            "plugins/teamcheck/types/teamcheck/note/v1.schema.json",
            &note_schema,
        ),
        (
            "plugins/teamcheck/helper.star",
            "def prefix():\n    return \"pinned-v1\"\n",
        ),
        (
            "plugins/teamcheck/main.star",
            "load(\"helper.star\", \"prefix\")\ndef greet(input):\n    return {\"message\": prefix() + \":\" + input[\"who\"]}\n",
        ),
    ]);

    let scenario = Scenario::board();
    scenario.identified();
    scenario.write(
        "repos/pack.json",
        Item::File(&mount_of(&pack.path(), pinned_commit)),
    );
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{
                "$type": "board/config/v1",
                "plugin_paths": ["/repos/pack/plugins"]
            }"#,
        ),
    );
    (pack, scenario, manifest, note_schema)
}

#[test]
fn mounted_plugin_pack_end_to_end_enable_alias_call_schemas_and_check() {
    let (_pack, scenario, _manifest, _note_schema) = setup_teamcheck_pack();

    // 1. Listed and findable, but NOT auto-enabled before `board plugin enable`.
    let listed = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["plugin", "list", "--json"],
    ));
    let entry = listed["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "teamcheck")
        .expect("teamcheck must appear in plugin list");
    assert_eq!(entry["enabled"], json!(false));

    let found = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["plugin", "find", "--json"],
    ));
    assert!(
        found["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["plugin"] == "teamcheck" || p["name"] == "teamcheck")
    );

    let before_enable = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["teamcheck", "greet", "--who", "alice", "--json"],
    );
    assert_ne!(before_enable.code, 0);
    assert!(
        String::from_utf8_lossy(&before_enable.stdout).contains("board::plugin::not_enabled")
            || String::from_utf8_lossy(&before_enable.stderr)
                .contains("board::plugin::not_enabled")
    );

    // 2. `board plugin enable teamcheck` writes schema and updates `.board/board.json`.
    let enabled = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["plugin", "enable", "teamcheck", "--json"],
    );
    assert_eq!(
        enabled.code,
        0,
        "enable failed: stdout={} stderr={}",
        String::from_utf8_lossy(&enabled.stdout),
        String::from_utf8_lossy(&enabled.stderr)
    );
    assert!(
        scenario
            .workdir()
            .join(".board/types/teamcheck/note/v1.schema.json")
            .is_file()
    );
    let config_after: Value = serde_json::from_str(
        &std::fs::read_to_string(scenario.workdir().join(".board/board.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(config_after["plugins"], json!(["teamcheck"]));
    assert_eq!(config_after["plugin_paths"], json!(["/repos/pack/plugins"]));

    // 3. `board schemas show` serves the mounted pack's record type schema.
    let shown = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["schemas", "show", "teamcheck/note/v1", "--json"],
    ));
    assert_eq!(shown["data"][0]["id"], json!("teamcheck/note/v1"));
    assert_eq!(shown["data"][0]["schema"]["required"], json!(["body"]));

    // 4. Top-level grafted alias and explicit `board call` both work with flags.
    for (args, expected) in [
        (
            vec!["teamcheck", "greet", "--who", "alice", "--json"],
            "pinned-v1:alice",
        ),
        (
            vec!["call", "teamcheck.greet", "--who", "bob", "--json"],
            "pinned-v1:bob",
        ),
    ] {
        let out = json_out(&run_cli(scenario.workdir(), BuiltIn::default(), &args));
        assert_eq!(out["data"]["output"], json!({"message": expected}));
    }

    let help = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["call", "teamcheck.greet", "-h"],
    );
    assert_eq!(help.code, 0);
    assert!(String::from_utf8_lossy(&help.stdout).contains("--who"));

    // 5. `board check --json` passes with zero degraded entries.
    let checked = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["check", "--json"],
    ));
    assert_eq!(checked["data"], json!([]));
}

#[test]
fn mounted_plugin_pack_cli_respects_pinned_commit_over_dirty_tree_and_newer_commit() {
    let (pack, scenario, manifest, note_schema) = setup_teamcheck_pack();
    let enabled = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["plugin", "enable", "teamcheck", "--json"],
    );
    assert_eq!(enabled.code, 0);

    // Dirty uncommitted working-tree edit in mounted repo.
    pack.write(
        "plugins/teamcheck/main.star",
        Item::File("def greet(input):\n    return {\"message\": \"dirty-tree\"}\n"),
    );
    let after_dirty = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["teamcheck", "greet", "--who", "carol", "--json"],
    ));
    assert_eq!(
        after_dirty["data"]["output"],
        json!({"message": "pinned-v1:carol"})
    );

    // Newer commit in mounted repo without updating mount pin.
    let _newer = pack.commit(&[
        ("plugins/teamcheck/plugin.json", &manifest),
        (
            "plugins/teamcheck/types/teamcheck/note/v1.schema.json",
            &note_schema,
        ),
        (
            "plugins/teamcheck/main.star",
            "def greet(input):\n    return {\"message\": \"newer-commit\"}\n",
        ),
    ]);
    let after_newer = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["teamcheck", "greet", "--who", "dave", "--json"],
    ));
    assert_eq!(
        after_newer["data"]["output"],
        json!({"message": "pinned-v1:dave"})
    );
}

#[test]
fn mounted_plugin_pack_under_custom_folder_passes_board_check() {
    let pack = Scenario::new();
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "custompack",
        "capabilities": [{"name": "ping"}]
    })
    .to_string();
    let commit = pack.commit(&[
        ("packs/custompack/plugin.json", &manifest),
        (
            "packs/custompack/main.star",
            "def ping(i): return {\"ok\": True}\n",
        ),
    ]);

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
                "plugins": ["custompack"],
                "plugin_paths": ["/repos/pack/packs"]
            }"#,
        ),
    );

    let called = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["custompack", "ping", "--json"],
    ));
    assert_eq!(called["data"]["output"], json!({"ok": true}));

    let checked = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["check", "--json"],
    ));
    assert_eq!(checked["data"], json!([]));
}

#[test]
fn mounted_plugin_pack_alias_respects_board_flag_from_mounted_checkout() {
    let (_pack, scenario, _manifest, _note_schema) = setup_teamcheck_pack();
    let enabled = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        &["plugin", "enable", "teamcheck", "--json"],
    );
    assert_eq!(enabled.code, 0);

    // Mount a sibling repo in BOTH `scenario` and `other_board` so `--board`
    // is required to disambiguate when running from `sub`.
    let sub = Scenario::new();
    let sub_commit = sub.commit(&[("readme.md", "hi")]);
    scenario.write(
        "repos/sub.json",
        Item::File(&mount_of(&sub.path(), sub_commit)),
    );
    let other_board = Scenario::board();
    other_board.write(
        "repos/sub.json",
        Item::File(&mount_of(&sub.path(), sub_commit)),
    );

    let cfg_dir = tempfile::tempdir().unwrap();
    let boards_file = cfg_dir.path().join("config.json");
    std::fs::write(
        &boards_file,
        json!({"boards": [scenario.path(), other_board.path()]}).to_string(),
    )
    .unwrap();

    let context = RunContext {
        start: sub.workdir().to_path_buf(),
        home: None,
        cache: None,
        plugins: None,
        boards: Some(boards_file),
        environment: Environment {
            path: Some("/usr/bin:/bin".into()),
            ..Environment::default()
        },
        terminal: true,
        shows_person: false,
        built_in: BuiltIn::default(),
    };
    let args = [
        "board",
        "--board",
        &scenario.path(),
        "teamcheck",
        "greet",
        "--who",
        "eve",
        "--json",
    ];
    let mut stdin: &[u8] = b"";
    let output = run_traced(
        args.into_iter().map(OsString::from),
        &context,
        &mut stdin,
        &mut Traced::default(),
    );
    let out = json_out(&output);
    assert_eq!(out["data"]["output"], json!({"message": "pinned-v1:eve"}));
}
