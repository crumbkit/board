//! A board id a hand edit broke.

use board_scenario::Item;

use super::{board, board_cached, board_with, text};

const ONE: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";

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
