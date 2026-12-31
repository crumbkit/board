//! `put --batch`: every line is checked and every expect compared before
//! anything is written, and the writes share one commit.

use std::time::Duration;

use board_model::{Code, Lined, RefusalCode};
use board_scenario::Item;
use board_tree::LOCK_WAIT;

use super::{board, canonical, committing, file};
use crate::put::{Checked, MAX_BATCH_LINES, PutError, PutReport, Schemas};
use crate::tests::{NOTE, NOTE_SCHEMA_PATH, open, task};

fn line(path: &str, expect: Option<&str>, record: &str) -> String {
    let expect = expect.map_or_else(String::new, |expect| format!(r#""expect": "{expect}", "#));
    format!(r#"{{"path": "{path}", {expect}"record": {record}}}"#) + "\n"
}

/// A batch line that writes `text` as a file.
fn text_line(path: &str, text: &str) -> String {
    let text = serde_json::Value::String(text.to_owned());
    format!(r#"{{"path": "{path}", "text": {text}}}"#) + "\n"
}

fn batch(scenario: &board_scenario::Scenario, input: &str) -> Result<PutReport, PutError> {
    open(scenario).put_batch(&mut input.as_bytes())
}

/// A strict batch, which refuses a line Board would otherwise write with a
/// warning.
fn strict_batch(scenario: &board_scenario::Scenario, input: &str) -> Result<PutReport, PutError> {
    let mut board = open(scenario);
    board.put_strictly();
    board.put_batch(&mut input.as_bytes())
}

/// The refusals of a refused batch, as (line, code).
fn refused(result: Result<PutReport, PutError>) -> (Code, Vec<(usize, Code)>) {
    match result.unwrap_err() {
        PutError::Batch { code, refusals } => (
            code,
            refusals
                .iter()
                .map(|Lined { line, code, .. }| (*line, *code))
                .collect(),
        ),
        other => panic!("not a batch refusal: {other}"),
    }
}

#[test]
fn a_batch_writes_every_line_in_order_with_one_commit() {
    let scenario = committing();
    let input = line("/tasks/a", Some("none"), &task(""))
        + "\n"
        + &line("/tasks/b", None, &task(r#", "see": "/tasks/a""#));
    let report = batch(&scenario, &input).unwrap();
    let displays: Vec<String> = report
        .writes
        .iter()
        .map(|written| written.display.to_string())
        .collect();
    assert_eq!(displays, ["/tasks/a", "/tasks/b"]);
    let head = scenario.head().unwrap();
    assert_eq!(Some(head.id), report.commit);
    assert_eq!(head.message, "board put --batch (2 lr/task/v1)");
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        ["tasks/a.json", "tasks/b.json"]
    );
    assert_eq!(head.files["tasks/a.json"], canonical(&task("")));
}

#[test]
fn a_batch_writes_records_and_files_in_one_commit_and_the_record_s_references_resolve_to_the_files()
{
    let scenario = committing();
    let input = line(
        "/reports/r1",
        Some("none"),
        &task(r#", "see": "/reports/r1/notes.md""#),
    ) + &text_line("/reports/r1/notes.md", "# Notes\n")
        + &text_line("/reports/r1/data.csv", "a,b\n1,2\n")
        + &text_line("/reports/r1/log.txt", "ok\n");
    let report = batch(&scenario, &input).unwrap();
    let displays: Vec<String> = report
        .writes
        .iter()
        .map(|written| written.display.to_string())
        .collect();
    assert_eq!(
        displays,
        [
            "/reports/r1",
            "/reports/r1/notes.md",
            "/reports/r1/data.csv",
            "/reports/r1/log.txt"
        ]
    );
    assert!(
        report
            .writes
            .iter()
            .all(|written| written.degraded.is_none())
    );
    let head = scenario.head().unwrap();
    assert_eq!(Some(head.id), report.commit);
    assert_eq!(head.message, "board put --batch (1 lr/task/v1, 3 files)");
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        [
            "reports/r1.json",
            "reports/r1/data.csv",
            "reports/r1/log.txt",
            "reports/r1/notes.md"
        ]
    );
    assert_eq!(head.files["reports/r1/notes.md"], b"# Notes\n");
    assert_eq!(
        file(&scenario, "reports/r1/data.csv").unwrap(),
        b"a,b\n1,2\n"
    );
    let files = text_line("/a.md", "a") + &text_line("/b.md", "b");
    assert_eq!(
        scenario.head().unwrap().message,
        "board put --batch (1 lr/task/v1, 3 files)"
    );
    batch(&scenario, &files).unwrap();
    assert_eq!(
        scenario.head().unwrap().message,
        "board put --batch (2 files)"
    );
}

#[test]
fn a_line_with_both_record_and_text_or_neither_is_refused_and_a_line_with_one_is_admitted() {
    let scenario = board();
    let both = format!(
        r#"{{"path": "/n.md", "record": {}, "text": "x"}}"#,
        task("")
    ) + "\n";
    let neither = "{\"path\": \"/n.md\"}\n";
    let json_named = text_line("/n.json", "x");
    let result = batch(&scenario, &(both + neither + &json_named));
    let messages: Vec<String> = match &result {
        Err(PutError::Batch { refusals, .. }) => {
            refusals.iter().map(|lined| lined.message.clone()).collect()
        }
        other => panic!("not a batch refusal: {other:?}"),
    };
    assert_eq!(
        messages[..2],
        [
            "the line is not {path, expect, record}, {path, expect, text}, {path, expect, remove} or {new, record}: it holds both record and text",
            "the line is not {path, expect, record}, {path, expect, text}, {path, expect, remove} or {new, record}: it holds no record or text and does not remove",
        ]
    );
    let (code, refusals) = refused(result);
    assert_eq!(code, Code::PutInvalid);
    assert_eq!(
        refusals,
        [
            (1, Code::PutInvalid),
            (2, Code::PutInvalid),
            (3, Code::PutNotAFile)
        ]
    );
    assert!(file(&scenario, "n.md").is_none());
    let twin = text_line("/n.md", "x");
    assert_eq!(batch(&scenario, &twin).unwrap().writes.len(), 1);
    assert_eq!(file(&scenario, "n.md").unwrap(), b"x");
}

#[test]
fn a_text_line_holding_nul_is_refused_and_the_same_line_without_it_is_admitted() {
    let scenario = board();
    let (_, refusals) = refused(strict_batch(&scenario, &text_line("/n.md", "a\0b")));
    assert_eq!(refusals, [(1, Code::PutNul)]);
    assert!(file(&scenario, "n.md").is_none());
    assert_eq!(
        batch(&scenario, &text_line("/n.md", "ab"))
            .unwrap()
            .writes
            .len(),
        1
    );
}

#[test]
fn a_strict_batch_with_one_invalid_record_writes_nothing_and_its_twin_writes_all() {
    let scenario = board();
    let valid = line("/tasks/a", None, &task(""));
    let invalid = line("/tasks/b", None, r#"{"$type": "lr/task/v1", "title": 1}"#);
    let (code, refusals) = refused(strict_batch(&scenario, &(valid.clone() + &invalid)));
    assert_eq!(code, Code::PutInvalid);
    assert_eq!(refusals, [(2, Code::RecordInvalid)]);
    assert!(file(&scenario, "tasks/a.json").is_none());
    let twin = line("/tasks/b", None, &task(""));
    assert_eq!(batch(&scenario, &(valid + &twin)).unwrap().writes.len(), 2);
}

#[test]
fn every_refused_line_is_listed_with_its_own_code() {
    let scenario = board();
    let input = [
        line("/tasks/a", None, &task("")),
        "not json\n".to_owned(),
        r#"{"path": "/tasks/c", "record": {"$type": "lr/task/v1", "title": "t"}, "extra": 1}"#
            .to_owned()
            + "\n",
        line("/tasks/d", Some("xyz"), &task("")),
        line(
            "/tasks/e",
            None,
            r#"{"$type": "lr/task/v1", "title": 1.00000000000000000001}"#,
        ),
        line("/tasks/f", None, r#"{"$type": "lr/nothing/v1"}"#),
    ]
    .concat();
    let (code, refusals) = refused(strict_batch(&scenario, &input));
    assert_eq!(code, Code::PutInvalid);
    assert_eq!(
        refusals,
        [
            (2, Code::JsonParse),
            (3, Code::PutInvalid),
            (4, Code::PutInvalid),
            (5, Code::JsonLossyNumber),
            (6, Code::RecordUnknownType),
        ]
    );
    assert!(file(&scenario, "tasks/a.json").is_none());
}

#[test]
fn a_stale_expect_refuses_the_batch_and_lists_its_lines() {
    let scenario = board();
    let existing = batch(&scenario, &line("/tasks/a", None, &task("")))
        .unwrap()
        .writes[0]
        .blob
        .to_string();
    let stale = line("/tasks/b", None, &task(""))
        + &line("/tasks/a", Some("none"), &task(r#", "see": "/x""#));
    let (code, refusals) = refused(batch(&scenario, &stale));
    assert_eq!(code, Code::PutStale);
    assert_eq!(refusals, [(2, Code::PutStale)]);
    assert!(file(&scenario, "tasks/b.json").is_none());
    let fresh = line("/tasks/b", None, &task(""))
        + &line("/tasks/a", Some(&existing), &task(r#", "see": "/x""#));
    assert_eq!(batch(&scenario, &fresh).unwrap().writes.len(), 2);
}

#[test]
fn a_stale_line_names_what_it_found_in_its_own_fields_and_a_line_expecting_that_is_admitted() {
    let scenario = board();
    let held = batch(&scenario, &line("/tasks/a", None, &task("")))
        .unwrap()
        .writes[0]
        .blob
        .to_string();
    let stale =
        line("/tasks/a", Some("none"), &task("")) + &line("/tasks/b", Some(&held), &task(""));
    let refusal = batch(&scenario, &stale).unwrap_err().refusal();
    assert_eq!(refusal.code, RefusalCode::Board(Code::PutStale));
    assert_eq!(
        refusal.fields["refusals"],
        serde_json::json!([
            {
                "line": 1,
                "code": "board::put::stale",
                "message": format!("/tasks/a is not what --expect says: it holds {held}"),
                "fields": { "path": "/tasks/a", "blob": held, "found": held },
            },
            {
                "line": 2,
                "code": "board::put::stale",
                "message": "/tasks/b is not what --expect says: it holds nothing",
                "fields": { "path": "/tasks/b", "found": null },
            },
        ])
    );
    let admitted =
        line("/tasks/a", Some(&held), &task("")) + &line("/tasks/b", Some("none"), &task(""));
    assert_eq!(batch(&scenario, &admitted).unwrap().writes.len(), 2);
}

#[test]
fn two_lines_that_write_one_file_are_refused_and_two_files_are_admitted() {
    let scenario = board();
    scenario.write(
        "links/a.json",
        board_scenario::Item::File(r#"{"$type": "board/mount/v1", "path": "/tasks/a"}"#),
    );
    scenario.write("tasks/a.json", board_scenario::Item::File(&task("")));
    let same = line("/tasks/a", None, &task("")) + &line("/links/a", None, &task(""));
    let refusal = batch(&scenario, &same).unwrap_err().refusal();
    assert_eq!(refusal.code, RefusalCode::Board(Code::PutInvalid));
    assert_eq!(
        refusal.fields["refusals"],
        serde_json::json!([{
            "line": 2,
            "code": "board::put::invalid",
            "message": "it writes /links/a, the same file as line 1's /tasks/a",
            "fields": { "path": "/links/a" },
        }])
    );
    let apart = line("/tasks/a", None, &task("")) + &line("/tasks/b", None, &task(""));
    assert!(batch(&scenario, &apart).is_ok());
}

#[test]
fn a_batch_of_more_than_the_most_lines_is_refused_and_one_of_exactly_that_many_is_admitted() {
    let scenario = board();
    let most = "\n".repeat(MAX_BATCH_LINES);
    assert_eq!(batch(&scenario, &most).unwrap().writes, []);
    let over = most + "\n";
    let refusal = batch(&scenario, &over).unwrap_err();
    assert!(matches!(refusal, PutError::TooManyLines));
    assert_eq!(refusal.code(), Code::PutInvalid);
}

#[test]
fn a_batch_over_the_most_lines_is_refused_whole_and_leaves_head_and_the_working_tree_as_they_were()
{
    let file_line = |at: usize| format!(r#"{{"path": "/f/a{at:05}.txt", "text": "x\n"}}"#) + "\n";
    let valid: String = (0..=MAX_BATCH_LINES).map(file_line).collect();
    // Line 11,000 of 12,000 is one Board refuses.
    let refusable: String = (0..12_000)
        .map(|at| match at {
            10_999 => {
                "{\"path\": \"/f/z\", \"record\": {\"$type\": \"board/nope/v1\"}}\n".to_owned()
            }
            at => file_line(at),
        })
        .collect();
    for input in [valid, refusable] {
        let scenario = committing();
        scenario.commit(&[("notes.md", "committed")]);
        let head = scenario.head().map(|head| head.id);
        let refusal = batch(&scenario, &input).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            format!("a batch holds more than {MAX_BATCH_LINES} lines")
        );
        assert_eq!(refusal.code(), Code::PutInvalid);
        assert_eq!(scenario.head().map(|head| head.id), head, "no commit");
        assert!(!scenario.workdir().join("f").exists(), "no file written");
    }
}

#[test]
fn an_empty_batch_writes_nothing_and_makes_no_commit() {
    let scenario = committing();
    let report = batch(&scenario, "").unwrap();
    assert_eq!((report.writes.len(), report.commit), (0, None));
    assert!(scenario.head().is_none());
}

#[test]
fn line_numbers_count_blank_lines() {
    let scenario = board();
    let input = "\n\n".to_owned() + &line("/tasks/a", None, r#"{"$type": "lr/task/v1"}"#);
    assert_eq!(
        refused(strict_batch(&scenario, &input)).1,
        [(3, Code::RecordInvalid)]
    );
}

#[test]
fn a_line_over_the_record_limit_is_too_large_and_one_at_it_is_admitted() {
    let scenario = board();
    let sized = |bytes: usize| {
        let empty = line("/tasks/a", None, &task("")).len() - 1;
        let title = "t".repeat(bytes - empty + 1);
        line(
            "/tasks/a",
            None,
            &format!(r#"{{"$type": "lr/task/v1", "title": "{title}"}}"#),
        )
    };
    let at = sized(board_model::MAX_RECORD_BYTES);
    assert_eq!(at.len(), board_model::MAX_RECORD_BYTES + 1);
    batch(&scenario, &at).unwrap();
    let over = sized(board_model::MAX_RECORD_BYTES + 1);
    assert_eq!(
        refused(batch(&scenario, &over)).1,
        [(1, Code::JsonTooLarge)]
    );
}

#[test]
fn a_line_over_the_record_limit_is_read_no_further_than_two_bytes_past_it() {
    let limit = board_model::MAX_RECORD_BYTES;
    let mut input = std::io::Cursor::new(vec![b'x'; 2 * limit]);
    let lines = crate::Board::read_lines(&mut input).unwrap();
    let [Err(refused)] = lines.as_slice() else {
        panic!("the line is not refused alone");
    };
    assert_eq!((refused.line, refused.code), (1, Code::JsonTooLarge));
    assert_eq!(input.position(), limit as u64 + 2);
}

#[test]
fn two_lines_differing_only_in_case_collide_and_two_names_are_admitted() {
    let scenario = board();
    let folded = line("/tasks/a", None, &task("")) + &line("/tasks/A", None, &task(""));
    let refusal = batch(&scenario, &folded).unwrap_err();
    assert_eq!(
        refusal.refusal().fields["refusals"][0]["message"],
        "it writes /tasks/A, differing only in case from line 1's /tasks/a"
    );
    assert_eq!(refused(Err(refusal)).1, [(2, Code::PathCaseCollision)]);
    assert!(file(&scenario, "tasks/a.json").is_none());
    let apart = line("/tasks/a", None, &task("")) + &line("/tasks/b", None, &task(""));
    assert_eq!(batch(&scenario, &apart).unwrap().writes.len(), 2);
}

#[test]
fn a_batch_line_into_git_refuses_the_batch_and_its_twin_writes_all() {
    let scenario = board();
    let valid = line("/tasks/a", None, &task(""));
    let into_git = line("/.git/hooks/x", None, &task(""));
    let (code, refusals) = refused(batch(&scenario, &(valid.clone() + &into_git)));
    assert_eq!(code, Code::PutInvalid);
    assert_eq!(refusals, [(2, Code::PathMalformed)]);
    assert!(file(&scenario, "tasks/a.json").is_none());
    assert!(file(&scenario, ".git/hooks/x.json").is_none());
    let twin = line("/git/hooks/x", None, &task(""));
    assert_eq!(batch(&scenario, &(valid + &twin)).unwrap().writes.len(), 2);
}

#[test]
fn a_batch_compiles_each_types_schema_once_however_many_lines_use_it() {
    let scenario = board();
    let project = r#"{"$type": "lr/project/v1"}"#;
    let input = line("/tasks/a", None, &task(""))
        + &line("/tasks/b", None, &task(""))
        + &line("/tasks/c", None, &task(""))
        + &line("/projects/q", None, project)
        + &line("/projects/r", None, project);
    let board = open(&scenario);
    let lines = crate::Board::read_lines(&mut input.as_bytes()).unwrap();
    let lock = board.repository().lock(LOCK_WAIT).unwrap();
    let mut view = board.repositories().snapshot().unwrap();
    let mut schemas = Schemas::default();
    let Ok(Checked::Here(prepared, _, _, _)) =
        board.check_lines(&lock, &mut view, lines, &mut schemas)
    else {
        panic!("the batch is not checked in this board");
    };
    assert_eq!(prepared.len(), 5);
    assert_eq!(schemas.compiled, 2);
}

#[test]
fn a_batch_compiles_a_schema_it_adds_once_and_its_records_use_that_schema() {
    let scenario = board();
    let input = line("/notes/a", None, NOTE)
        + &line("/notes/b", None, NOTE)
        + &schema_line(None, r#"{"type": "object"}"#);
    let board = open(&scenario);
    let lines = crate::Board::read_lines(&mut input.as_bytes()).unwrap();
    let lock = board.repository().lock(LOCK_WAIT).unwrap();
    let mut view = board.repositories().snapshot().unwrap();
    let mut schemas = Schemas::default();
    let Ok(Checked::Here(prepared, _, _, _)) =
        board.check_lines(&lock, &mut view, lines, &mut schemas)
    else {
        panic!("the batch is not checked in this board");
    };
    assert_eq!(prepared.len(), 3);
    assert_eq!(schemas.compiled, 1);
}

/// How many directories a batch of `count` lines reads from disk while it
/// checks them, in a board whose `tasks` directory already holds 40 records.
/// Even lines overwrite a record and odd lines make a new one.
fn listed_checking(count: usize) -> usize {
    let scenario = board();
    for at in 0..40 {
        scenario.write(&format!("tasks/t{at}.json"), Item::File(&task("")));
    }
    let input: String = (0..count)
        .map(|at| {
            let name = if at % 2 == 0 { "t" } else { "new" };
            line(&format!("/tasks/{name}{at}"), None, &task(""))
        })
        .collect();
    let board = open(&scenario);
    let lines = crate::Board::read_lines(&mut input.as_bytes()).unwrap();
    let lock = board.repository().lock(LOCK_WAIT).unwrap();
    let before = board.repository().directories_listed();
    let mut view = board.repositories().snapshot().unwrap();
    let schemas = &mut Schemas::default();
    let Ok(Checked::Here(prepared, _, _, _)) = board.check_lines(&lock, &mut view, lines, schemas)
    else {
        panic!("the batch is not checked in this board");
    };
    assert_eq!(prepared.len(), count);
    board.repository().directories_listed() - before
}

#[test]
fn a_batch_lists_each_directory_once_however_many_lines_it_holds() {
    assert_eq!(listed_checking(2), 2, "the root and tasks, once each");
    assert_eq!(listed_checking(40), 2);
}

#[test]
fn a_batch_with_no_line_that_parses_is_refused_with_its_line_codes_while_the_lock_is_held() {
    let scenario = board();
    let board = open(&scenario);
    let _held = board.repository().lock(LOCK_WAIT).unwrap();
    let unparsed = "{\n".to_owned() + r#"{"path": "/tasks/a"}"# + "\n";
    assert_eq!(
        refused(board.put_batch(&mut unparsed.as_bytes())),
        (
            Code::PutInvalid,
            vec![(1, Code::JsonParse), (2, Code::PutInvalid)]
        )
    );
}

#[test]
fn a_batch_with_a_line_that_parses_is_refused_as_locked_while_the_lock_is_held() {
    let scenario = board();
    let board = open(&scenario);
    let _held = board.repository().lock(LOCK_WAIT).unwrap();
    let input = "{\n".to_owned() + &line("/tasks/a", None, &task(""));
    let refused = board
        .put_batch_waiting(&mut input.as_bytes(), Duration::ZERO)
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutLocked);
}

#[test]
fn a_line_beneath_an_ignored_file_is_refused_before_any_line_is_written_and_its_twin_is_admitted() {
    let scenario = board();
    scenario
        .write(".gitignore", Item::File("x\n"))
        .write("x", Item::File(""));
    let input = line("/tasks/a", None, &task("")) + &line("/x/y", None, &task(""));
    let (_, refusals) = refused(batch(&scenario, &input));
    assert_eq!(refusals, [(2, Code::RepoUnreadable)]);
    assert!(
        file(&scenario, "tasks/a.json").is_none(),
        "nothing is written"
    );
    scenario.write("x", Item::Deleted);
    batch(&scenario, &input).unwrap();
    assert!(file(&scenario, "x/y.json").is_some());
}

/// A batch line that writes `schema` as the schema of `lr/note/v1`.
fn schema_line(expect: Option<&str>, schema: &str) -> String {
    line("/.board/types/lr/note/v1.schema", expect, schema)
}

#[test]
fn a_batch_writes_a_schema_and_records_of_its_type_in_one_commit_and_strictly_without_it_is_refused()
 {
    let scenario = committing();
    let notes = line("/notes/a", None, NOTE) + &line("/notes/b", None, NOTE);
    let (_, refusals) = refused(strict_batch(&scenario, &notes));
    assert_eq!(
        refusals,
        [(1, Code::RecordUnknownType), (2, Code::RecordUnknownType)]
    );
    // The schema comes last, and the records before it are checked against it.
    let input = notes + &schema_line(None, r#"{"type": "object"}"#);
    let report = batch(&scenario, &input).unwrap();
    assert_eq!(report.writes.len(), 3);
    let head = scenario.head().unwrap();
    assert_eq!(Some(head.id), report.commit);
    assert_eq!(
        head.message,
        "board put --batch (2 lr/note/v1, 1 other records)"
    );
    assert_eq!(
        head.files[NOTE_SCHEMA_PATH],
        canonical(r#"{"type": "object"}"#)
    );
    assert_eq!(head.files["notes/a.json"], canonical(NOTE));
}

#[test]
fn a_batch_reports_its_writes_in_input_order_though_it_checks_a_schema_line_first() {
    let scenario = committing();
    let input = line("/notes/a", None, NOTE)
        + &schema_line(None, r#"{"type": "object"}"#)
        + &line("/notes/b", None, NOTE);
    let report = batch(&scenario, &input).unwrap();
    let displays: Vec<String> = report
        .writes
        .iter()
        .map(|w| w.display.to_string())
        .collect();
    assert_eq!(
        displays,
        ["/notes/a", "/.board/types/lr/note/v1.schema", "/notes/b"]
    );
}

#[test]
fn a_schema_the_board_holds_is_left_as_it_is_and_a_different_one_refuses_a_strict_batch() {
    let scenario = committing();
    scenario.write(NOTE_SCHEMA_PATH, Item::File(r#"{ "type": "object" }"#));
    let note = line("/notes/a", None, NOTE);
    let other = schema_line(None, r#"{"type": "object", "required": ["x"]}"#);
    let (_, refusals) = refused(strict_batch(&scenario, &(other + &note)));
    assert_eq!(refusals, [(1, Code::SchemaDiffers)]);
    assert!(file(&scenario, "notes/a.json").is_none());
    let same = schema_line(None, r#"{"type": "object"}"#);
    let report = batch(&scenario, &(same.clone() + &note)).unwrap();
    let written = |report: &PutReport| -> Vec<bool> {
        let writes = report.writes.iter();
        writes.map(|w| w.previous != Some(w.blob)).collect()
    };
    // The schema is reported as a write that changed nothing.
    assert_eq!(written(&report), [false, true]);
    // The schema HEAD lacked is committed in the layout the board holds.
    let head = scenario.head().unwrap();
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        [NOTE_SCHEMA_PATH, "notes/a.json"]
    );
    assert_eq!(head.files[NOTE_SCHEMA_PATH], br#"{ "type": "object" }"#);
    let again = batch(&scenario, &same).unwrap();
    assert_eq!((written(&again), again.commit), (vec![false], None));
}

#[test]
fn after_a_kill_left_a_batch_s_files_uncommitted_the_same_batch_commits_its_schema_with_its_records()
 {
    let scenario = committing();
    let schema = r#"{"type": "object"}"#;
    // The kill came after the files were written and before the commit.
    for (at, text) in [(NOTE_SCHEMA_PATH, schema), ("notes/a.json", NOTE)] {
        let bytes = canonical(text);
        scenario.write(at, Item::File(std::str::from_utf8(&bytes).unwrap()));
    }
    let input = line("/notes/a", None, NOTE) + &schema_line(None, schema);
    let report = batch(&scenario, &input).unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(report.commit, Some(head.id));
    assert_eq!(head.files[NOTE_SCHEMA_PATH], canonical(schema));
    assert_eq!(head.files["notes/a.json"], canonical(NOTE));
}

#[test]
fn a_schema_line_in_the_board_namespace_is_refused_and_one_in_another_is_admitted() {
    let scenario = board();
    let reserved = line(
        "/.board/types/board/note/v1.schema",
        None,
        r#"{"type": "object"}"#,
    );
    let refusal = batch(&scenario, &reserved).unwrap_err();
    let PutError::Batch { refusals, .. } = &refusal else {
        panic!("not a batch refusal: {refusal}");
    };
    assert_eq!(
        (refusals[0].line, refusals[0].code),
        (1, Code::SchemaInvalid)
    );
    assert!(
        refusals[0]
            .message
            .contains("board/note/v1 is in the `board` namespace")
    );
    assert!(file(&scenario, ".board/types/board/note/v1.schema.json").is_none());
    batch(&scenario, &schema_line(None, r#"{"type": "object"}"#)).unwrap();
    assert!(file(&scenario, NOTE_SCHEMA_PATH).is_some());
}

#[test]
fn a_schema_line_that_does_not_compile_or_carries_an_expect_is_refused_and_its_twin_is_admitted() {
    let scenario = board();
    let note = line("/notes/a", None, NOTE);
    for (refused_line, code) in [
        (schema_line(None, r#"{"type": 5}"#), Code::SchemaInvalid),
        (
            schema_line(Some("none"), r#"{"type": "object"}"#),
            Code::PutInvalid,
        ),
    ] {
        let (_, refusals) = refused(batch(&scenario, &(refused_line + &note)));
        assert_eq!(refusals[0], (1, code));
        assert!(file(&scenario, NOTE_SCHEMA_PATH).is_none());
    }
    batch(
        &scenario,
        &(schema_line(None, r#"{"type": "object"}"#) + &note),
    )
    .unwrap();
    assert!(file(&scenario, NOTE_SCHEMA_PATH).is_some());
}

#[test]
fn a_different_schema_is_refused_and_the_boards_copy_is_kept_whoever_writes_it() {
    let scenario = committing();
    let held = r#"{ "type": "object" }"#;
    scenario.write(NOTE_SCHEMA_PATH, Item::File(held));
    // A replacement a newer Board seems to have stamped, which `board
    // plugin enable` could not write over.
    for other in [
        r#"{"type": "object", "required": ["x"]}"#,
        r#"{"type": "object", "required": ["y"], "x-board-release": "999.0.0"}"#,
    ] {
        let input = schema_line(None, other) + &line("/notes/a", None, NOTE);
        let (_, refusals) = refused(batch(&scenario, &input));
        assert_eq!(refusals, [(1, Code::SchemaDiffers)], "{other}");
        assert_eq!(file(&scenario, NOTE_SCHEMA_PATH).unwrap(), held.as_bytes());
        assert!(file(&scenario, "notes/a.json").is_none());
    }
    // The same schema with a stamp is the board's: its copy is kept.
    let stamped = schema_line(None, r#"{"type": "object", "x-board-release": "999.0.0"}"#);
    batch(&scenario, &stamped).unwrap();
    assert_eq!(file(&scenario, NOTE_SCHEMA_PATH).unwrap(), held.as_bytes());
}

#[test]
fn a_schema_line_reads_a_schema_held_through_a_symlink_and_leaves_an_equal_one_unwritten_and_its_twin_over_a_file_is_written()
 {
    let scenario = committing();
    let schema_text = r#"{ "type": "object" }"#;
    scenario
        .write("schemas/note.json", Item::File(schema_text))
        .write(
            NOTE_SCHEMA_PATH,
            Item::Symlink("../../../../schemas/note.json"),
        );
    let note = line("/notes/a", None, NOTE);
    let other = schema_line(None, r#"{"type": "object", "required": ["x"]}"#);
    let same = schema_line(None, r#"{"type": "object"}"#);
    // No put writes over a symlink, so a different schema is refused as one.
    let (_, refusals) = refused(batch(&scenario, &(other + &note)));
    assert_eq!(refusals, [(1, Code::PutSymlink)]);
    let written = batch(&scenario, &(same.clone() + &note)).unwrap();
    assert_eq!(written.writes.len(), 1, "only the record: {written:?}");
    let head = scenario.head().unwrap();
    assert!(
        !head.files.contains_key(NOTE_SCHEMA_PATH),
        "the symlink stays uncommitted"
    );
    scenario.write(NOTE_SCHEMA_PATH, Item::Deleted).write(
        NOTE_SCHEMA_PATH,
        Item::Symlink("../../../../schemas/gone.json"),
    );
    // The record's schema dangles too, as `check` would say.
    let other_note = line("/notes/b", None, NOTE);
    let (_, refusals) = refused(batch(&scenario, &(same.clone() + &other_note)));
    assert_eq!(
        refusals,
        [(1, Code::SymlinkDangling), (2, Code::SymlinkDangling)]
    );
    assert!(file(&scenario, "notes/b.json").is_none());
    scenario
        .write(NOTE_SCHEMA_PATH, Item::Deleted)
        .write(NOTE_SCHEMA_PATH, Item::File(schema_text));
    assert_eq!(
        batch(&scenario, &(same + &other_note))
            .unwrap()
            .writes
            .len(),
        2
    );
}

#[test]
fn a_strict_batch_with_a_markdown_record_its_schema_refuses_writes_nothing_and_its_twin_writes() {
    let scenario = board();
    let bad = text_line("/tasks/a.md", "---\n$type: lr/task/v1\ntitle: 1\n---\n")
        + &text_line("/notes/b.md", "---\n$type: lr/note/v1\nb: [\n---\n")
        + &text_line("/notes/c.md", "# c\n");
    assert_eq!(
        refused(strict_batch(&scenario, &bad)),
        (
            Code::PutInvalid,
            vec![(1, Code::RecordInvalid), (2, Code::FrontmatterParse)]
        )
    );
    assert_eq!(file(&scenario, "notes/c.md"), None);
    let twin = text_line("/tasks/a.md", "---\n$type: lr/task/v1\ntitle: A\n---\n")
        + &text_line("/notes/b.md", "---\nb: []\n---\n")
        + &text_line("/notes/c.md", "# c\n");
    assert_eq!(batch(&scenario, &twin).unwrap().writes.len(), 3);
}

/// The subject of the commit HEAD names.
fn subject(scenario: &board_scenario::Scenario) -> String {
    scenario.head().unwrap().message
}

/// A batch line that removes the file at `path`.
fn removal_line(path: &str) -> String {
    format!(r#"{{"path": "{path}", "remove": true}}"#) + "\n"
}

#[test]
fn the_commit_of_a_batch_with_one_change_names_its_path() {
    let scenario = committing();
    batch(&scenario, &line("/tasks/a", None, &task(""))).unwrap();
    assert_eq!(subject(&scenario), "board put --batch /tasks/a");
    batch(&scenario, &text_line("/notes/plan.md", "# Plan\n")).unwrap();
    assert_eq!(subject(&scenario), "board put --batch /notes/plan.md");
    batch(&scenario, &removal_line("/tasks/a")).unwrap();
    assert_eq!(subject(&scenario), "board put --batch (removes /tasks/a)");
}

#[test]
fn the_commit_of_a_larger_batch_counts_each_type_most_first_then_by_name_and_names_three() {
    let scenario = committing();
    for kind in ["a", "b", "c", "d", "e", "alpha", "beta"] {
        let at = format!(".board/types/lr/{kind}/v1.schema.json");
        scenario.write(&at, Item::File(r#"{"type": "object"}"#));
    }
    let record = |at: &str, kind: &str| line(at, None, &format!(r#"{{"$type": "lr/{kind}/v1"}}"#));
    let two = record("/r/a", "alpha") + &record("/r/b", "beta") + &record("/r/c", "beta");
    batch(&scenario, &two).unwrap();
    assert_eq!(
        subject(&scenario),
        "board put --batch (2 lr/beta/v1, 1 lr/alpha/v1)"
    );
    let five = [("e", "e"), ("d", "d"), ("c", "c"), ("b", "b"), ("a", "a")]
        .map(|(at, kind)| record(&format!("/s/{at}"), kind))
        .concat()
        + &record("/s/f", "e");
    batch(&scenario, &five).unwrap();
    assert_eq!(
        subject(&scenario),
        "board put --batch (2 lr/e/v1, 1 lr/a/v1, 1 lr/b/v1, 2 other records)"
    );
}

#[test]
fn the_commit_of_a_batch_of_records_a_file_and_a_removal_counts_all_three() {
    let scenario = committing();
    batch(&scenario, &line("/tasks/old", None, &task(""))).unwrap();
    let input = line("/tasks/a", None, &task(""))
        + &line("/tasks/b", None, &task(""))
        + &text_line("/notes/a.md", "# A\n")
        + &removal_line("/tasks/old");
    batch(&scenario, &input).unwrap();
    assert_eq!(
        subject(&scenario),
        "board put --batch (2 lr/task/v1, 1 files, 1 removals)"
    );
}

#[test]
fn the_commit_of_a_batch_names_no_type_the_board_has_no_schema_for() {
    let scenario = committing();
    let input = line("/r/a", None, r#"{"$type": "lr/none/v1"}"#)
        + &line("/r/b", None, r#"{"$type": "lr/nothing/v1"}"#)
        + &line("/tasks/a", None, &task(""));
    batch(&scenario, &input).unwrap();
    assert_eq!(
        subject(&scenario),
        "board put --batch (1 lr/task/v1, 2 other records)"
    );
}

#[test]
fn the_commit_of_a_batch_of_schemas_alone_counts_them_as_records() {
    let scenario = committing();
    let schema = |kind: &str| {
        let at = format!("/.board/types/lr/{kind}/v1.schema");
        line(&at, None, r#"{"type": "object"}"#)
    };
    batch(&scenario, &(schema("one") + &schema("two"))).unwrap();
    assert_eq!(subject(&scenario), "board put --batch (2 records)");
}

#[test]
fn a_batch_record_keeps_literal_private_number_keys_as_objects() {
    let scenario = committing();
    let rec = r#"{"$type": "lr/task/v1", "title": "a", "meta": {"$serde_json::private::Number": "1"}, "pair": {"$serde_json::private::Number": "1", "y": 2}, "text": {"$serde_json::private::Number": "hello"}}"#;
    batch(&scenario, &line("/tasks/a", None, rec)).unwrap();
    let stored = file(&scenario, "tasks/a.json").unwrap();
    let parsed = board_model::parse_json(&stored).unwrap();
    assert_eq!(
        parsed["meta"],
        serde_json::json!({"$serde_json::private::Number": "1"})
    );
    assert_eq!(
        parsed["pair"],
        serde_json::json!({"$serde_json::private::Number": "1", "y": 2})
    );
    assert_eq!(
        parsed["text"],
        serde_json::json!({"$serde_json::private::Number": "hello"})
    );
}
