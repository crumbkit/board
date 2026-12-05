//! Finding a record by its id, and the board's ids turning on.

use board_model::{RecordId, Source};
use board_scenario::{Item, Scenario};

use crate::IDS_SINCE;
use crate::tests::{open, task};

const ONE: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const TWO: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

fn id(text: &str) -> RecordId {
    text.parse().unwrap()
}

fn with_id(text: &str) -> String {
    task(&format!(r#", "$id": "{text}""#))
}

/// The paths `locate` finds for each of `ids` in the working tree.
fn found(scenario: &Scenario, ids: &[&str]) -> Vec<(String, Vec<String>)> {
    let ids: Vec<RecordId> = ids.iter().map(|text| id(text)).collect();
    let located = open(scenario)
        .locate_ids(&ids, &Source::WorkingTree, None)
        .unwrap();
    (located.into_iter())
        .map(|located| (located.id.to_string(), located.paths))
        .collect()
}

#[test]
fn an_id_is_found_at_its_path_and_at_its_new_path_after_a_rename() {
    let scenario = crate::tests::board();
    scenario.write("tasks/a.json", Item::File(&with_id(ONE)));
    assert_eq!(
        found(&scenario, &[ONE, TWO]),
        [
            (ONE.to_owned(), vec!["/tasks/a".to_owned()]),
            (TWO.to_owned(), vec![])
        ]
    );
    // A rename outside Board moves the bytes unchanged.
    scenario
        .write("done/a.json", Item::File(&with_id(ONE)))
        .write("tasks/a.json", Item::Deleted);
    assert_eq!(
        found(&scenario, &[ONE]),
        [(ONE.to_owned(), vec!["/done/a".to_owned()])]
    );
}

#[test]
fn an_id_in_markdown_frontmatter_is_found_and_two_holders_are_both_listed() {
    let scenario = crate::tests::board();
    let note = format!("---\n$id: {ONE}\n$type: lr/task/v1\ntitle: t\n---\n");
    scenario
        .write("tasks/a.md", Item::File(&note))
        .write("tasks/b.json", Item::File(&with_id(ONE)));
    assert_eq!(
        found(&scenario, &[ONE]),
        [(
            ONE.to_owned(),
            vec!["/tasks/a.md".to_owned(), "/tasks/b".to_owned()]
        )]
    );
}

#[test]
fn ids_are_on_only_when_min_board_holds_ids_true_whatever_date_it_names() {
    let scenario = crate::tests::board();
    let on = |min_board: &str| {
        let config = format!(r#"{{"$type": "board/config/v1", "min_board": {min_board}}}"#);
        scenario.write(".board/board.json", Item::File(&config));
        open(&scenario).ids_on()
    };
    assert!(on(&format!(r#"{{"built": "{IDS_SINCE}", "ids": true}}"#)));
    assert!(on(r#"{"built": "2099-01-01T00:00:00Z", "ids": true}"#));
    // A date at or after IDS_SINCE, as a raise of `min_board` for an
    // unrelated fix names, turns nothing on without the key.
    assert!(!on(&format!(r#"{{"built": "{IDS_SINCE}"}}"#)));
    assert!(!on(r#"{"built": "2099-01-01T00:00:00Z"}"#));
    assert!(!on(&format!(r#""{IDS_SINCE}""#)));
    assert!(!on(&format!(r#"{{"built": "{IDS_SINCE}", "ids": false}}"#)));
    assert!(!on(r#"{"built": "2026-01-01T00:00:00Z"}"#));
    assert!(!on(r#""0.1.0""#));
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1"}"#),
    );
    assert!(!open(&scenario).ids_on());
}

#[test]
fn the_entries_and_records_views_show_each_records_id() {
    let scenario = crate::tests::board();
    scenario
        .write("tasks/a.json", Item::File(&with_id(ONE)))
        .write("tasks/b.json", Item::File(&task("")));
    let board = open(&scenario);
    for view in ["entries", "records"] {
        let sql = format!("SELECT path, id FROM {view} WHERE path LIKE 'tasks/%' ORDER BY path");
        let report = board.query(&sql, 10, None, None).unwrap();
        assert_eq!(
            report.rows,
            [
                vec![serde_json::json!("tasks/a.json"), serde_json::json!(ONE)],
                vec![serde_json::json!("tasks/b.json"), serde_json::Value::Null],
            ],
            "{view}"
        );
    }
}

#[test]
fn a_lookup_finds_an_id_by_the_blobs_id_index_and_then_the_entries_that_hold_the_blob() {
    let scenario = crate::tests::board();
    scenario.write("tasks/a.json", Item::File(&with_id(ONE)));
    let sql = format!(
        "EXPLAIN QUERY PLAN {}",
        crate::id::locating(&[id(ONE)], &Source::WorkingTree)
    );
    let report = open(&scenario).query(&sql, 100, None, None).unwrap();
    let plan: Vec<String> = (report.rows.iter())
        .filter_map(|row| row.last()?.as_str().map(str::to_owned))
        .collect();
    let plan = plan.join("\n");
    assert!(plan.contains("blobs_id"), "{plan}");
    assert!(!plan.contains("SCAN b"), "{plan}");
}

/// A warm lookup of an id among 30,000 records costs about what a query
/// that reads nothing costs on the same board: the snapshot every query
/// takes, and two index probes. The budget is three times the baseline
/// plus 100 ms, so a lookup that scans every record fails and a busy
/// machine, which slows both alike, does not.
#[test]
fn a_warm_lookup_among_thirty_thousand_records_costs_about_what_an_empty_query_does() {
    let scenario = crate::tests::board();
    for folder in 0..30 {
        for record in 0..1000 {
            let id = RecordId::from_bits(folder * 1000 + record + 1);
            let text = format!(r#"{{"$id": "{id}", "$type": "lr/task/v1", "title": "t"}}"#);
            scenario.write(&format!("tasks/{folder}/{record}.json"), Item::File(&text));
        }
    }
    let cache = tempfile::tempdir().unwrap();
    let board = open(&scenario);
    let wanted = [RecordId::from_bits(17_042)];
    let time = |run: &dyn Fn()| {
        let started = std::time::Instant::now();
        run();
        started.elapsed()
    };
    let empty = || {
        board
            .query("SELECT 1", 1, None, Some(cache.path()))
            .unwrap();
    };
    let lookup = || {
        let found = board.locate_ids(&wanted, &Source::WorkingTree, Some(cache.path()));
        assert_eq!(found.unwrap()[0].paths, ["/tasks/17/41"]);
    };
    lookup();
    let baseline = (0..3).map(|_| time(&empty)).min().unwrap();
    let looked = (0..3).map(|_| time(&lookup)).min().unwrap();
    let budget = baseline * 3 + std::time::Duration::from_millis(100);
    assert!(looked <= budget, "{looked:?} against {baseline:?}");
}

/// The build dates of Boards that cannot read `$id`: the commit v0.1.8 was
/// released from, the commit of the Board installed when ids were built
/// (0.1.8+e647e020208c), and main's head when `IDS_SINCE` was set
/// (3e0a80d4). Every build of main before this change's merge is dated at
/// or before the last.
const BUILT_WITHOUT_IDS: [&str; 3] = [
    "2026-11-29T02:20:01Z",
    "2026-11-29T04:26:43Z",
    "2026-11-29T05:07:54Z",
];

/// The build `text` dated `built`, an RFC 3339 timestamp.
fn running(text: &str, built: &str) -> crate::version::Running {
    let seconds = built.parse::<jiff::Timestamp>().unwrap().as_second();
    crate::version::Running::parse(text, Some(seconds)).unwrap()
}

#[test]
fn a_board_whose_ids_are_on_refuses_writes_by_every_board_built_without_ids_and_admits_one_built_since()
 {
    let min_board: crate::version::MinBoard =
        serde_json::from_str(&format!(r#"{{"built": "{IDS_SINCE}", "ids": true}}"#)).unwrap();
    for built in BUILT_WITHOUT_IDS {
        for text in ["0.1.8+e647e020208c", "0.0.0+3e0a80d4"] {
            let gate = min_board.gate(&running(text, built));
            assert!(
                matches!(gate, Some(board_tree::WriteGate::TooOld { .. })),
                "{text} built {built}: {gate:?}"
            );
        }
    }
    let since = min_board.gate(&running("0.1.9+0000000", IDS_SINCE));
    assert!(since.is_none(), "{since:?}");
}

/// The test board, set not to commit, whose `min_board` is `min_board`.
fn configured(min_board: &str) -> Scenario {
    let scenario = crate::tests::board();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "min_board": {min_board}}}"#
    );
    scenario.write(".board/board.json", Item::File(&config));
    scenario
}

fn min_board(scenario: &Scenario) -> serde_json::Value {
    let bytes = std::fs::read(scenario.workdir().join(".board/board.json")).unwrap();
    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["min_board"].clone()
}

#[test]
fn giving_a_board_with_no_id_its_id_keeps_the_version_and_a_second_run_writes_nothing() {
    let scenario = configured(r#""0.0.0""#);
    let given = open(&scenario).give_board_id().unwrap();
    assert!(given.written);
    let id = given.board_id.unwrap().to_string();
    assert_eq!(
        min_board(&scenario),
        serde_json::json!({"version": "0.0.0", "board_id": id})
    );
    let again = open(&scenario).give_board_id().unwrap();
    assert!(!again.written);
    assert_eq!(again.board_id.map(|id| id.to_string()), Some(id.clone()));
    assert_eq!(
        crate::board_id_at(scenario.workdir()).map(|id| id.to_string()),
        Some(id)
    );
}

#[test]
fn giving_a_board_that_holds_an_id_writes_nothing_and_names_the_held_one() {
    let scenario = configured(&format!(r#"{{"board_id": "{ONE}"}}"#));
    let before = min_board(&scenario);
    let given = open(&scenario).give_board_id().unwrap();
    assert!(!given.written);
    assert_eq!(
        given.board_id.map(|id| id.to_string()),
        Some(ONE.to_owned())
    );
    assert_eq!(min_board(&scenario), before);
}

#[test]
fn a_board_with_no_min_board_is_given_an_object_that_holds_only_its_id() {
    // The board commits its puts, so it needs an identity of its own.
    let scenario = crate::tests::board();
    scenario.identified();
    assert_eq!(crate::board_id_at(scenario.workdir()), None);
    let given = open(&scenario).give_board_id().unwrap();
    let id = given.board_id.unwrap().to_string();
    assert_eq!(min_board(&scenario), serde_json::json!({"board_id": id}));
}
