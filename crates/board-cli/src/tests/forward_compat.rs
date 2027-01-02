//! Forward-compatible `.board/board.json` handling for unknown top-level
//! fields on open.

use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use serde_json::Value;

use super::{board, board_cached, board_in, board_with, text};

#[test]
fn unknown_top_level_config_fields_open_and_warn_without_corrupting_json_stdout() {
    let scenario = board();
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "zebra_opt": 1, "future_feature": ["a"]}"#),
        )
        .write("notes/readme.md", Item::File("# hello\n"));

    let expected_warning = "warning: .board/board.json contains unknown field(s) ignored by this version of Board: future_feature, zebra_opt (upgrade Board to use them)\n";

    let got = board_in(scenario.workdir(), &["get", "/notes/readme.md"]);
    assert_eq!(got.code, 0, "{}", text(&got.stderr));
    assert_eq!(text(&got.stdout), "# hello\n");
    assert_eq!(text(&got.stderr), expected_warning);

    let got_json = board_in(scenario.workdir(), &["get", "--json", "/notes/readme.md"]);
    assert_eq!(got_json.code, 0, "{}", text(&got_json.stderr));
    let parsed: Value = serde_json::from_slice(&got_json.stdout).unwrap();
    assert_eq!(parsed["schema"], "board/get-report/v2");
    assert_eq!(parsed["data"][0]["location"]["display"], "/notes/readme.md");
    assert_eq!(parsed["data"][0]["text"], "# hello\n");
    assert_eq!(text(&got_json.stderr), expected_warning);

    let cache = tempfile::tempdir().unwrap();
    let listed = board_cached(
        scenario.workdir(),
        Some(cache.path()),
        &["ls", "--json", "/notes"],
    );
    assert_eq!(listed.code, 0, "{}", text(&listed.stderr));
    let parsed_ls: Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert_eq!(parsed_ls["data"][0]["name"], "readme.md");
    assert_eq!(text(&listed.stderr), expected_warning);
}

#[test]
fn valid_config_emits_no_unknown_field_warning() {
    let scenario = board();
    scenario.write("notes/readme.md", Item::File("# clean\n"));
    let got = board_in(scenario.workdir(), &["get", "/notes/readme.md"]);
    assert_eq!(got.code, 0, "{}", text(&got.stderr));
    assert_eq!(text(&got.stdout), "# clean\n");
    assert_eq!(text(&got.stderr), "");
}

#[test]
fn put_and_check_still_refuse_unknown_top_level_config_fields() {
    let scenario = board();
    scenario.identified();
    let future = br#"{"$type": "board/config/v1", "future_feature": ["a"]}"#;

    let refused = board_with(
        scenario.workdir(),
        None,
        &["put", "/.board/board", "--json"],
        future,
    );
    assert_eq!(refused.code, 1);
    let body: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(body["code"], "board::config::invalid");
    assert_eq!(text(&refused.stderr), "");

    // Write directly to disk as a newer Board would, then verify `board check`
    // opens cleanly, flags `.board/board.json`, and keeps stdout valid JSON.
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "future_feature": ["a"]}"#),
    );
    let checked = board_in(scenario.workdir(), &["check", "--json"]);
    assert_eq!(checked.code, 1);
    let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
    let degraded = report["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"] == ".board/board.json")
        .expect("check reports .board/board.json");
    assert_eq!(degraded["code"], "board::config::invalid");
    assert!(
        text(&checked.stderr).contains("future_feature"),
        "{}",
        text(&checked.stderr)
    );
}

#[test]
fn mounted_sub_board_with_unknown_config_fields_reads_without_breaking_parent() {
    let parent = board();
    let child = Scenario::new();
    let commit = child.commit(&[
        (
            ".board/board.json",
            r#"{"$type": "board/config/v1", "future_child_flag": true}"#,
        ),
        ("docs/guide.md", "# child guide\n"),
    ]);
    let mount = mount_of(child.workdir().to_str().unwrap(), commit);
    parent.write("repos/child.json", Item::File(&mount));

    let got = board_in(parent.workdir(), &["get", "/repos/child/docs/guide.md"]);
    assert_eq!(got.code, 0, "{}", text(&got.stderr));
    assert_eq!(text(&got.stdout), "# child guide\n");
    assert_eq!(text(&got.stderr), "");
}
