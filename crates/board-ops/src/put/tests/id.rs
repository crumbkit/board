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
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {{"built": "{IDS_SINCE}", "ids": true}}}}"#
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
fn a_new_record_gets_no_id_when_min_board_names_a_late_date_without_ids_and_one_with_ids_gets_one()
{
    let scenario = crate::tests::board();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {{"built": "{IDS_SINCE}"}}}}"#
    );
    scenario.write(".board/board.json", Item::File(&config));
    put(&scenario, "/tasks/a", Expect::Absent, &task("")).unwrap();
    assert_eq!(id_at(&scenario, "tasks/a.json"), None);
    let twin = ids_board();
    put(&twin, "/tasks/a", Expect::Absent, &task("")).unwrap();
    assert!(id_at(&twin, "tasks/a.json").is_some());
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
        format!("---\n$id: \"{id}\"\n$type: lr/task/v1\ntitle: t\n---\n# A\n")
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
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {{"built": "{IDS_SINCE}", "ids": true}}}}"#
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

/// A task whose canonical form is 10 bytes under the largest record Board
/// reads, so the `$id` a put adds takes it over.
fn nearly_full() -> String {
    let empty = r#"{"$type": "lr/task/v1", "title": ""}"#;
    let room = board_model::MAX_RECORD_BYTES - 10;
    let value: serde_json::Value = serde_json::from_str(empty).unwrap();
    let pad = room - board_model::canonical_json(&value).as_str().len();
    format!(
        r#"{{"$type": "lr/task/v1", "title": "{}"}}"#,
        "a".repeat(pad)
    )
}

#[test]
fn a_record_its_id_takes_over_the_largest_readable_size_is_refused_and_its_twin_without_ids_is_written()
 {
    let record = nearly_full();
    let scenario = ids_board();
    let error = put(&scenario, "/tasks/a", Expect::Absent, &record).unwrap_err();
    assert_eq!(error, Code::JsonTooLarge);
    assert_eq!(file(&scenario, "tasks/a.json"), None);
    let plain = plain_board();
    put(&plain, "/tasks/a", Expect::Absent, &record).unwrap();
    let written = file(&plain, "tasks/a.json").unwrap();
    assert_eq!(written.len(), board_model::MAX_RECORD_BYTES - 10);
}

#[test]
fn a_batch_moves_a_markdown_records_id_only_to_a_file_with_its_body_too() {
    let scenario = ids_board();
    let text = "---\n$type: lr/task/v1\ntitle: t\n---\n# A\n";
    open(&scenario)
        .put_file(&path("/tasks/a.md"), Expect::Absent, text.as_bytes())
        .unwrap();
    let id = id_at(&scenario, "tasks/a.md").unwrap();
    let line = |at: &str, text: &str| serde_json::json!({"path": at, "text": text}).to_string();
    batch(
        &scenario,
        &[
            remove_line("/tasks/a.md"),
            line(
                "/tasks/b.md",
                "---\n$type: lr/task/v1\ntitle: t\n---\n# B\n",
            ),
            line("/tasks/c.md", text),
        ],
    )
    .unwrap();
    assert_eq!(id_at(&scenario, "tasks/c.md"), Some(id.clone()));
    let other = id_at(&scenario, "tasks/b.md").expect("a new record gets an id");
    assert_ne!(other, id, "another body is another record");
}

/// A warm put that gives a new record a fresh id among 30,000 records that
/// hold ids costs about what a rewrite that keeps a stored id costs, which
/// looks nothing up, plus one warm query: the refresh of the index kept
/// under the board's cache, and a probe for the new id. The puts parse only
/// the few records the puts before them wrote, where a put that built the
/// index in memory would parse all 30,000 each time. The time budget is three times that plus 100 ms, so a
/// busy machine, which slows both alike, does not fail it.
#[test]
fn a_warm_put_that_draws_an_id_among_thirty_thousand_records_costs_about_a_warm_query_more() {
    let scenario = ids_board();
    for folder in 0..30 {
        for record in 0..1000 {
            let id = RecordId::from_bits(folder * 1000 + record + 1);
            let text = format!(r#"{{"$id": "{id}", "$type": "lr/task/v1", "title": "t"}}"#);
            scenario.write(&format!("tasks/{folder}/{record}.json"), Item::File(&text));
        }
    }
    let cache = tempfile::tempdir().unwrap();
    let mut board = open(&scenario);
    board.index_in(Some(cache.path().to_path_buf()));
    let time = |run: &mut dyn FnMut()| {
        let started = std::time::Instant::now();
        run();
        started.elapsed()
    };
    let mut drawn = 0;
    let mut fresh = || {
        drawn += 1;
        let at = path(&format!("/new/{drawn}"));
        board.put(&at, Expect::Absent, task("").as_bytes()).unwrap();
    };
    fresh();
    let _ = board.take_trace();
    let looked = (0..3).map(|_| time(&mut fresh)).min().unwrap();
    let parsed = board.take_trace().work.get("parsed").copied();
    assert!(
        parsed.unwrap_or(0) <= 10,
        "the warm puts parsed {parsed:?} blobs"
    );
    let mut kept = || {
        let at = path("/tasks/17/41");
        board.put(&at, Expect::Any, task("").as_bytes()).unwrap();
    };
    let rewrite = (0..3).map(|_| time(&mut kept)).min().unwrap();
    let mut empty = || {
        board
            .query("SELECT 1", 1, None, Some(cache.path()))
            .unwrap();
    };
    let query = (0..3).map(|_| time(&mut empty)).min().unwrap();
    let budget = (rewrite + query) * 3 + std::time::Duration::from_millis(100);
    assert!(
        looked <= budget,
        "{looked:?} against a rewrite of {rewrite:?} and a query of {query:?}"
    );
    assert!(id_at(&scenario, "new/3.json").is_some());
}
