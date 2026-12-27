//! A `board/config/v3` `leave_out` list takes a degraded root-board entry
//! out of `check` when the entry fails on the listed code at a listed path
//! and on no other code. The index keeps whether an entry fails on another
//! code, and an index of the earlier format is not read.

use board_model::Code;
use board_scenario::{Item, Scenario};
use board_tree::Status;
use serde_json::json;

use crate::tests::{board, open};
use crate::{CheckReport, Plugins};

/// A record type with two references to a project, so that one record can
/// fail on a dangling reference and a wrong-type one in either order.
const PAIR_SCHEMA: &str = r#"{
  "type": "object",
  "properties": {
    "a": {"type": "string", "format": "board-ref", "x-board-type": "lr/project/v1"},
    "b": {"type": "string", "format": "board-ref", "x-board-type": "lr/project/v1"}
  }
}"#;

/// The test board with `.board/board.json` a v3 configuration that leaves
/// out dangling references under `docs/`, a task to aim wrong-type
/// references at, and the pair type.
fn leaving() -> Scenario {
    let scenario = board();
    let config = json!({
        "$type": "board/config/v3",
        "leave_out": [{"code": "board::ref::dangling", "paths": ["docs/*"]}],
    });
    scenario
        .write(".board/board.json", Item::File(&config.to_string()))
        .write(
            ".board/types/lr/pair/v1.schema.json",
            Item::File(PAIR_SCHEMA),
        )
        .write(
            "tasks/t.json",
            Item::File(r#"{"$type": "lr/task/v1", "title": "t"}"#),
        );
    scenario
}

/// `check` as the command line runs it, with the index kept in `cache`.
fn check(scenario: &Scenario, cache: Option<&std::path::Path>) -> CheckReport {
    let plugins = Plugins {
        cache,
        ..Plugins::default()
    };
    open(scenario).check_with(None, &plugins).unwrap()
}

/// The status of each entry the report lists at one of `paths`, or `None`
/// for one it does not list.
fn statuses(report: &CheckReport, paths: &[&str]) -> Vec<Option<Status>> {
    let status = |path: &&str| {
        (report.entries.iter())
            .find(|entry| entry.path == *path)
            .map(|entry| entry.status)
    };
    paths.iter().map(status).collect()
}

/// A Markdown record of the pair type whose `a` and `b` are as given.
fn pair(a: &str, b: &str) -> String {
    format!("---\n$type: lr/pair/v1\na: {a}\nb: {b}\n---\n# pair\n")
}

#[test]
fn a_listed_entry_is_left_out_and_counted_and_its_twins_outside_the_paths_or_of_another_code_fail()
{
    let scenario = leaving();
    scenario
        .write("docs/gone.md", Item::File("# a\n\nSee [g](missing.md).\n"))
        .write("notes/gone.md", Item::File("# b\n\nSee [g](missing.md).\n"))
        .write("docs/wrong.json", Item::File(&pair_json("/tasks/t")));
    let report = check(&scenario, None);
    assert_eq!(
        report.left_out,
        [("docs/gone.md".to_owned(), Code::RefDangling)]
    );
    let paths = ["docs/gone.md", "notes/gone.md", "docs/wrong.json"];
    assert_eq!(
        statuses(&report, &paths),
        [
            None,
            Some(Status::Degraded(Code::RefDangling)),
            Some(Status::Degraded(Code::RefWrongType)),
        ]
    );
    assert!(report.problems());
    // The twin: with only the listed entry, nothing fails.
    (scenario.write("notes/gone.md", Item::Deleted)).write("docs/wrong.json", Item::Deleted);
    let report = check(&scenario, None);
    assert_eq!(report.left_out.len(), 1);
    assert!(!report.problems(), "{:?}", report.entries);
}

/// A JSON record of the pair type whose `a` is `a`.
fn pair_json(a: &str) -> String {
    json!({"$type": "lr/pair/v1", "a": a}).to_string()
}

#[test]
fn an_entry_failing_on_a_left_out_code_and_another_still_fails_in_either_order() {
    let scenario = leaving();
    scenario
        .write("docs/first.md", Item::File(&pair("/gone", "/tasks/t")))
        .write("docs/second.md", Item::File(&pair("/tasks/t", "/gone")))
        .write(
            "docs/linked.md",
            Item::File(
                "---\n$type: lr/task/v1\ntitle: t\nproject: /tasks/t\n---\n[g](missing.md)\n",
            ),
        )
        // The twin: both references dangle, so only the listed code fails.
        .write("docs/both.md", Item::File(&pair("/gone", "/lost")));
    let report = check(&scenario, None);
    let paths = ["docs/first.md", "docs/second.md", "docs/linked.md"];
    for (path, status) in paths.iter().zip(statuses(&report, &paths)) {
        assert!(
            matches!(status, Some(Status::Degraded(_))),
            "{path}: {status:?}"
        );
    }
    assert_eq!(
        report.left_out,
        [("docs/both.md".to_owned(), Code::RefDangling)]
    );
}

#[test]
fn a_record_whose_links_fail_on_another_code_than_its_body_still_fails() {
    let scenario = board();
    let config = json!({
        "$type": "board/config/v3",
        "leave_out": [{"code": "board::record::invalid", "paths": ["docs/*"]}],
    });
    let invalid = |body: &str| format!("---\n$type: lr/task/v1\ntitle: 1\n---\n{body}");
    scenario
        .write(".board/board.json", Item::File(&config.to_string()))
        .write("docs/linked.md", Item::File(&invalid("[g](missing.md)\n")))
        // The twin: invalid with no link that fails, so it is left out.
        .write("docs/alone.md", Item::File(&invalid("# alone\n")));
    let report = check(&scenario, None);
    assert_eq!(
        statuses(&report, &["docs/linked.md"]),
        [Some(Status::Degraded(Code::RecordInvalid))]
    );
    assert_eq!(
        report.left_out,
        [("docs/alone.md".to_owned(), Code::RecordInvalid)]
    );
}

#[test]
fn a_json_file_with_a_conflict_marker_in_a_left_out_folder_still_fails() {
    let scenario = leaving();
    scenario.write("docs/c.json", Item::File("{\n<<<<<<< HEAD\n}\n"));
    let report = check(&scenario, None);
    assert_eq!(
        statuses(&report, &["docs/c.json"]),
        [Some(Status::Degraded(Code::JsonMergeConflict))]
    );
    assert_eq!(report.left_out, Vec::<(String, Code)>::new());
}

#[test]
fn a_mixed_entry_fails_warm_from_the_index_and_after_an_index_of_the_earlier_format() {
    let scenario = leaving();
    scenario.write("docs/first.md", Item::File(&pair("/gone", "/tasks/t")));
    let cache = Scenario::new();
    let fails = |report: &CheckReport| {
        let status = statuses(report, &["docs/first.md"]);
        matches!(status[..], [Some(Status::Degraded(_))]) && report.left_out.is_empty()
    };
    assert!(fails(&check(&scenario, Some(cache.workdir()))));
    let warm = check(&scenario, Some(cache.workdir()));
    assert_eq!(warm.work.decided, 0, "the warm check reads the kept rows");
    assert!(fails(&warm));
    // An earlier Board wrote its index under the earlier format's name,
    // which this Board does not read; it builds one of its own format.
    let root = std::fs::canonicalize(scenario.workdir()).unwrap();
    let file = board_index::location(cache.workdir(), &root);
    let earlier = format!("index-{}.sqlite", board_index::INDEX_VERSION - 1);
    let inside = |path: &std::path::Path| {
        let inside = path.strip_prefix(cache.workdir()).unwrap();
        inside.to_str().unwrap().to_owned()
    };
    let bytes = std::fs::read(&file).unwrap();
    cache.write(&inside(&file.with_file_name(earlier)), Item::Bytes(&bytes));
    for suffix in ["", "-wal", "-shm"] {
        let path = std::path::PathBuf::from(format!("{}{suffix}", file.display()));
        if path.exists() {
            cache.write(&inside(&path), Item::Deleted);
        }
    }
    let upgraded = check(&scenario, Some(cache.workdir()));
    assert!(fails(&upgraded));
    assert!(
        upgraded.work.decided > 0,
        "the upgraded check decides afresh"
    );
    assert!(file.exists(), "{}", file.display());
}

#[test]
fn leave_out_is_refused_before_v3_with_an_unknown_code_or_without_paths_and_its_twin_is_read() {
    let entry = json!({"code": "board::ref::dangling", "paths": ["docs/*"]});
    let refused = [
        json!({"$type": "board/config/v1", "leave_out": [entry]}),
        json!({"$type": "board/config/v2", "leave_out": [entry]}),
        json!({"$type": "board/config/v3", "leave_out": [{"code": "board::ref::nope", "paths": ["docs/*"]}]}),
        json!({"$type": "board/config/v3", "leave_out": [{"code": "board::ref::dangling"}]}),
        json!({"$type": "board/config/v3", "leave_out": [{"code": "board::ref::dangling", "paths": []}]}),
    ];
    for config in refused {
        assert!(
            crate::board::Config::from_value(&config).is_none(),
            "{config}"
        );
    }
    let admitted = json!({"$type": "board/config/v3", "leave_out": [entry]});
    let config = crate::board::Config::from_value(&admitted).unwrap();
    assert_eq!(config.leave_out.len(), 1);
    assert!(crate::board::Config::holds(&admitted));
}
