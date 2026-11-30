//! `board id find`, and the id `board get` and `board put` carry.

use board_scenario::{Item, Scenario};

use super::get::got;
use super::{board, board_cached, board_with, json, text};

const ONE: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const TWO: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

/// The test board with ids on, set not to commit. This test's process runs
/// as a Board built at `IDS_SINCE`, which such a board admits: this build is
/// dated before it, as every build from before ids landed is.
fn ids_board() -> Scenario {
    // Each test runs in its own process, so the build declared here binds
    // only this test.
    let since = board_ops::IDS_SINCE.parse::<jiff::Timestamp>().unwrap();
    board_ops::declare_build("0.1.9+ids", Some(since.as_second()));
    let scenario = board();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {{"built": "{}", "ids": true}}}}"#,
        board_ops::IDS_SINCE
    );
    scenario.write(".board/board.json", Item::File(&config));
    scenario
}

#[test]
fn id_find_prints_each_path_that_holds_each_id_and_its_path_after_a_rename() {
    let scenario = board();
    let record = format!(r#"{{"$id": "{ONE}", "$type": "lr/task/v1", "title": "a"}}"#);
    scenario.write("tasks/a.json", Item::File(&record));
    let cache = tempfile::tempdir().unwrap();
    let run = |arguments: &[&str]| board_cached(scenario.workdir(), Some(cache.path()), arguments);
    let found = run(&["id", "find", ONE, TWO]);
    assert_eq!(found.code, 0, "{}", text(&found.stderr));
    assert_eq!(
        text(&found.stdout),
        format!("{ONE} /tasks/a\n{TWO} not found\n")
    );
    // A rename outside Board moves the bytes unchanged.
    scenario
        .write("tasks/b.json", Item::File(&record))
        .write("tasks/a.json", Item::Deleted);
    let found = json(&run(&["id", "find", ONE, "--json"]));
    assert_eq!(found["schema"], "board/id-find-report/v2");
    assert_eq!(
        found["data"]["found"],
        serde_json::json!([{"id": ONE, "paths": ["/tasks/b"]}])
    );
}

#[test]
fn id_find_refuses_text_that_is_not_an_id_and_admits_its_well_formed_twin() {
    let scenario = board();
    let refused = board_cached(scenario.workdir(), None, &["id", "find", "01H8"]);
    assert_eq!(refused.code, 2, "{}", text(&refused.stderr));
    assert!(
        text(&refused.stderr).contains("not a record id"),
        "{}",
        text(&refused.stderr)
    );
    let admitted = board_cached(scenario.workdir(), None, &["id", "find", ONE]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn get_json_prints_the_id_beside_a_record_that_leaves_it_out_and_a_put_of_that_record_keeps_it() {
    let scenario = ids_board();
    let put = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a"],
        br#"{"$type": "lr/task/v1", "title": "a"}"#,
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let answer = got(&board_cached(
        scenario.workdir(),
        None,
        &["get", "/tasks/a", "--json"],
    ));
    let id = answer["id"]
        .as_str()
        .expect("the answer has an id")
        .to_owned();
    assert_eq!(id.len(), 26);
    assert_eq!(answer["record"].get("$id"), None, "{answer}");
    let mut record = answer["record"].clone();
    record["title"] = "b".into();
    let again = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a"],
        record.to_string().as_bytes(),
    );
    assert_eq!(again.code, 0, "{}", text(&again.stderr));
    let answer = got(&board_cached(
        scenario.workdir(),
        None,
        &["get", "/tasks/a", "--json"],
    ));
    assert_eq!(answer["id"], id.as_str());
    assert_eq!(answer["record"]["title"], "b");
}

#[test]
fn a_command_line_put_keeps_a_given_id_that_its_schema_does_not_name() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let record = format!(r#"{{"$id": "{ONE}", "$type": "lr/task/v1", "title": "a"}}"#);
    let put = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a"],
        record.as_bytes(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    assert!(
        !text(&put.stderr).contains("dropped"),
        "{}",
        text(&put.stderr)
    );
    let answer = got(&board_cached(
        scenario.workdir(),
        None,
        &["get", "/tasks/a", "--json"],
    ));
    assert_eq!(answer["id"], ONE);
}

/// The test board, set not to commit, whose `min_board` is `min_board`.
fn configured(min_board: &str) -> Scenario {
    let scenario = board();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {min_board}}}"#
    );
    scenario.write(".board/board.json", Item::File(&config));
    scenario
}

#[test]
fn id_board_says_a_board_has_no_id_and_with_apply_writes_one_that_a_rerun_keeps() {
    let scenario = configured(r#""0.0.0""#);
    let run = |arguments: &[&str]| board_cached(scenario.workdir(), None, arguments);
    let none = run(&["id", "board"]);
    assert_eq!(none.code, 0, "{}", text(&none.stderr));
    assert!(
        text(&none.stdout).contains("no board id"),
        "{}",
        text(&none.stdout)
    );
    assert!(text(&none.stdout).contains("board id board --apply"));
    let unwritten = json(&run(&["id", "board", "--json"]));
    assert_eq!(unwritten["schema"], "board/id-board-report/v1");
    assert_eq!(
        unwritten["data"],
        serde_json::json!({"board_id": null, "written": false})
    );
    let applied = json(&run(&["id", "board", "--apply", "--json"]));
    assert_eq!(applied["data"]["written"], true, "{applied}");
    let id = applied["data"]["board_id"].as_str().unwrap().to_owned();
    assert!(id.parse::<board_model::BoardId>().is_ok(), "{id}");
    let again = run(&["id", "board", "--apply"]);
    assert_eq!(text(&again.stdout), format!("{id}\n"));
    let printed = run(&["id", "board"]);
    assert_eq!(text(&printed.stdout), format!("{id}\n"));
}

#[test]
fn uri_by_id_prints_the_records_uri_by_its_boards_id_and_a_board_with_none_is_refused() {
    let scenario = configured(&format!(r#"{{"board_id": "{ONE}"}}"#));
    let printed = board_cached(scenario.workdir(), None, &["uri", "--by-id", "/tasks/a"]);
    assert_eq!(printed.code, 0, "{}", text(&printed.stderr));
    assert_eq!(text(&printed.stdout), format!("board://~{ONE}/tasks/a\n"));
    let plain = configured(r#""0.0.0""#);
    let refused = board_cached(plain.workdir(), None, &["uri", "--by-id", "/tasks/a"]);
    assert_eq!(refused.code, 1, "{}", text(&refused.stderr));
    assert!(
        text(&refused.stderr).contains("board::uri::no_board_id"),
        "{}",
        text(&refused.stderr)
    );
    assert!(text(&refused.stderr).contains("board id board --apply"));
}
