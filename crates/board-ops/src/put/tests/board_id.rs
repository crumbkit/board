//! A board's id at a put of its configuration: a put that keeps it or adds
//! the first one is written, and one that drops or changes a held id writes
//! nothing (docs/architecture/records/board-id.md). So does one whose
//! `min_board` this Board cannot read (docs/architecture/writes/minimum.md).

use board_model::Code;
use board_scenario::{Item, Scenario};

use super::{file, put};
use crate::put::Expect;
use crate::tests::open;

const HELD: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const OTHER: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

/// The test board, set not to commit, whose `min_board` is `min_board`.
fn holding(min_board: &str) -> Scenario {
    let scenario = crate::tests::board();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {min_board}}}"#
    );
    scenario.write(".board/board.json", Item::File(&config));
    scenario
}

fn config(min_board: &str) -> String {
    format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "plugins": [], "min_board": {min_board}}}"#
    )
}

fn held(scenario: &Scenario) -> String {
    String::from_utf8(file(scenario, ".board/board.json").unwrap()).unwrap()
}

#[test]
fn a_put_of_the_config_that_drops_a_held_board_id_is_refused_and_its_twin_that_keeps_it_is_written()
{
    let scenario = holding(&format!(r#"{{"version": "0.0.0", "board_id": "{HELD}"}}"#));
    let before = held(&scenario);
    let dropped = put(
        &scenario,
        "/.board/board",
        Expect::Any,
        &config(r#"{"version": "0.0.0"}"#),
    );
    assert_eq!(dropped.unwrap_err(), Code::ConfigBoardIdChanged);
    assert_eq!(held(&scenario), before, "nothing is written");
    let kept = config(&format!(r#"{{"version": "0.0.0", "board_id": "{HELD}"}}"#));
    put(&scenario, "/.board/board", Expect::Any, &kept).unwrap();
    assert!(
        held(&scenario).contains(r#""plugins""#),
        "{}",
        held(&scenario)
    );
}

#[test]
fn a_put_of_the_config_that_changes_a_held_board_id_is_refused_naming_both_ids() {
    let scenario = holding(&format!(r#"{{"board_id": "{HELD}"}}"#));
    let changed = config(&format!(r#"{{"board_id": "{OTHER}"}}"#));
    let error = open(&scenario)
        .put(
            &"/.board/board".parse().unwrap(),
            Expect::Any,
            changed.as_bytes(),
        )
        .unwrap_err();
    assert_eq!(error.code(), Code::ConfigBoardIdChanged);
    let message = error.to_string();
    assert!(
        message.contains(HELD) && message.contains(OTHER),
        "{message}"
    );
}

#[test]
fn a_put_that_gives_a_board_with_no_id_its_first_id_is_written() {
    let scenario = holding(r#"{"version": "0.0.0"}"#);
    let first = config(&format!(r#"{{"version": "0.0.0", "board_id": "{HELD}"}}"#));
    put(&scenario, "/.board/board", Expect::Any, &first).unwrap();
    assert!(held(&scenario).contains(HELD), "{}", held(&scenario));
}

#[test]
fn a_batch_that_removes_the_config_of_a_board_with_an_id_is_refused_and_one_with_none_is_not() {
    let remove = r#"{"path": "/.board/board", "remove": true}"#;
    let scenario = holding(&format!(r#"{{"board_id": "{HELD}"}}"#));
    let error = open(&scenario)
        .put_batch(&mut remove.as_bytes())
        .unwrap_err();
    assert_eq!(
        refused_lines(&error),
        [Code::ConfigBoardIdChanged],
        "{error}"
    );
    assert!(held(&scenario).contains(HELD));
    let scenario = holding(r#"{"version": "0.0.0"}"#);
    open(&scenario).put_batch(&mut remove.as_bytes()).unwrap();
    assert!(file(&scenario, ".board/board.json").is_none());
}

/// The codes of a batch's refused lines.
fn refused_lines(error: &crate::put::PutError) -> Vec<Code> {
    match error {
        crate::put::PutError::Batch { refusals, .. } => {
            refusals.iter().map(|lined| lined.code).collect()
        }
        other => vec![other.code()],
    }
}

#[test]
fn a_put_of_a_min_board_this_board_cannot_read_writes_nothing_and_a_readable_one_is_written() {
    for unreadable in crate::version::tests::UNREADABLE {
        let scenario = holding(r#"{"version": "0.0.0"}"#);
        let before = held(&scenario);
        let given = config(unreadable);
        let error = open(&scenario)
            .put(
                &"/.board/board".parse().unwrap(),
                Expect::Any,
                given.as_bytes(),
            )
            .unwrap_err();
        assert_eq!(error.code(), Code::ConfigInvalid, "{unreadable}");
        let message = error.to_string();
        assert!(
            message.contains("a `min_board` this Board cannot read"),
            "{message}"
        );
        assert_eq!(held(&scenario), before, "{unreadable}: nothing is written");
    }
    let scenario = holding(r#"{"version": "0.0.0"}"#);
    for readable in [
        r#"{"version": "0.0.0"}"#.to_owned(),
        format!(r#"{{"version": "0.0.0", "board_id": "{HELD}"}}"#),
        format!(r#"{{"board_id": "{HELD}"}}"#),
    ] {
        put(&scenario, "/.board/board", Expect::Any, &config(&readable)).unwrap();
    }
    assert!(held(&scenario).contains(r#""plugins""#));
}

#[test]
fn a_batch_with_a_min_board_this_board_cannot_read_writes_no_line_and_its_twin_writes_each() {
    for (min_board, refused) in [(r#""0.0.0""#, true), (r#"{"version": "0.0.0"}"#, false)] {
        let scenario = holding(r#"{"version": "0.0.0"}"#);
        let settings = config(min_board);
        let batch = format!(
            "{}\n{}\n",
            r#"{"path": "/n.md", "text": "hi\n"}"#,
            format_args!(r#"{{"path": "/.board/board", "record": {settings}}}"#)
        );
        let written = open(&scenario).put_batch(&mut batch.as_bytes());
        if refused {
            assert_eq!(refused_lines(&written.unwrap_err()), [Code::ConfigInvalid]);
        } else {
            written.unwrap();
        }
        assert_eq!(file(&scenario, "n.md").is_none(), refused, "{min_board}");
    }
}
