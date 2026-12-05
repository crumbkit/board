//! The id `board get` and `board put` carry, and a board id a hand edit
//! broke.

use board_scenario::{Item, Scenario};

use super::get::got;
use super::{board, board_cached, board_with, text};

const ONE: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";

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

#[test]
fn a_malformed_board_id_keeps_reads_and_restoring_the_file_from_its_log_lets_writes_run() {
    let scenario = board();
    scenario.identified();
    let held = format!(r#"{{"$type": "board/config/v1", "min_board": {{"board_id": "{ONE}"}}}}"#);
    let task = r#"{"$type": "lr/task/v1", "title": "a"}"#;
    let files = [(".board/board.json", held.as_str()), ("tasks/a.json", task)];
    let commit = scenario.commit(&files);
    for (path, text) in files {
        scenario.write(path, Item::File(text));
    }
    let edited = held.replace(ONE, &ONE.to_uppercase());
    scenario.write(".board/board.json", Item::File(&edited));
    let run = |arguments: &[&str]| board_cached(scenario.workdir(), None, arguments);
    for arguments in [
        &["get", "/tasks/a"][..],
        &["log", "/.board/board"],
        &["check"],
    ] {
        let read = run(arguments);
        assert_eq!(read.code, 0, "{arguments:?}: {}", text(&read.stderr));
    }
    let logged = text(&run(&["log", "/.board/board"]).stdout);
    assert!(logged.contains(&commit.to_string()), "{logged}");
    let record = br#"{"$type": "lr/task/v1", "title": "b"}"#;
    let refused = board_with(scenario.workdir(), None, &["put", "/tasks/b"], record);
    assert_eq!(refused.code, 1);
    assert!(
        text(&refused.stderr).contains("board::config::min_board_unreadable"),
        "{}",
        text(&refused.stderr)
    );
    // The refusal names the recovery: `board log /.board/board` names the
    // commit, and `git checkout <commit> -- .board/board.json` writes the
    // file as that commit holds it.
    for named in [
        "board log /.board/board",
        "git checkout <commit> -- .board/board.json",
    ] {
        assert!(
            text(&refused.stderr).contains(named),
            "{}",
            text(&refused.stderr)
        );
    }
    let committed = scenario.head().unwrap().files[".board/board.json"].clone();
    assert_eq!(scenario.head().unwrap().id, commit);
    let committed = String::from_utf8(committed).unwrap();
    scenario.write(".board/board.json", Item::File(&committed));
    let written = board_with(scenario.workdir(), None, &["put", "/tasks/b"], record);
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
}
