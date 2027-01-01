//! A board's `types` give its Markdown and JSON files a type by their path
//! (docs/architecture/records/typing.md): `check` validates a matched file
//! against the type's schema, `get`, `ls` and `query` read it as a record,
//! a mounted board types its own files and the root's patterns do not
//! reach them, and a warm index retypes a file it holds when the patterns
//! change.

use board_model::{Code, Kind, LogicalPath, Source};
use board_scenario::{Item, Scenario};
use board_tree::Status;
use serde_json::{Value, json};

use super::{PROJECT_SCHEMA, TASK_SCHEMA, board, open, task};
use crate::{Absent, Board, OpenError};

/// An architecture decision, which needs a title.
const ADR_SCHEMA: &str =
    r#"{"type": "object", "required": ["title"], "properties": {"title": {"type": "string"}}}"#;

/// A decision written for people, with frontmatter that names no type.
const DECISION: &str = "---\ntitle: Use SQLite\nstatus: accepted\n---\n# Use SQLite\n";

/// The `types` most tests use: decisions under `docs/adr/`, then anything
/// else under `docs/` as a project, which admits any object.
fn items() -> Value {
    json!([
        {"paths": ["docs/adr/*"], "type": "lr/adr/v1"},
        {"paths": ["docs/*"], "type": "lr/project/v1"},
    ])
}

/// The test board with the decision type and `types` in its configuration.
fn typed(types: &Value) -> Scenario {
    let scenario = board();
    let config = json!({"$type": "board/config/v1", "types": types});
    scenario
        .write(".board/board.json", Item::File(&config.to_string()))
        .write(".board/types/lr/adr/v1.schema.json", Item::File(ADR_SCHEMA));
    scenario
}

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

/// The kind and status `check` gives each working-tree entry at `paths`.
fn checked(board: &Board, paths: &[&str]) -> Vec<(Kind, Status)> {
    let report = board.check(None, None).unwrap();
    let at = |path: &str| {
        let entry = (report.entries.iter())
            .find(|entry| entry.source == Source::WorkingTree && entry.path == path);
        let entry = entry.unwrap_or_else(|| panic!("{path} is not checked"));
        (entry.kind, entry.status)
    };
    paths.iter().map(|path| at(path)).collect()
}

/// The rows `sql` gives, as JSON.
fn query(board: &Board, sql: &str) -> Vec<Vec<Value>> {
    board.query(sql, crate::MAX_LIMIT, None, None).unwrap().rows
}

#[test]
fn a_matched_markdown_file_is_a_record_of_its_type_and_the_same_bytes_unmatched_are_a_file() {
    let scenario = typed(&items());
    scenario
        .write("docs/adr/1.md", Item::File(DECISION))
        .write("notes/1.md", Item::File(DECISION));
    let board = open(&scenario);
    assert_eq!(
        checked(&board, &["docs/adr/1.md", "notes/1.md"]),
        [(Kind::Record, Status::Ok), (Kind::File, Status::Ok)]
    );
    let rows = query(
        &board,
        "SELECT path, kind, type FROM entries WHERE path IN ('docs/adr/1.md', 'notes/1.md') \
         ORDER BY path",
    );
    assert_eq!(
        rows,
        [
            vec![json!("docs/adr/1.md"), json!("record"), json!("lr/adr/v1")],
            vec![json!("notes/1.md"), json!("file"), Value::Null],
        ]
    );
}

#[test]
fn a_matched_file_its_schema_refuses_is_invalid_and_its_valid_twin_is_ok() {
    let scenario = typed(&items());
    scenario
        .write("docs/adr/1.md", Item::File(DECISION))
        .write("docs/adr/2.md", Item::File("---\nstatus: accepted\n---\n"));
    assert_eq!(
        checked(&open(&scenario), &["docs/adr/1.md", "docs/adr/2.md"]),
        [
            (Kind::Record, Status::Ok),
            (Kind::Record, Status::Degraded(Code::RecordInvalid))
        ]
    );
}

#[test]
fn the_first_matching_item_types_a_file_and_a_file_that_names_its_own_type_keeps_it() {
    let scenario = typed(&items());
    scenario
        .write("docs/plain.md", Item::File("# No frontmatter\n"))
        .write(
            "docs/adr/task.md",
            Item::File("---\n$type: lr/task/v1\ntitle: t\n---\n"),
        )
        .write("docs/main.rs", Item::File("fn main() {}\n"));
    let board = open(&scenario);
    assert_eq!(
        checked(
            &board,
            &["docs/plain.md", "docs/adr/task.md", "docs/main.rs"]
        ),
        [
            (Kind::Record, Status::Ok),
            (Kind::Record, Status::Ok),
            (Kind::File, Status::Ok)
        ]
    );
    let rows = query(
        &board,
        "SELECT path, type FROM records WHERE path IN ('docs/plain.md', 'docs/adr/task.md') \
         ORDER BY path",
    );
    assert_eq!(
        rows,
        [
            vec![json!("docs/adr/task.md"), json!("lr/task/v1")],
            vec![json!("docs/plain.md"), json!("lr/project/v1")],
        ]
    );
}

#[test]
fn a_matched_json_file_with_comments_is_a_record_and_a_matched_array_is_a_bad_type() {
    let scenario = typed(&items());
    scenario
        .write(
            "docs/flow.json",
            Item::File("{\n  // the steps\n  \"steps\": [1, 2,],\n}\n"),
        )
        .write("docs/list.json", Item::File("[1, 2]"));
    assert_eq!(
        checked(&open(&scenario), &["docs/flow.json", "docs/list.json"]),
        [
            (Kind::Record, Status::Ok),
            (Kind::Record, Status::Degraded(Code::RecordBadType))
        ]
    );
}

#[test]
fn a_matched_file_whose_type_has_no_schema_is_unknown_and_an_unmatched_one_is_untouched() {
    let scenario = typed(&json!([{"paths": ["docs/*"], "type": "lr/none/v1"}]));
    scenario
        .write("docs/a.md", Item::File(DECISION))
        .write("notes/a.md", Item::File(DECISION));
    assert_eq!(
        checked(&open(&scenario), &["docs/a.md", "notes/a.md"]),
        [
            (Kind::Record, Status::Degraded(Code::RecordUnknownType)),
            (Kind::File, Status::Ok)
        ]
    );
}

#[test]
fn get_ls_and_records_read_a_matched_file_as_a_record_with_its_type() {
    let scenario = typed(&items());
    scenario.write("docs/adr/1.md", Item::File(DECISION));
    let board = open(&scenario);
    let got = board.get(&path("/docs/adr/1.md")).unwrap();
    let decision = json!({"$type": "lr/adr/v1", "title": "Use SQLite", "status": "accepted"});
    assert_eq!(got.record.unwrap(), decision);
    assert_eq!(got.bytes, DECISION.as_bytes());
    let listed = board.ls(&path("/docs/adr"), None).unwrap().listed;
    assert!(
        matches!(
            &listed[..],
            [crate::Listed::Entry {
                kind: Kind::Record,
                status: Status::Ok,
                ..
            }]
        ),
        "{listed:?}"
    );
    let rows = query(
        &board,
        "SELECT type, body FROM records WHERE path = 'docs/adr/1.md'",
    );
    let [row] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!(row[0], json!("lr/adr/v1"));
    let body: Value = serde_json::from_str(row[1].as_str().unwrap()).unwrap();
    assert_eq!(body, decision);
}

#[test]
fn an_untyped_records_body_is_its_canonical_form_beside_a_typed_one() {
    let scenario = typed(&items());
    scenario.write("docs/adr/1.md", Item::File(DECISION));
    let rows = query(
        &open(&scenario),
        "SELECT body FROM records WHERE path = 'projects/p.json'",
    );
    assert_eq!(
        rows,
        [vec![json!("{\n  \"$type\": \"lr/project/v1\"\n}\n")]]
    );
}

#[test]
fn one_blob_typed_two_ways_reads_as_each_type() {
    let scenario = typed(&items());
    let empty = "# Empty\n";
    scenario
        .write("docs/adr/1.md", Item::File(empty))
        .write("docs/1.md", Item::File(empty));
    let board = open(&scenario);
    assert_eq!(
        checked(&board, &["docs/adr/1.md", "docs/1.md"]),
        [
            (Kind::Record, Status::Degraded(Code::RecordInvalid)),
            (Kind::Record, Status::Ok)
        ]
    );
    let rows = query(
        &board,
        "SELECT json_extract(body, '$.\"$type\"') FROM records \
         WHERE path IN ('docs/1.md', 'docs/adr/1.md') ORDER BY path",
    );
    assert_eq!(
        rows,
        [vec![json!("lr/project/v1")], vec![json!("lr/adr/v1")]]
    );
}

/// A library board whose own `types` give `notes/*.md` the project type,
/// mounted at `/vendor` in a board whose `types` give `docs/*` the project
/// type, and the library. Each holds `docs/a.md` and `notes/a.md`.
fn mounted() -> (Scenario, Scenario) {
    let library = Scenario::new();
    let config = json!({
        "$type": "board/config/v1",
        "types": [{"paths": ["notes/*.md"], "type": "lr/project/v1"}],
    });
    let commit = library.commit(&[
        (".board/board.json", &config.to_string()),
        (".board/types/lr/task/v1.schema.json", TASK_SCHEMA),
        (".board/types/lr/project/v1.schema.json", PROJECT_SCHEMA),
        ("docs/a.md", DECISION),
        ("notes/a.md", DECISION),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    let scenario = typed(&json!([{"paths": ["docs/*"], "type": "lr/project/v1"}]));
    let mount = json!({
        "$type": "board/mount/v1",
        "repo": library.path(),
        "follow": "main",
        "commit": commit.to_string(),
    });
    scenario
        .write("vendor.json", Item::File(&mount.to_string()))
        .write("docs/a.md", Item::File(DECISION))
        .write("notes/a.md", Item::File(DECISION));
    (scenario, library)
}

/// The kind each entry at `paths` has in the source mounted at `/vendor`.
fn mounted_kinds(board: &Board, paths: &[&str]) -> Vec<Kind> {
    let report = board.check(None, None).unwrap();
    let at = |path: &str| {
        let entry = (report.entries.iter()).find(|entry| {
            entry.source != Source::WorkingTree
                && entry.logical.as_ref().map(LogicalPath::as_str) == Some(path)
        });
        entry
            .unwrap_or_else(|| panic!("{path} is not checked"))
            .kind
    };
    paths.iter().map(|path| at(path)).collect()
}

#[test]
fn a_mounted_board_types_its_own_files_and_the_roots_types_do_not_reach_them() {
    let (scenario, _library) = mounted();
    let board = open(&scenario);
    assert_eq!(
        checked(&board, &["docs/a.md", "notes/a.md"]),
        [(Kind::Record, Status::Ok), (Kind::File, Status::Ok)]
    );
    assert_eq!(
        mounted_kinds(&board, &["/vendor/docs/a.md", "/vendor/notes/a.md"]),
        [Kind::File, Kind::Record]
    );
    let got = board.get(&path("/vendor/notes/a.md")).unwrap();
    assert_eq!(got.record.unwrap()["$type"], json!("lr/project/v1"));
}

#[test]
fn a_record_in_the_root_that_names_a_file_in_a_mount_is_listed_by_refs_on_the_file() {
    let (scenario, _library) = mounted();
    scenario.write(
        "tasks/meta.json",
        Item::File(&task(r#", "see": "/vendor/src/main.rs""#)),
    );
    let board = open(&scenario);
    let paths = [path("/vendor/src/main.rs")];
    let mut reports = board.refs(&paths, Absent::Refuse, &[], None, None).unwrap();
    let report = reports.next().unwrap().unwrap();
    let to: Vec<(&str, &[String])> = (report.to.iter())
        .map(|incoming| (incoming.path.as_str(), &incoming.pointers[..]))
        .collect();
    assert_eq!(to, [("tasks/meta.json", &["/see".to_owned()][..])]);
}

#[test]
fn a_warm_index_retypes_an_untouched_file_when_an_item_is_added_and_again_when_it_is_removed() {
    let scenario = board();
    scenario
        .write(".board/types/lr/adr/v1.schema.json", Item::File(ADR_SCHEMA))
        .write("docs/adr/1.md", Item::File(DECISION));
    // Enough entries that a change to one alone would decide only the
    // entries it could alter.
    for n in 0..40 {
        scenario.write(&format!("notes/{n}.md"), Item::File(&format!("# {n}\n")));
    }
    let cache = tempfile::tempdir().unwrap();
    let kinds = |cache: Option<&std::path::Path>| {
        let report = open(&scenario).check(None, cache).unwrap();
        let entry = report
            .entries
            .iter()
            .find(|entry| entry.path == "docs/adr/1.md");
        (entry.unwrap().kind, report.entries)
    };
    let config = |types: &Value| {
        let config = json!({"$type": "board/config/v1", "types": types});
        scenario.write(".board/board.json", Item::File(&config.to_string()));
    };
    assert_eq!(kinds(Some(cache.path())).0, Kind::File);
    config(&items());
    let (kind, warm) = kinds(Some(cache.path()));
    assert_eq!(kind, Kind::Record);
    assert_eq!(warm, kinds(None).1, "warm answers as cold");
    config(&json!([]));
    let (kind, warm) = kinds(Some(cache.path()));
    assert_eq!(kind, Kind::File);
    assert_eq!(warm, kinds(None).1, "warm answers as cold");
}

#[test]
fn a_put_of_types_with_an_empty_pattern_or_a_board_type_is_refused_and_its_twin_is_written() {
    let scenario = board();
    scenario.identified();
    let put = |types: Value| {
        let config = json!({"$type": "board/config/v1", "types": types});
        let at = path("/.board/board");
        let put = open(&scenario).put(&at, crate::Expect::Any, config.to_string().as_bytes());
        put.map(|_| ()).map_err(|error| error.code())
    };
    for refused in [
        json!([{"paths": [""], "type": "lr/adr/v1"}]),
        json!([{"paths": ["docs/*"], "type": "board/note/v1"}]),
        json!([{"paths": ["docs/*"], "type": "lr/adr"}]),
    ] {
        assert_eq!(put(refused.clone()), Err(Code::ConfigInvalid), "{refused}");
    }
    assert_eq!(
        put(json!([{"paths": ["docs/*"], "type": "lr/adr/v1"}])),
        Ok(())
    );
    assert!(!open(&scenario).config().types.is_empty());
}

/// The code a put reports its write degraded with, as `check` would, when
/// it writes a task whose project is `project` in the typed test board
/// holding `docs/p.json` as a project and `docs/adr/1.json` as a decision,
/// neither naming its own type.
fn put_task_naming(project: &str) -> Option<Code> {
    let scenario = typed(&items());
    scenario.identified();
    scenario
        .write("docs/p.json", Item::File(r#"{"title": "p"}"#))
        .write("docs/adr/1.json", Item::File(r#"{"title": "Use SQLite"}"#));
    let record = task(&format!(r#", "project": "{project}""#));
    let put = open(&scenario).put(&path("/tasks/a"), crate::Expect::Any, record.as_bytes());
    let written = put.unwrap().writes.remove(0);
    written.degraded.map(|(code, _)| code)
}

#[test]
fn a_put_that_names_a_file_its_types_make_a_project_where_a_project_is_wanted_writes_it_clean() {
    assert_eq!(put_task_naming("/docs/p"), None);
}

#[test]
fn a_put_that_names_a_file_its_types_make_a_decision_where_a_project_is_wanted_is_a_wrong_type() {
    assert_eq!(put_task_naming("/docs/adr/1"), Some(Code::RefWrongType));
}

#[test]
fn a_board_whose_types_were_left_invalid_by_hand_does_not_open_and_says_why() {
    let scenario = typed(&json!([{"paths": ["docs/*"], "type": "board/note/v1"}]));
    let error = Board::open(scenario.workdir(), None).unwrap_err();
    assert_eq!(error.code(), Code::ConfigInvalid);
    assert!(
        matches!(&error, OpenError::Config { detail, .. } if detail.contains("board/note/v1")),
        "{error}"
    );
    let twin = typed(&items());
    assert!(Board::open(twin.workdir(), None).is_ok());
}

#[test]
fn under_discovers_records_in_a_plain_non_board_mount_with_root_schema_fallback() {
    let plain_repo = Scenario::new();
    let commit = plain_repo.commit(&[
        ("docs/adr/001.md", "# Plain ADR with no frontmatter\n"),
        ("AGENTS.md", "# Repo instructions\n"),
        ("README.md", "# Untyped readme\n"),
    ]);
    let scenario = typed(&json!([
        {"under": "/repos/*", "paths": ["docs/adr/*.md"], "type": "lr/project/v1"},
        {"under": "/repos/plain", "paths": ["AGENTS.md"], "type": "lr/project/v1"},
    ]));
    let mount = json!({
        "$type": "board/mount/v1",
        "repo": plain_repo.path(),
        "follow": "main",
        "commit": commit.to_string(),
    });
    scenario.write("repos/plain.json", Item::File(&mount.to_string()));

    let mut board = open(&scenario);
    board.built_by("test-build");
    let report = board.check(None, None).unwrap();
    let degraded: Vec<_> = report
        .entries
        .iter()
        .filter(|entry| entry.status != Status::Ok)
        .collect();
    assert_eq!(degraded, Vec::<&_>::new());

    assert_eq!(
        mounted_kinds(
            &board,
            &[
                "/repos/plain/docs/adr/001.md",
                "/repos/plain/AGENTS.md",
                "/repos/plain/README.md",
            ]
        ),
        [Kind::Record, Kind::Record, Kind::File]
    );
    let got = board.get(&path("/repos/plain/docs/adr/001.md")).unwrap();
    assert_eq!(got.record.unwrap(), json!({"$type": "lr/project/v1"}));
    let agents = board.get(&path("/repos/plain/AGENTS.md")).unwrap();
    assert_eq!(agents.record.unwrap(), json!({"$type": "lr/project/v1"}));

    let rows = query(
        &board,
        "SELECT logical, type FROM records WHERE logical LIKE '/repos/plain/%' ORDER BY logical",
    );
    assert_eq!(
        rows,
        [
            vec![json!("/repos/plain/AGENTS.md"), json!("lr/project/v1")],
            vec![
                json!("/repos/plain/docs/adr/001.md"),
                json!("lr/project/v1")
            ],
        ]
    );

    let parsed = crate::search::parse("frontmatter").unwrap();
    let statement = crate::search::compile(&parsed, None).unwrap();
    let found = board
        .search(&statement, crate::MAX_LIMIT, None, None)
        .unwrap();
    let hit = found
        .results
        .iter()
        .find(|hit| hit.path == "/repos/plain/docs/adr/001.md")
        .unwrap_or_else(|| panic!("not found in {:?}", found.results));
    assert_eq!(hit.kind.as_deref(), Some("lr/project/v1"));
}

#[test]
fn under_overlay_overrides_mounted_boards_own_types_and_boards_without_under_keep_build_key() {
    let library = Scenario::new();
    let lib_config = json!({
        "$type": "board/config/v1",
        "types": [
            {"paths": ["docs/adr/*.md"], "type": "lr/project/v1"},
            {"paths": ["notes/*.md"], "type": "lr/project/v1"},
        ],
    });
    let commit = library.commit(&[
        (".board/board.json", &lib_config.to_string()),
        (".board/types/lr/project/v1.schema.json", PROJECT_SCHEMA),
        ("docs/adr/1.md", DECISION),
        ("notes/1.md", DECISION),
    ]);
    let scenario = typed(&json!([
        {"under": "/repos/*", "paths": ["docs/adr/*.md"], "type": "lr/adr/v1"},
    ]));
    let mount = json!({
        "$type": "board/mount/v1",
        "repo": library.path(),
        "follow": "main",
        "commit": commit.to_string(),
    });
    scenario.write("repos/lib.json", Item::File(&mount.to_string()));
    let mut with_under = open(&scenario);
    with_under.built_by("v1");
    let report = with_under.check(None, None).unwrap();
    let degraded: Vec<_> = report
        .entries
        .iter()
        .filter(|entry| entry.status != Status::Ok)
        .collect();
    assert_eq!(degraded, Vec::<&_>::new());
    // Layer 1 (`under`) overrides Layer 2 (`library`'s own `types`).
    assert_eq!(
        with_under
            .get(&path("/repos/lib/docs/adr/1.md"))
            .unwrap()
            .record
            .unwrap()["$type"],
        json!("lr/adr/v1")
    );
    // Layer 2 still applies where Layer 1 does not match.
    assert_eq!(
        with_under
            .get(&path("/repos/lib/notes/1.md"))
            .unwrap()
            .record
            .unwrap()["$type"],
        json!("lr/project/v1")
    );

    // Boards without `under` keep the exact existing decision_build string.
    let plain_a = board();
    let plain_b = typed(&items());
    let (mut a, mut b) = (open(&plain_a), open(&plain_b));
    a.built_by("v1");
    b.built_by("v1");
    assert_eq!(a.decision_build(), b.decision_build());
    assert_ne!(with_under.decision_build(), a.decision_build());
}
