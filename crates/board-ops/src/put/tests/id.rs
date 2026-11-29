//! Record ids at a put: a new record in an id board gets one, a rewrite, a
//! batch move and a rename keep it, and a put that would change it, give it
//! to a second path or write a malformed one writes nothing
//! (docs/architecture/records/ids.md).

use std::sync::{Arc, Mutex};

use board_model::{Code, RecordId, classify};
use board_scenario::{Item, Scenario};

use super::{file, path, put};
use crate::IDS_SINCE;
use crate::put::{Expect, PutError, PutReport};
use crate::tests::{open, task};

const ONE: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const TWO: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

/// The test board with ids on, set not to commit.
fn ids_board() -> Scenario {
    let scenario = crate::tests::board();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {{"built": "{IDS_SINCE}"}}}}"#
    );
    scenario.write(".board/board.json", Item::File(&config));
    scenario
}

/// The test board with ids off, set not to commit.
fn plain_board() -> Scenario {
    super::board()
}

/// The id the file at `physical` holds.
fn id_at(scenario: &Scenario, physical: &str) -> Option<RecordId> {
    let bytes = file(scenario, physical)?;
    classify(physical, Some(&bytes)).id().cloned()
}

fn with_id(id: &str) -> String {
    task(&format!(r#", "$id": "{id}""#))
}

fn batch(scenario: &Scenario, lines: &[String]) -> Result<PutReport, PutError> {
    open(scenario).put_batch(&mut lines.join("\n").as_bytes())
}

fn record_line(at: &str, record: &str) -> String {
    format!(r#"{{"path": "{at}", "record": {record}}}"#)
}

fn remove_line(at: &str) -> String {
    format!(r#"{{"path": "{at}", "remove": true}}"#)
}

/// The code of each refused line of a batch, or of a refused put.
fn codes(error: &PutError) -> Vec<Code> {
    match error {
        PutError::Batch { refusals, .. } => refusals.iter().map(|lined| lined.code).collect(),
        other => vec![other.code()],
    }
}

#[test]
fn a_new_record_in_an_id_board_gets_an_id_and_one_in_a_board_without_ids_gets_none() {
    let scenario = ids_board();
    put(&scenario, "/tasks/a", Expect::Absent, &task("")).unwrap();
    let id = id_at(&scenario, "tasks/a.json").expect("the record has an id");
    let text = String::from_utf8(file(&scenario, "tasks/a.json").unwrap()).unwrap();
    assert!(text.contains(&format!(r#""$id": "{id}""#)), "{text}");
    put(&scenario, "/tasks/b", Expect::Absent, &task("")).unwrap();
    assert_ne!(id_at(&scenario, "tasks/b.json"), Some(id), "ids differ");
    let plain = plain_board();
    put(&plain, "/tasks/a", Expect::Absent, &task("")).unwrap();
    assert_eq!(id_at(&plain, "tasks/a.json"), None);
}

#[test]
fn a_rewrite_without_an_id_keeps_the_stored_one_in_either_board() {
    for scenario in [ids_board(), plain_board()] {
        put(&scenario, "/tasks/a", Expect::Absent, &with_id(ONE)).unwrap();
        put(
            &scenario,
            "/tasks/a",
            Expect::Any,
            &task(r#", "see": "/x""#),
        )
        .unwrap();
        assert_eq!(id_at(&scenario, "tasks/a.json"), ONE.parse().ok());
        put(&scenario, "/tasks/a", Expect::Any, &with_id(ONE)).unwrap();
        assert_eq!(id_at(&scenario, "tasks/a.json"), ONE.parse().ok());
    }
}

#[test]
fn a_put_that_changes_the_stored_id_is_refused_and_writes_nothing() {
    let scenario = ids_board();
    put(&scenario, "/tasks/a", Expect::Absent, &with_id(ONE)).unwrap();
    let before = file(&scenario, "tasks/a.json");
    assert_eq!(
        put(&scenario, "/tasks/a", Expect::Any, &with_id(TWO)).unwrap_err(),
        Code::IdChanged
    );
    assert_eq!(file(&scenario, "tasks/a.json"), before);
}

#[test]
fn a_malformed_id_is_refused_and_writes_nothing_and_its_well_formed_twin_is_written() {
    let scenario = ids_board();
    assert_eq!(
        put(&scenario, "/tasks/a", Expect::Any, &with_id("01H8")).unwrap_err(),
        Code::IdMalformed
    );
    assert_eq!(file(&scenario, "tasks/a.json"), None);
    put(&scenario, "/tasks/a", Expect::Any, &with_id(ONE)).unwrap();
    assert_eq!(id_at(&scenario, "tasks/a.json"), ONE.parse().ok());
}

#[test]
fn an_id_held_at_another_path_is_taken_and_a_batch_that_removes_that_path_moves_it() {
    let scenario = ids_board();
    put(&scenario, "/tasks/a", Expect::Absent, &with_id(ONE)).unwrap();
    let error = open(&scenario)
        .put(&path("/tasks/b"), Expect::Any, with_id(ONE).as_bytes())
        .unwrap_err();
    assert_eq!(error.code(), Code::IdTaken);
    assert!(error.to_string().contains("/tasks/a"), "{error}");
    assert_eq!(file(&scenario, "tasks/b.json"), None);
    batch(
        &scenario,
        &[
            remove_line("/tasks/a"),
            record_line("/tasks/b", &with_id(ONE)),
        ],
    )
    .unwrap();
    assert_eq!(file(&scenario, "tasks/a.json"), None);
    assert_eq!(id_at(&scenario, "tasks/b.json"), ONE.parse().ok());
}

#[test]
fn a_batch_that_removes_a_record_and_writes_its_body_elsewhere_keeps_its_id() {
    let scenario = ids_board();
    put(
        &scenario,
        "/tasks/a",
        Expect::Absent,
        &task(r#", "see": "/x""#),
    )
    .unwrap();
    let id = id_at(&scenario, "tasks/a.json").unwrap();
    batch(
        &scenario,
        &[
            remove_line("/tasks/a"),
            record_line("/tasks/b", &task(r#", "see": "/x""#)),
            record_line("/tasks/c", &task("")),
        ],
    )
    .unwrap();
    assert_eq!(id_at(&scenario, "tasks/b.json"), Some(id.clone()));
    let other = id_at(&scenario, "tasks/c.json").unwrap();
    assert_ne!(other, id, "a different body is a new record");
}

#[test]
fn two_lines_of_one_batch_that_give_one_id_are_refused_and_write_nothing() {
    let scenario = ids_board();
    let error = batch(
        &scenario,
        &[
            record_line("/tasks/a", &with_id(ONE)),
            record_line("/tasks/b", &with_id(ONE)),
        ],
    )
    .unwrap_err();
    assert_eq!(codes(&error), [Code::IdTaken]);
    assert_eq!(file(&scenario, "tasks/a.json"), None);
    batch(
        &scenario,
        &[
            record_line("/tasks/a", &with_id(ONE)),
            record_line("/tasks/b", &with_id(TWO)),
        ],
    )
    .unwrap();
}

#[test]
fn a_renamed_file_keeps_its_id_because_its_bytes_move_unchanged() {
    let scenario = ids_board();
    put(&scenario, "/tasks/a", Expect::Absent, &task("")).unwrap();
    let id = id_at(&scenario, "tasks/a.json").unwrap();
    let bytes = file(&scenario, "tasks/a.json").unwrap();
    scenario
        .write("tasks/b.json", Item::Bytes(&bytes))
        .write("tasks/a.json", Item::Deleted);
    assert_eq!(id_at(&scenario, "tasks/b.json"), Some(id.clone()));
    put(
        &scenario,
        "/tasks/b",
        Expect::Any,
        &task(r#", "see": "/x""#),
    )
    .unwrap();
    assert_eq!(id_at(&scenario, "tasks/b.json"), Some(id));
}

#[test]
fn a_new_record_put_with_new_gets_an_id() {
    let scenario = ids_board();
    let report = open(&scenario)
        .put_new_waiting(&path("/tasks"), task("").as_bytes(), board_tree::LOCK_WAIT)
        .unwrap();
    let written = &report.writes[0].location.path;
    assert!(id_at(&scenario, written).is_some(), "{written}");
}

#[test]
fn a_markdown_record_gets_its_id_in_its_frontmatter_and_keeps_it_on_a_rewrite() {
    let scenario = ids_board();
    let text = "---\n$type: lr/task/v1\ntitle: t\n---\n# A\n";
    open(&scenario)
        .put_file(&path("/tasks/a.md"), Expect::Absent, text.as_bytes())
        .unwrap();
    let id = id_at(&scenario, "tasks/a.md").expect("the frontmatter has an id");
    let written = String::from_utf8(file(&scenario, "tasks/a.md").unwrap()).unwrap();
    assert_eq!(
        written,
        format!("---\n$id: {id}\n$type: lr/task/v1\ntitle: t\n---\n# A\n")
    );
    let edited = "---\n$type: lr/task/v1\ntitle: u\n---\n# A\n";
    open(&scenario)
        .put_file(&path("/tasks/a.md"), Expect::Any, edited.as_bytes())
        .unwrap();
    assert_eq!(id_at(&scenario, "tasks/a.md"), Some(id));
    let note = "# Notes\n";
    open(&scenario)
        .put_file(&path("/notes.md"), Expect::Absent, note.as_bytes())
        .unwrap();
    assert_eq!(file(&scenario, "notes.md").unwrap(), note.as_bytes());
}

#[test]
fn the_config_gets_no_id() {
    let scenario = ids_board();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {{"built": "{IDS_SINCE}"}}}}"#
    );
    put(&scenario, "/.board/board", Expect::Any, &config).unwrap();
    assert_eq!(id_at(&scenario, ".board/board.json"), None);
}

/// A board whose id draws come from `drawn`, in turn.
fn drawing(scenario: &Scenario, drawn: &[&str]) -> crate::Board {
    let mut board = open(scenario);
    let queue: Vec<RecordId> = drawn.iter().rev().map(|id| id.parse().unwrap()).collect();
    let queue = Arc::new(Mutex::new(queue));
    board.draw_ids(move || {
        let mut queue = queue.lock().unwrap();
        let last = queue.len() == 1;
        if last {
            queue[0].clone()
        } else {
            queue.pop().unwrap()
        }
    });
    board
}

#[test]
fn a_fresh_id_held_elsewhere_is_drawn_again_and_three_more_held_draws_exhaust_the_put() {
    let scenario = ids_board();
    put(&scenario, "/tasks/a", Expect::Absent, &with_id(ONE)).unwrap();
    drawing(&scenario, &[ONE, TWO])
        .put(&path("/tasks/b"), Expect::Absent, task("").as_bytes())
        .unwrap();
    assert_eq!(id_at(&scenario, "tasks/b.json"), TWO.parse().ok());
    let error = drawing(&scenario, &[ONE])
        .put(&path("/tasks/c"), Expect::Absent, task("").as_bytes())
        .unwrap_err();
    assert_eq!(error.code(), Code::IdExhausted);
    assert_eq!(file(&scenario, "tasks/c.json"), None);
}
