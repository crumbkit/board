//! A board's id at a put of its configuration: a put that keeps it or adds
//! the first one is written, and one that drops or changes a held id writes
//! nothing (docs/architecture/records/ids/board.md).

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
    let scenario = holding(r#""0.0.0""#);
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
    let codes: Vec<Code> = match &error {
        crate::put::PutError::Batch { refusals, .. } => {
            refusals.iter().map(|lined| lined.code).collect()
        }
        other => vec![other.code()],
    };
    assert_eq!(codes, [Code::ConfigBoardIdChanged], "{error}");
    assert!(held(&scenario).contains(HELD));
    let scenario = holding(r#""0.0.0""#);
    open(&scenario).put_batch(&mut remove.as_bytes()).unwrap();
    assert!(file(&scenario, ".board/board.json").is_none());
}
