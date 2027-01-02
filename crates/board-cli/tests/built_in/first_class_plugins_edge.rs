//! CLI edge-case tests for first-class Starlark folder plugins:
//! `board schemas show`, `--board` / mounted-repo flag grafting (`f5`),
//! `Refused` exclusion from `commands list` / `plugin find` / `plugin list`
//! legacy masking (`f6`), and `main.star` parse error surfacing (`f8`).

use board_ops::BuiltIn;
use board_plugin::Environment;

use super::*;

#[test]
fn schemas_show_and_grafting_through_board_flag_and_mounted_repo() {
    let board_repo = Scenario::board();
    board_repo.identified();
    let dir = board_repo.workdir().join("plugins/localview");
    write_file(
        &dir.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "localview",
            "types": ["localview/card/v1"],
            "capabilities": [{
                "name": "echo",
                "inputSchema": {
                    "type": "object",
                    "properties": {"label": {"type": "string"}}
                }
            }]
        })
        .to_string(),
    );
    write_file(
        &dir.join("types/localview/card/v1.schema.json"),
        r#"{"type": "object", "properties": {"title": {"type": "string"}}}"#,
    );
    write_file(
        &dir.join("main.star"),
        "def echo(input):\n    return {\"got\": input.get(\"label\", \"\")}\n",
    );

    // 1. `board schemas show localview/card/v1` sees BoardLocal schema when inside board.
    let shown = json_out(&run_cli_with(
        board_repo.workdir(),
        None,
        BuiltIn::default(),
        Environment::default(),
        &["schemas", "show", "localview/card/v1", "--json"],
    ));
    assert_eq!(
        shown["data"][0]["schema"]["properties"]["title"]["type"],
        "string"
    );

    // 2. Mounted repo + `--board` flag grafting works for BoardLocal plugins!
    let mounted = Scenario::new();
    let commit = mounted.commit(&[("readme.md", "hi")]);
    board_repo.write(
        "repos/sub.json",
        Item::File(
            &json!({
                "$type": "board/mount/v1",
                "repo": mounted.path(),
                "follow": "main",
                "commit": commit.to_string()
            })
            .to_string(),
        ),
    );
    let cfg_dir = tempfile::tempdir().unwrap();
    let boards_file = cfg_dir.path().join("config.json");
    write_file(
        &boards_file,
        &json!({"boards": [board_repo.path()]}).to_string(),
    );

    // Mounted-repo discovery without `--board`.
    let via_mount = json_out(&run_cli_with(
        mounted.workdir(),
        Some(boards_file.clone()),
        BuiltIn::default(),
        Environment::default(),
        &["call", "localview.echo", "--label", "from-mount", "--json"],
    ));
    assert_eq!(via_mount["data"]["output"], json!({"got": "from-mount"}));

    // Explicit `--board <board_repo>` from mounted repo.
    let via_flag = json_out(&run_cli_with(
        mounted.workdir(),
        Some(boards_file),
        BuiltIn::default(),
        Environment::default(),
        &[
            "--board",
            &board_repo.path(),
            "call",
            "localview.echo",
            "--label",
            "from-flag",
            "--json",
        ],
    ));
    assert_eq!(via_flag["data"]["output"], json!({"got": "from-flag"}));
}

#[test]
fn refused_plugin_excluded_from_commands_and_find_and_not_masked_by_legacy_record() {
    let scenario = Scenario::board();
    // Create a refused BoardLocal plugin (declares `programs`).
    let evil = scenario.workdir().join("plugins/evil");
    write_file(
        &evil.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "evil",
            "capabilities": [{"name": "boom"}],
            "programs": {"echo": {"program": "echo", "args": ["no"]}}
        })
        .to_string(),
    );
    write_file(&evil.join("main.star"), "def boom(input):\n    return {}\n");
    // Also create a legacy Markdown record at `/plugins/evil/plugin` (`plugin.md`)
    // to verify `PluginListReport::coded` cannot mask the refused `plugin.json`!
    write_file(
        &evil.join("plugin.md"),
        "---\n$type: board/plugin/v1\nsummary: legacy\ncapabilities:\n  - name: boom\n---\n",
    );

    // `board commands list` must NOT list `call evil.boom`.
    let cmds = json_out(&run_cli_with(
        scenario.workdir(),
        None,
        BuiltIn::default(),
        Environment::default(),
        &["commands", "list", "call", "--json"],
    ));
    let cmd_str = cmds.to_string();
    assert!(!cmd_str.contains("evil.boom"), "{cmd_str}");

    // `board plugin find` must NOT list `evil`.
    let found = json_out(&run_cli_with(
        scenario.workdir(),
        None,
        BuiltIn::default(),
        Environment::default(),
        &["plugin", "find", "--json"],
    ));
    assert!(!found.to_string().contains("evil"), "{found}");

    // `board plugin list` must still report `evil` as degraded with `board::plugin::bad_manifest`.
    let listed = run_cli_with(
        scenario.workdir(),
        None,
        BuiltIn::default(),
        Environment::default(),
        &["plugin", "list", "--json"],
    );
    assert_eq!(listed.code, 1);
    let listed_json: Value = serde_json::from_slice(&listed.stdout).unwrap();
    let row = listed_json["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "evil")
        .unwrap();
    assert_eq!(row["code"], "board::plugin::bad_manifest");
    assert_eq!(row["status"], "degraded");
}
