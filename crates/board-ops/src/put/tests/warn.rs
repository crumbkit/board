//! A put writes a record that fails a check whose class warns, returns the
//! warning and files one task for it; a strict put, or a board whose
//! `refuse` list names the code, refuses it as before. A check whose class
//! is harmful refuses whatever the setting.

use board_model::{Code, Fields};
use board_scenario::{Item, Scenario};

use super::{board, file, path};
use crate::put::{Expect, PutError, PutReport};
use crate::tests::{open, task};

/// The schema Board files warned writes' tasks with, as the tasks plugin
/// ships it.
const TASK_V3: &str = include_str!("../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// The put test board, holding the task schema a warned write files with.
fn tasked() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/types/tasks/task/v3.schema.json",
        Item::File(TASK_V3),
    );
    scenario
}

/// The board in `scenario` with `.board/board.json` holding `config`.
fn configured(scenario: &Scenario, config: &str) {
    scenario.write(".board/board.json", Item::File(config));
}

fn put(scenario: &Scenario, at: &str, record: &str) -> Result<PutReport, PutError> {
    open(scenario).put(&path(at), Expect::Any, record.as_bytes())
}

/// How many commits HEAD reaches, 0 before the first.
fn commits(scenario: &Scenario) -> usize {
    scenario.head().map_or(0, |_| scenario.history().len())
}

fn task_text(scenario: &Scenario, name: &str) -> String {
    String::from_utf8(file(scenario, &format!("tasks/{name}")).unwrap_or_default()).unwrap()
}

/// Each warn-class record that files a task, the code it warns with and
/// the task it files.
const WARNED: [(&str, Code, &str); 3] = [
    (
        r#"{"$type": "lr/task/v1"}"#,
        Code::RecordInvalid,
        "board-record-invalid-lr-task-v1.md",
    ),
    (
        r#"{"$type": "lr/none/v1", "title": "t"}"#,
        Code::RecordUnknownType,
        "board-record-unknown-type-lr-none-v1.md",
    ),
    (
        r#"{"$type": "Not A Type"}"#,
        Code::RecordBadType,
        "board-record-bad-type-untyped.md",
    ),
];

#[test]
fn each_warn_class_record_is_written_with_a_warning_and_one_task_and_a_valid_twin_carries_none() {
    for (record, code, name) in WARNED {
        let scenario = tasked();
        let report = put(&scenario, "/notes/a", record).unwrap();
        assert!(
            file(&scenario, "notes/a.json").is_some(),
            "{code}: the record is written"
        );
        let warnings = &report.writes[0].warnings;
        assert_eq!(warnings.len(), 1, "{code}: {warnings:?}");
        assert_eq!(warnings[0].code, code);
        let task = format!("/tasks/{name}");
        assert_eq!(
            warnings[0].task.as_ref().map(ToString::to_string),
            Some(task)
        );
        let text = task_text(&scenario, name);
        assert!(
            text.starts_with("---\n$type: \"tasks/task/v3\"\n"),
            "{text}"
        );
        assert!(text.contains("status: \"open\""), "{text}");
        assert!(
            text.contains(&format!("- `/notes/a`: {}", warnings[0].message)),
            "{text}"
        );
        assert!(text.contains(&format!("fail `{code}`")), "{text}");
    }
    let scenario = tasked();
    let report = put(&scenario, "/notes/a", &task("")).unwrap();
    assert_eq!(report.writes[0].warnings, []);
    assert_eq!(report.writes.len(), 1, "a clean write files no task");
}

#[test]
fn a_strict_put_refuses_each_warn_class_record_and_writes_nothing() {
    for (record, code, name) in WARNED {
        let scenario = tasked();
        let mut board = open(&scenario);
        board.put_strictly();
        let refused = board
            .put(&path("/notes/a"), Expect::Any, record.as_bytes())
            .unwrap_err();
        assert_eq!(refused.code(), code);
        assert_eq!(file(&scenario, "notes/a.json"), None);
        assert_eq!(file(&scenario, &format!("tasks/{name}")), None);
    }
}

/// Valid JSON with no `$type`: an object, an array and scalars.
const UNTYPED: [&str; 5] = [
    r#"{"title": "no type", "count": 3}"#,
    "[1, 2, 3]",
    r#""a string""#,
    "42",
    "null",
];

#[test]
fn valid_json_with_no_type_is_written_in_canonical_form_with_one_warning_and_no_task() {
    for untyped in UNTYPED {
        let scenario = tasked();
        let report = put(&scenario, "/notes/a", untyped).unwrap();
        assert_eq!(
            file(&scenario, "notes/a.json"),
            Some(super::canonical(untyped)),
            "{untyped}"
        );
        assert_eq!(report.writes.len(), 1, "{untyped}: no task is written");
        let warnings = &report.writes[0].warnings;
        assert_eq!(warnings.len(), 1, "{untyped}: {warnings:?}");
        assert_eq!(warnings[0].code, Code::PutInvalid, "{untyped}");
        assert_eq!(warnings[0].task, None, "{untyped}");
        let said = if untyped.starts_with('{') {
            "the record for /notes/a: it has no $type"
        } else {
            "the record for /notes/a: it is not a json object"
        };
        assert_eq!(warnings[0].message, said, "{untyped}");
        assert!(
            !scenario.workdir().join("tasks").exists(),
            "{untyped}: no task file"
        );
    }
}

#[test]
fn a_strict_put_refuses_valid_json_with_no_type_and_writes_nothing() {
    for untyped in UNTYPED {
        let scenario = tasked();
        let mut board = open(&scenario);
        board.put_strictly();
        let refused = board
            .put(&path("/notes/a"), Expect::Any, untyped.as_bytes())
            .unwrap_err();
        assert_eq!(refused.code(), Code::PutInvalid, "{untyped}");
        assert_eq!(file(&scenario, "notes/a.json"), None, "{untyped}");
    }
}

#[test]
fn a_refuse_list_naming_put_invalid_refuses_an_untyped_array_and_its_twin_elsewhere_is_written() {
    let scenario = tasked();
    configured(
        &scenario,
        r#"{"$type": "board/config/v2", "commit_on_put": false,
            "refuse": [{"code": "board::put::invalid", "paths": ["notes/*"]}]}"#,
    );
    let refused = put(&scenario, "/notes/a", "[1]").unwrap_err();
    assert_eq!(refused.code(), Code::PutInvalid);
    assert_eq!(file(&scenario, "notes/a.json"), None);
    let elsewhere = put(&scenario, "/other/a", "[1]").unwrap();
    assert_eq!(elsewhere.writes[0].warnings[0].code, Code::PutInvalid);
}

fn as_is(scenario: &Scenario, at: &str, bytes: &[u8]) -> Result<PutReport, PutError> {
    open(scenario).put_as_is(&path(at), Expect::Any, bytes)
}

#[test]
fn an_as_is_put_stores_bytes_that_are_not_json_unchanged_with_one_unchecked_warning_and_no_task() {
    let scenario = tasked();
    let bytes = b"counts: {a: 1,\n";
    let report = as_is(&scenario, "/notes/a", bytes).unwrap();
    assert_eq!(file(&scenario, "notes/a.json").as_deref(), Some(&bytes[..]));
    assert_eq!(report.writes.len(), 1, "no task is written");
    let warnings = &report.writes[0].warnings;
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].code, Code::PutUnchecked);
    assert_eq!(warnings[0].task, None);
    assert!(
        warnings[0].message.contains("`board check`"),
        "{}",
        warnings[0].message
    );
    assert!(!scenario.workdir().join("tasks").exists());
}

#[test]
fn an_as_is_put_keeps_every_byte_and_field_of_valid_json_and_says_nothing_of_check() {
    let scenario = tasked();
    let bytes = b"{\"z\": 1,   \"a\": [2, 1], \"extra\": {\"k\": true}}\n";
    // A command-line put drops the fields a schema does not name; --as-is
    // drops none.
    let mut board = open(&scenario);
    board.drop_unnamed_fields();
    let report = board
        .put_as_is(&path("/notes/a"), Expect::Any, bytes)
        .unwrap();
    assert_eq!(file(&scenario, "notes/a.json").as_deref(), Some(&bytes[..]));
    let warnings = &report.writes[0].warnings;
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].code, Code::PutUnchecked);
    assert!(
        !warnings[0].message.contains("board check"),
        "{}",
        warnings[0].message
    );
    assert_eq!(report.dropped, []);
}

#[test]
fn an_as_is_put_stores_empty_input_and_a_record_put_refuses_it() {
    let scenario = tasked();
    assert_eq!(
        put(&scenario, "/notes/a", "").unwrap_err().code(),
        Code::JsonParse
    );
    assert_eq!(file(&scenario, "notes/a.json"), None);
    as_is(&scenario, "/notes/a", b"").unwrap();
    assert_eq!(file(&scenario, "notes/a.json"), Some(Vec::new()));
}

#[test]
fn an_as_is_put_refuses_an_object_with_a_type_and_its_untyped_twin_is_stored() {
    let scenario = tasked();
    for typed in [
        r#"{"$type": "lr/task/v1", "title": "t"}"#,
        r#"{"$type": "board/mount/v1", "repo": "/elsewhere", "follow": "main"}"#,
    ] {
        let refused = as_is(&scenario, "/notes/a", typed.as_bytes()).unwrap_err();
        assert_eq!(refused.code(), Code::PutUnchecked, "{typed}");
        assert!(refused.to_string().contains("$type"), "{refused}");
        assert_eq!(file(&scenario, "notes/a.json"), None, "{typed}");
    }
    as_is(&scenario, "/notes/a", br#"{"title": "t"}"#).unwrap();
    assert!(file(&scenario, "notes/a.json").is_some());
}

/// What a refused `put --as-is` says of each reason it can be refused for:
/// under `.board/`, a strict put, and the board's `refuse` list.
const OWN: &str = "Board's own folder .board/ takes only checked records";
const STRICT: &str = "a strict put stores nothing unchecked";
const LISTED: &str = "the board's `refuse` list names board::put::unchecked for this path";

/// Asserts that `refused` names `reason` and neither other reason.
fn assert_reason(refused: &PutError, reason: &str) {
    let message = refused.to_string();
    for each in [OWN, STRICT, LISTED] {
        assert_eq!(message.contains(each), each == reason, "{message}");
    }
}

#[test]
fn an_as_is_put_under_the_boards_own_folder_is_refused_and_its_twin_outside_is_stored() {
    let scenario = tasked();
    let before = file(&scenario, ".board/board.json");
    let refused = as_is(&scenario, "/.board/board", b"{}").unwrap_err();
    assert_eq!(refused.code(), Code::PutUnchecked);
    assert_reason(&refused, OWN);
    assert_eq!(file(&scenario, ".board/board.json"), before);
    assert!(crate::Board::open(scenario.workdir(), None).is_ok());
    let refused = as_is(&scenario, "/.board/notes/a", b"x").unwrap_err();
    assert_eq!(refused.code(), Code::PutUnchecked);
    assert_reason(&refused, OWN);
    assert_eq!(file(&scenario, ".board/notes/a.json"), None);
    as_is(&scenario, "/board/notes/a", b"x").unwrap();
}

#[test]
fn a_refuse_list_naming_put_unchecked_refuses_an_as_is_put_where_its_paths_match() {
    let scenario = tasked();
    configured(
        &scenario,
        r#"{"$type": "board/config/v2", "commit_on_put": false,
            "refuse": [{"code": "board::put::unchecked", "paths": ["notes/*"]}]}"#,
    );
    let refused = as_is(&scenario, "/notes/a", b"x").unwrap_err();
    assert_eq!(refused.code(), Code::PutUnchecked);
    assert_reason(&refused, LISTED);
    assert_eq!(file(&scenario, "notes/a.json"), None);
    as_is(&scenario, "/other/a", b"x").unwrap();
    assert_eq!(file(&scenario, "other/a.json").as_deref(), Some(&b"x"[..]));
}

#[test]
fn a_strict_board_refuses_an_as_is_put() {
    let scenario = tasked();
    let mut board = open(&scenario);
    board.put_strictly();
    let refused = board
        .put_as_is(&path("/notes/a"), Expect::Any, b"x")
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutUnchecked);
    assert_reason(&refused, STRICT);
    assert_eq!(file(&scenario, "notes/a.json"), None);
}

#[test]
fn an_as_is_put_over_the_size_limit_is_refused_and_one_at_it_is_stored() {
    let scenario = tasked();
    let over = vec![b'x'; board_model::MAX_RECORD_BYTES + 1];
    let refused = as_is(&scenario, "/notes/a", &over).unwrap_err();
    assert_eq!(refused.code(), Code::JsonTooLarge);
    assert_eq!(file(&scenario, "notes/a.json"), None);
    as_is(&scenario, "/notes/a", &over[1..]).unwrap();
}

#[test]
fn an_as_is_put_keeps_expect() {
    let scenario = tasked();
    let refused = open(&scenario)
        .put_as_is(
            &path("/notes/a"),
            Expect::Blob(board_model::ObjectId::Sha1([7; 20])),
            b"x",
        )
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutStale);
    open(&scenario)
        .put_as_is(&path("/notes/a"), Expect::Absent, b"x")
        .unwrap();
}

#[test]
fn a_code_in_the_refuse_list_refuses_where_its_paths_match_and_warns_elsewhere() {
    let scenario = tasked();
    configured(
        &scenario,
        r#"{"$type": "board/config/v2", "commit_on_put": false,
            "refuse": [{"code": "board::record::invalid", "paths": ["notes/*"]}, {"code": "board::put::invalid"}]}"#,
    );
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let refused = put(&scenario, "/notes/a", invalid).unwrap_err();
    assert_eq!(refused.code(), Code::RecordInvalid);
    assert_eq!(file(&scenario, "notes/a.json"), None);
    let elsewhere = put(&scenario, "/other/a", invalid).unwrap();
    assert_eq!(elsewhere.writes[0].warnings[0].code, Code::RecordInvalid);
    let untyped = put(&scenario, "/other/b", r#"{"title": "x"}"#).unwrap_err();
    assert_eq!(
        untyped.code(),
        Code::PutInvalid,
        "no paths refuses everywhere"
    );
}

#[test]
fn a_refuse_pattern_written_from_the_root_with_a_leading_slash_refuses_as_one_without_it() {
    for pattern in ["/notes/*", "notes/*"] {
        let scenario = tasked();
        let config = format!(
            r#"{{"$type": "board/config/v2", "commit_on_put": false,
                "refuse": [{{"code": "board::record::invalid", "paths": ["{pattern}"]}}]}}"#
        );
        configured(&scenario, &config);
        let invalid = r#"{"$type": "lr/task/v1"}"#;
        let refused = put(&scenario, "/notes/a", invalid).unwrap_err();
        assert_eq!(refused.code(), Code::RecordInvalid, "{pattern}");
        assert_eq!(file(&scenario, "notes/a.json"), None, "{pattern}");
        let elsewhere = put(&scenario, "/other/a", invalid).unwrap();
        assert_eq!(elsewhere.writes[0].warnings[0].code, Code::RecordInvalid);
    }
}

#[test]
fn a_v1_config_reads_with_no_refuse_list_and_one_that_holds_one_or_names_an_unknown_code_is_invalid()
 {
    let scenario = tasked();
    configured(
        &scenario,
        r#"{"$type": "board/config/v1", "commit_on_put": false}"#,
    );
    assert_eq!(open(&scenario).config().refuse, []);
    configured(&scenario, r#"{"$type": "board/config/v2", "refuse": []}"#);
    assert_eq!(open(&scenario).config().refuse, []);
    for config in [
        r#"{"$type": "board/config/v1", "refuse": [{"code": "board::record::invalid"}]}"#,
        r#"{"$type": "board/config/v2", "refuse": [{"code": "board::no::such"}]}"#,
        r#"{"$type": "board/config/v2", "refuse": [{"code": "board::record::invalid", "other": 1}]}"#,
    ] {
        configured(&scenario, config);
        let refused = crate::Board::open(scenario.workdir(), None).unwrap_err();
        assert_eq!(refused.code(), Code::ConfigInvalid, "{config}");
    }
}

#[test]
fn a_second_warned_write_extends_the_same_task_and_a_listed_path_adds_nothing() {
    let scenario = tasked();
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    put(&scenario, "/notes/a", invalid).unwrap();
    let first = task_text(&scenario, INVALID_TASK);
    put(&scenario, "/notes/b", invalid).unwrap();
    let second = task_text(&scenario, INVALID_TASK);
    assert_eq!(without_entries(&second, "/notes/b"), first, "{second}");
    assert_eq!(second.matches("- `/notes/b`:").count(), 1, "{second}");
    // The task is append only: an entry keeps the message it was written
    // with when its record fails in another way.
    put(
        &scenario,
        "/notes/a",
        r#"{"$type": "lr/task/v1", "title": 1}"#,
    )
    .unwrap();
    assert_eq!(task_text(&scenario, INVALID_TASK), second);
}

#[test]
fn a_new_task_holds_its_heading_every_path_and_its_to_fix_each_line_once() {
    let scenario = tasked();
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let count = 53;
    let lines: String = (0..count)
        .map(|at| format!(r#"{{"path": "/notes/{at}", "record": {invalid}}}"#) + "\n")
        .collect();
    open(&scenario).put_batch(&mut lines.as_bytes()).unwrap();
    let text = task_text(&scenario, INVALID_TASK);
    let prose = &text[text.find("\n---\n").unwrap() + 5..];
    let listed: Vec<&str> = prose
        .lines()
        .filter(|line| line.starts_with("- `"))
        .collect();
    assert_eq!(listed.len(), count, "{text}");
    let expected = format!(
        "\nBoard wrote these records although they fail `board::record::invalid`.\n\n{}\n\nTo fix each: ",
        listed.join("\n")
    );
    assert!(prose.starts_with(&expected), "{prose}");
    let fix = &prose[expected.len() - "To fix each: ".len()..];
    assert_eq!(fix.lines().count(), 1, "{prose}");
    assert!(fix.ends_with("every record listed is.\n"), "{prose}");
    assert!(!prose.contains(" more."), "{prose}");
    put(&scenario, "/notes/more", invalid).unwrap();
    let more = task_text(&scenario, INVALID_TASK);
    assert_eq!(without_entries(&more, "/notes/more"), text);
}

/// The text `after` holds in place of `before` when it is `before` with
/// text put in at the start of one of its lines, or at its end after a
/// line ending added to a last line that had none; `None` when `after`
/// differs from `before` in any other way.
fn inserted_line(before: &str, after: &str) -> Option<String> {
    if !before.is_empty() && !before.ends_with('\n') {
        let rest = after.strip_prefix(before)?.strip_prefix('\n')?;
        return Some(rest.to_owned());
    }
    let added = after.len().checked_sub(before.len())?;
    let same = (before.bytes().zip(after.bytes()))
        .take_while(|(a, b)| a == b)
        .count();
    let at = before[..same].rfind('\n').map_or(0, |at| at + 1);
    (after[..at] == before[..at] && after[at + added..] == before[at..])
        .then(|| after[at..at + added].to_owned())
}

/// `text` without each entry line that lists `path`.
fn without_entries(text: &str, path: &str) -> String {
    let entry = format!("- `{path}`: ");
    (text.split_inclusive('\n'))
        .filter(|line| !line.starts_with(&entry))
        .collect()
}

#[test]
fn without_the_task_schema_a_warned_write_warns_and_files_no_task() {
    let scenario = board();
    let report = put(&scenario, "/notes/a", r#"{"$type": "lr/task/v1"}"#).unwrap();
    assert_eq!(report.writes.len(), 1);
    assert_eq!(report.writes[0].warnings[0].code, Code::RecordInvalid);
    assert_eq!(report.writes[0].warnings[0].task, None);
    assert!(!scenario.workdir().join("tasks").exists());
}

#[test]
fn a_harmful_check_still_refuses_and_its_twin_is_written() {
    let scenario = tasked();
    for (record, code) in [
        (r#"{"$type": "board/nope/v1"}"#, Code::RecordUnknownType),
        (
            r#"{"$type": "board/config/v1", "commit_on_put": 1}"#,
            Code::ConfigInvalid,
        ),
        (r#"{"a": 1, "a": 2}"#, Code::JsonDuplicateKey),
        ("[1", Code::JsonParse),
    ] {
        let refused = put(&scenario, "/notes/a", record).unwrap_err();
        assert_eq!(refused.code(), code, "{record}");
        assert_eq!(file(&scenario, "notes/a.json"), None, "{record}");
    }
    assert!(put(&scenario, "/notes/a", &task("")).is_ok());
}

#[test]
fn a_warned_record_and_its_task_land_in_one_commit() {
    let scenario = super::committing();
    scenario.write(
        ".board/types/tasks/task/v3.schema.json",
        Item::File(TASK_V3),
    );
    let before = commits(&scenario);
    let report = put(&scenario, "/notes/a", r#"{"$type": "lr/task/v1"}"#).unwrap();
    assert_eq!(commits(&scenario), before + 1);
    let head = scenario.head().unwrap();
    assert_eq!(Some(head.id), report.commit);
    let index = scenario.index();
    assert!(index.contains_key("notes/a.json"));
    assert!(index.contains_key("tasks/board-record-invalid-lr-task-v1.md"));
}

#[test]
fn a_batch_refused_at_write_time_writes_neither_its_warned_record_nor_the_task() {
    let scenario = tasked();
    put(&scenario, "/notes/b", &task("")).unwrap();
    let other = "0".repeat(40);
    let input = format!(
        "{{\"path\": \"/notes/a\", \"record\": {{\"$type\": \"lr/task/v1\"}}}}\n\
         {{\"path\": \"/notes/b\", \"expect\": \"{other}\", \"record\": {}}}\n",
        task("")
    );
    let refused = open(&scenario)
        .put_batch(&mut input.as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutStale);
    assert_eq!(file(&scenario, "notes/a.json"), None);
    assert_eq!(
        file(&scenario, "tasks/board-record-invalid-lr-task-v1.md"),
        None
    );
}

#[test]
fn a_batch_writes_every_line_when_one_warns_and_a_strict_line_or_a_harmful_line_refuses_it() {
    let scenario = tasked();
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let input = format!(
        "{{\"path\": \"/notes/a\", \"record\": {}}}\n{{\"path\": \"/notes/b\", \"record\": {invalid}}}\n",
        task("")
    );
    let report = open(&scenario).put_batch(&mut input.as_bytes()).unwrap();
    assert_eq!(report.writes[0].warnings, []);
    assert_eq!(report.writes[1].warnings[0].code, Code::RecordInvalid);
    assert!(file(&scenario, "notes/b.json").is_some());
    let strict = format!(r#"{{"path": "/notes/c", "strict": true, "record": {invalid}}}"#) + "\n";
    let refused = open(&scenario)
        .put_batch(&mut strict.as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutInvalid);
    let PutError::Batch { refusals, .. } = refused else {
        panic!("a batch refusal");
    };
    assert_eq!(
        (refusals[0].line, refusals[0].code),
        (1, Code::RecordInvalid)
    );
    assert_eq!(file(&scenario, "notes/c.json"), None);
    let harmful = format!(
        "{{\"path\": \"/notes/d\", \"record\": {invalid}}}\n{{\"path\": \"/notes/e\", \"record\": {{\"$type\": \"board/nope/v1\"}}}}\n"
    );
    assert!(open(&scenario).put_batch(&mut harmful.as_bytes()).is_err());
    assert_eq!(file(&scenario, "notes/d.json"), None);
}

#[test]
fn a_file_holding_nul_is_written_with_a_warning_and_refused_when_strict() {
    let scenario = tasked();
    let report = open(&scenario)
        .put_file(&path("/notes/a.txt"), Expect::Any, b"a\0b")
        .unwrap();
    assert_eq!(report.writes[0].warnings[0].code, Code::PutNul);
    assert_eq!(
        report.writes[0].warnings[0]
            .task
            .as_ref()
            .map(ToString::to_string),
        Some("/tasks/board-put-nul-untyped.md".to_owned())
    );
    let mut strict = open(&scenario);
    strict.put_strictly();
    let refused = strict
        .put_file(&path("/notes/b.txt"), Expect::Any, b"a\0b")
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutNul);
}

#[test]
fn a_markdown_file_whose_frontmatter_fails_its_schema_is_written_with_a_warning() {
    let scenario = tasked();
    let text = "---\n$type: \"lr/task/v1\"\n---\nbody\n";
    let report = open(&scenario)
        .put_file(&path("/notes/a.md"), Expect::Any, text.as_bytes())
        .unwrap();
    assert_eq!(report.writes[0].warnings[0].code, Code::RecordInvalid);
    assert_eq!(file(&scenario, "notes/a.md").unwrap(), text.as_bytes());
}

#[test]
fn a_record_that_is_not_a_configuration_is_refused_at_the_configurations_path_and_a_configuration_is_written()
 {
    for (record, code, case) in [
        (
            r#"{"plugins": ["tasks"]}"#,
            Code::PutInvalid,
            "no $type, which warns outside .board/",
        ),
        (
            r#"{"$type": "lr/none/v1", "plugins": ["tasks"]}"#,
            Code::RecordUnknownType,
            "a type with no schema, which warns outside .board/",
        ),
        (
            r#"{"$type": "lr/task/v1", "title": "t"}"#,
            Code::ConfigInvalid,
            "a record its schema admits, which Board 0.2.0 wrote",
        ),
    ] {
        let scenario = tasked();
        let before = file(&scenario, ".board/board.json");
        let refused = put(&scenario, "/.board/board", record).unwrap_err();
        assert_eq!(refused.code(), code, "{case}");
        assert_eq!(file(&scenario, ".board/board.json"), before, "{case}");
        assert!(
            crate::Board::open(scenario.workdir(), None).is_ok(),
            "{case}: the board still opens"
        );
    }
    let scenario = tasked();
    let config = r#"{"$type": "board/config/v2", "commit_on_put": false, "refuse": []}"#;
    let report = put(&scenario, "/.board/board", config).unwrap();
    assert_eq!(report.writes[0].warnings, []);
    assert!(crate::Board::open(scenario.workdir(), None).is_ok());
}

#[test]
fn a_warned_write_keeps_what_a_person_added_to_its_task_and_updates_only_the_list() {
    let scenario = tasked();
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    put(&scenario, "/notes/a", invalid).unwrap();
    let name = "board-record-invalid-lr-task-v1.md";
    let filed = task_text(&scenario, name);
    let (frontmatter, prose) = filed.split_at(filed.find("\n---\n").unwrap() + 5);
    let noted = format!("{frontmatter}A note above the list.\n{prose}\nA note below it.\n");
    scenario.write(&format!("tasks/{name}"), Item::File(&noted));
    put(&scenario, "/notes/b", invalid).unwrap();
    let text = task_text(&scenario, name);
    assert!(text.contains("A note above the list.\n"), "{text}");
    assert!(text.contains("\nA note below it.\n"), "{text}");
    assert!(
        text.contains("- `/notes/a`: ") && text.contains("- `/notes/b`: "),
        "{text}"
    );
    assert_eq!(text.matches("To fix each").count(), 1, "{text}");
    assert_eq!(
        text.matches("Board wrote these records").count(),
        1,
        "{text}"
    );
}

#[test]
fn a_warning_and_its_task_entry_state_the_fault_and_never_say_the_record_was_refused() {
    let said = [
        None,
        Some(
            "the record for /notes/a: no schema for lr/none/v1 at .board/types/lr/none/v1.schema.json",
        ),
        Some("the record for /notes/a: its $type is not of the form <namespace>/<kind>/v<n>"),
    ];
    for ((record, code, name), said) in WARNED.into_iter().zip(said) {
        let scenario = tasked();
        let report = put(&scenario, "/notes/a", record).unwrap();
        let message = &report.writes[0].warnings[0].message;
        if let Some(said) = said {
            assert_eq!(message, said, "{code}");
        }
        assert!(!message.contains("refused"), "{code}: {message}");
        let text = task_text(&scenario, name);
        assert!(!entries(&text).contains("refused"), "{code}: {text}");
        let mut strict = open(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/b"), Expect::Any, record.as_bytes())).unwrap_err();
        assert!(
            refused.to_string().contains("is refused") || code == Code::RecordInvalid,
            "a strict put keeps the refusal's words: {refused}"
        );
        let line = format!(r#"{{"path": "/notes/c", "strict": true, "record": {record}}}"#) + "\n";
        let PutError::Batch { refusals, .. } =
            open(&scenario).put_batch(&mut line.as_bytes()).unwrap_err()
        else {
            panic!("a batch refusal");
        };
        assert_eq!(
            refusals[0].message,
            refused.to_string().replace("/notes/b", "/notes/c"),
            "a strict batch line keeps the refusal's words"
        );
    }
    let scenario = tasked();
    let report = open(&scenario)
        .put_file(&path("/notes/a.txt"), Expect::Any, b"a\0b")
        .unwrap();
    let message = &report.writes[0].warnings[0].message;
    assert_eq!(message, "/notes/a.txt holds NUL at byte offset 1");
    let text = task_text(&scenario, "board-put-nul-untyped.md");
    let listed = entries(&text);
    assert!(
        !listed.contains("refused") && !listed.contains("cannot be written"),
        "{text}"
    );
}

/// The entries of a task's list, one per path, each `` - `<path>`: <message> ``.
fn entries(text: &str) -> String {
    (text.lines())
        .filter(|line| line.starts_with("- `"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_put_under_the_boards_own_folder_keeps_each_refusal_that_warns_elsewhere() {
    for (at, record) in [
        ("/.board/types/demo/note/v1.schema", r#"{"type": 5}"#),
        ("/.board/types/board/x/v1.schema", r#"{"type": "object"}"#),
        ("/.board/plugins/evil/plugin", r#"{"name": 5}"#),
        ("/.board/notes/a", r#"{"$type": "lr/none/v1"}"#),
    ] {
        let scenario = tasked();
        let refused = put(&scenario, at, record).unwrap_err();
        assert!(
            matches!(refused, PutError::Record { .. }),
            "{at}: {refused}"
        );
        let physical = format!("{}.json", &at[1..]);
        assert_eq!(file(&scenario, &physical), None, "{at}");
        assert_eq!(commits(&scenario), 0, "{at}");
    }
}

#[test]
fn a_file_at_a_tasks_path_that_is_not_a_task_is_kept_and_the_warning_names_no_task() {
    for held in [
        "My own notes about these records.\n",
        "---\ntitle: \"another app's note\"\n---\nIts text.\n",
        "---\n$type: \"lr/note/v1\"\n---\nA note.\n",
    ] {
        let scenario = tasked();
        let at = "tasks/board-record-invalid-lr-task-v1.md";
        scenario.write(at, Item::File(held));
        let report = put(&scenario, "/notes/a", r#"{"$type": "lr/task/v1"}"#).unwrap();
        assert!(file(&scenario, "notes/a.json").is_some());
        assert_eq!(report.writes[0].warnings[0].task, None, "{held}");
        assert_eq!(
            task_text(&scenario, "board-record-invalid-lr-task-v1.md"),
            held
        );
    }
}

/// A board that commits its puts and holds the task schema.
fn committing_tasked() -> Scenario {
    let scenario = super::committing();
    scenario.write(
        ".board/types/tasks/task/v3.schema.json",
        Item::File(TASK_V3),
    );
    scenario
}

/// Asserts that HEAD holds `held` at `at` and no other path that differs
/// from it only in case.
fn alone_in_head(scenario: &Scenario, at: &str, held: &str) {
    let files = scenario.head().unwrap().files;
    assert_eq!(files.get(at).map(Vec::as_slice), Some(held.as_bytes()));
    let clashes: Vec<&String> = (files.keys())
        .filter(|other| other.eq_ignore_ascii_case(at) && *other != at)
        .collect();
    assert_eq!(clashes, Vec::<&String>::new(), "{files:?}");
}

#[test]
fn a_task_whose_path_differs_only_in_case_from_a_path_the_write_touches_is_left_out() {
    let untyped = r#"{"path": "/notes/u", "record": {"title": "no type"}}"#;
    let name = "Tasks/board-put-invalid-untyped.md";
    // A batch line at the task's path in another case.
    let scenario = committing_tasked();
    let input = format!(
        "{}\n{untyped}\n",
        serde_json::json!({"path": format!("/{name}"), "text": "hello from line 1\n"})
    );
    let report = open(&scenario).put_batch(&mut input.as_bytes()).unwrap();
    assert_eq!(report.writes.len(), 2, "{report:?}");
    assert_eq!(report.writes[1].warnings[0].task, None);
    alone_in_head(&scenario, name, "hello from line 1\n");
    assert_eq!(
        file(&scenario, name).as_deref(),
        Some(&b"hello from line 1\n"[..])
    );

    // A warned Markdown file put at its own task's path in another case.
    let scenario = committing_tasked();
    let name = "Tasks/board-record-invalid-lr-task-v1.md";
    let text = "---\n$type: \"lr/task/v1\"\n---\nMine.\n";
    let report = open(&scenario)
        .put_file(&path(&format!("/{name}")), Expect::Any, text.as_bytes())
        .unwrap();
    assert_eq!(report.writes.len(), 1, "{report:?}");
    assert_eq!(report.writes[0].warnings[0].task, None);
    alone_in_head(&scenario, name, text);

    // A file HEAD holds at the task's path in another case, kept or
    // removed by the same batch.
    for removed in [false, true] {
        let scenario = committing_tasked();
        let name = "Tasks/board-put-invalid-untyped.md";
        (open(&scenario).put_file(&path(&format!("/{name}")), Expect::Absent, b"held\n")).unwrap();
        let removal = format!("{{\"path\": \"/{name}\", \"remove\": true}}\n");
        let input = format!("{untyped}\n{}", if removed { removal.as_str() } else { "" });
        let report = open(&scenario).put_batch(&mut input.as_bytes()).unwrap();
        assert_eq!(report.writes.len(), 1, "{removed}: {report:?}");
        assert_eq!(report.writes[0].warnings[0].task, None, "{removed}");
        let files = scenario.head().unwrap().files;
        assert!(
            !files.contains_key("tasks/board-put-invalid-untyped.md"),
            "{removed}: {files:?}"
        );
        if !removed {
            alone_in_head(&scenario, name, "held\n");
        }
    }
}

#[test]
fn a_task_whose_path_leads_through_a_link_out_of_the_board_or_into_its_own_folder_is_left_out() {
    for (link, under) in [("../elsewhere", "../elsewhere"), (".board", ".board")] {
        let scenario = tasked();
        scenario
            .write("../elsewhere/kept.md", Item::File("outside the board\n"))
            .write("tasks", Item::Symlink(link));
        let report = put(&scenario, "/notes/a", r#"{"$type": "lr/task/v1"}"#).unwrap();
        assert!(file(&scenario, "notes/a.json").is_some(), "{link}");
        assert_eq!(report.writes.len(), 1, "{link}: {report:?}");
        assert_eq!(report.writes[0].warnings[0].task, None, "{link}");
        let task = scenario
            .workdir()
            .join(under)
            .join("board-record-invalid-lr-task-v1.md");
        assert!(!task.exists(), "{link}");
    }
}

/// A type whose schema takes any key and fails one whose value is not an
/// integer, so the warning's pointer quotes the key.
const KEYED: &str = r#"{"type": "object", "properties": {"$type": {"type": "string"}}, "additionalProperties": {"type": "integer"}}"#;

/// A key holding a line feed, a carriage return, ESC `[2K`, BEL and U+202E,
/// as JSON writes it.
const CONTROL_KEY: &str = "a\\nhelp: forged\\rb\\u001b[2Kc\\u0007d\\u202ee";

/// What a warned put of a record with [`CONTROL_KEY`] files its task as.
const KEYED_TASK: &str = "board-record-invalid-lr-keyed-v1.md";

fn keyed() -> Scenario {
    let scenario = tasked();
    scenario.write(".board/types/lr/keyed/v1.schema.json", Item::File(KEYED));
    scenario
}

fn controlled(at: &str) -> (String, String) {
    (
        at.to_owned(),
        format!(r#"{{"$type": "lr/keyed/v1", "{CONTROL_KEY}": "x"}}"#),
    )
}

/// Each character of `text` that a terminal acts on or hides, other than
/// the line feeds that end its lines.
fn hidden(text: &str) -> Vec<char> {
    (text.chars())
        .filter(|char| *char != '\n' && board_model::is_hidden(*char))
        .collect()
}

#[test]
fn a_task_shows_a_keys_control_characters_escaped_and_its_list_keeps_one_line_per_entry() {
    let scenario = keyed();
    let (at, record) = controlled("/notes/a");
    put(&scenario, &at, &record).unwrap();
    let first = task_text(&scenario, KEYED_TASK);
    assert_eq!(hidden(&first), [] as [char; 0], "{first:?}");
    assert!(!first.contains("\nhelp: forged"), "{first:?}");
    assert!(
        first.contains(r"a\nhelp: forged\rb\u{1b}[2Kc\u{7}d\u{202e}e"),
        "{first:?}"
    );
    let (at, record) = controlled("/notes/b");
    put(&scenario, &at, &record).unwrap();
    let second = task_text(&scenario, KEYED_TASK);
    assert_eq!(hidden(&second), [] as [char; 0], "{second:?}");
    assert_eq!(second.matches("To fix each").count(), 1, "{second:?}");
    assert_eq!(entries(&second).lines().count(), 2, "{second:?}");
    let entry_b = (second.lines())
        .find(|line| line.starts_with("- `/notes/b`"))
        .unwrap();
    assert_eq!(
        second.len(),
        first.len() + entry_b.len() + 1,
        "the task grows by the new entry alone: {second:?}"
    );
    put(&scenario, "/notes/c", r#"{"$type": "lr/keyed/v1", "n": 1}"#).unwrap();
    assert_eq!(task_text(&scenario, KEYED_TASK), second);
}

#[test]
fn repeated_warned_puts_of_the_same_record_leave_the_task_unchanged() {
    let scenario = keyed();
    let (at, record) = controlled("/notes/a");
    put(&scenario, &at, &record).unwrap();
    let first = task_text(&scenario, KEYED_TASK);
    for _ in 0..3 {
        let (at, record) = controlled("/notes/a");
        put(&scenario, &at, &record).unwrap();
        assert_eq!(task_text(&scenario, KEYED_TASK), first);
    }
}

#[test]
fn a_note_written_directly_under_the_to_fix_each_line_stays_word_for_word_when_a_line_ends_as_that_line_does()
 {
    let closing = "`board check <path>` says whether a record is clean; mark this task done once every record listed is.";
    let notes = [
        format!("Note: the last line here said {closing}\n"),
        format!("Note, first line.\nNote, second line: {closing}\n"),
    ];
    for note in notes {
        let scenario = keyed();
        put(
            &scenario,
            "/notes/a",
            r#"{"$type": "lr/keyed/v1", "n": "x"}"#,
        )
        .unwrap();
        let first = task_text(&scenario, KEYED_TASK);
        assert!(first.ends_with(&format!("{closing}\n")), "{first:?}");
        scenario.write(
            &format!("tasks/{KEYED_TASK}"),
            Item::File(&format!("{first}{note}")),
        );
        put(
            &scenario,
            "/notes/b",
            r#"{"$type": "lr/keyed/v1", "n": "x"}"#,
        )
        .unwrap();
        let text = task_text(&scenario, KEYED_TASK);
        let added = text.strip_prefix(&format!("{first}{note}"));
        assert!(
            added.is_some_and(|line| line.starts_with("- `/notes/b`: ")),
            "the note stays word for word and the new entry goes after it: {text:?}"
        );
        assert_eq!(entries(&text).lines().count(), 2, "{text:?}");
    }
}

/// The task a warned put of an invalid `lr/task/v1` record files.
const INVALID_TASK: &str = "board-record-invalid-lr-task-v1.md";

/// A board whose task for invalid `lr/task/v1` records lists `/notes/a`,
/// and the task's text then rewritten by `edit`, which is written back.
fn edited_task(edit: impl Fn(&str) -> String) -> (Scenario, String) {
    let scenario = tasked();
    put(&scenario, "/notes/a", r#"{"$type": "lr/task/v1"}"#).unwrap();
    let edited = edit(&task_text(&scenario, INVALID_TASK));
    scenario.write(&format!("tasks/{INVALID_TASK}"), Item::File(&edited));
    (scenario, edited)
}

/// A person's edit of a task's text.
type Edit = fn(&str) -> String;

/// Each way a person can leave a task's list no longer intact, with the
/// notes they added: the "To fix each" line deleted with notes below the
/// list, the line reworded with notes below it, and a note above the
/// list holding a line that starts as the list's first line does, and a
/// note written inside the list, between its entries and that line.
fn broken_lists() -> [(&'static str, Edit); 4] {
    [
        ("the To fix each line deleted", |filed| {
            let at = filed.find("\nTo fix each: ").unwrap();
            format!(
                "{}\nMy plan: fix /notes/a first.\nThen the rest.\n",
                &filed[..at]
            )
        }),
        ("the To fix each line reworded", |filed| {
            format!(
                "{}\nNotes on the list above.\n",
                filed.replace("To fix each: ", "To fix: ")
            )
        }),
        (
            "a note above the list starting as its first line",
            |filed| {
                let at = filed.find("\n---\n").unwrap() + 5;
                format!(
                    "{}A note from Sam.\nBoard wrote these records although they fail, says Sam.\nAnd Sam's last line.\n{}",
                    &filed[..at],
                    &filed[at..]
                )
            },
        ),
        ("a note inside the list", |filed| {
            filed.replace(
                "\nTo fix each: ",
                "Notes inside the list: /notes/a waits on Sam.\n\nTo fix each: ",
            )
        }),
    ]
}

#[test]
fn a_warned_put_keeps_every_line_a_person_wrote_when_the_tasks_list_is_not_intact() {
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    for (case, edit) in broken_lists() {
        let (scenario, edited) = edited_task(edit);
        put(&scenario, "/notes/b", invalid).unwrap();
        let text = task_text(&scenario, INVALID_TASK);
        let kept = (edited.lines()).filter(|line| !text.lines().any(|each| each == *line));
        assert_eq!(kept.collect::<Vec<_>>(), [] as [&str; 0], "{case}: {text}");
        let note = |line: &&str| {
            ["Sam", "plan", "Notes"]
                .iter()
                .any(|word| line.contains(word))
        };
        for line in edited.lines().filter(note) {
            assert_eq!(text.matches(line).count(), 1, "{case}: {line}: {text}");
        }
        assert!(text.contains("- `/notes/b`: "), "{case}: {text}");
    }
}

/// Each way a person can edit a task's list while keeping its shape: the
/// middle of the "To fix each" line rewritten, an entry's message replaced
/// with their own note, and an older list from another code's task quoted
/// in a code fence above the list, holding a path that warns later; and
/// the whole list replaced by a note with no line ending, so the entries
/// go at the end, or by a code fence left open, so they go above it.
fn shaped_edits() -> [(&'static str, Edit); 5] {
    [
        ("the list replaced by a note", |filed| {
            let at = filed.find("\n---\n").unwrap() + 5;
            format!("{}Sam took the list to the tracker.", &filed[..at])
        }),
        ("the list replaced by a code fence left open", |filed| {
            let at = filed.find("\n---\n").unwrap() + 5;
            format!("{}Sam's log:\n```\n- `/notes/b`: seen\n", &filed[..at])
        }),
        ("the To fix each line's middle rewritten", |filed| {
            let start = filed.find("To fix each: ").unwrap() + "To fix each: ".len();
            let end = filed.find("`board check <path>`").unwrap();
            format!(
                "{}ask Sam which schema is right, then put it again. {}",
                &filed[..start],
                &filed[end..]
            )
        }),
        ("an entry's message replaced", |filed| {
            let start = filed.find("- `/notes/a`: ").unwrap();
            let end = start + filed[start..].find('\n').unwrap();
            format!(
                "{}- `/notes/a`: Sam is on it, see the thread.{}",
                &filed[..start],
                &filed[end..]
            )
        }),
        ("an older list quoted in a code fence", |filed| {
            let at = filed.find("\n---\n").unwrap() + 5;
            format!(
                "{}The list we had last week:\n\n```\nBoard wrote these records although they fail `board::record::unknown_type`.\n\n- `/notes/old`: no schema for lr/old/v1\n\nTo fix each: write the schema. `board check <path>` says whether a record is clean; mark this task done once every record listed is.\n```\n{}",
                &filed[..at],
                &filed[at..]
            )
        }),
    ]
}

/// `filed` with `text` written directly under the entry of `/notes/a`.
fn under_entry_a(filed: &str, text: &str) -> String {
    let start = filed.find("- `/notes/a`: ").unwrap();
    let end = start + filed[start..].find('\n').unwrap() + 1;
    format!("{}{text}{}", &filed[..end], &filed[end..])
}

/// Each block a person can write in a task that a new entry line placed
/// after the last entry it finds would land inside or under: a log in a
/// fence under an entry with a blank line inside the fence, a fence
/// indented four spaces under an entry, a note under an entry after a
/// blank line, and an entry-shaped line inside an HTML comment and inside
/// a `<details>` block followed by a blank line, each at the end.
fn blocks_under_entries() -> [(&'static str, Edit); 5] {
    [
        (
            "a log in a fence under an entry with a blank line in it",
            |filed| {
                under_entry_a(
                    filed,
                    "  Sam's log:\n    ```\n    one\n\n    two\n    ```\n",
                )
            },
        ),
        ("a fence indented four spaces under an entry", |filed| {
            under_entry_a(filed, "    ```\n    one\n\n    two\n    ```\n")
        }),
        ("a note under an entry after a blank line", |filed| {
            under_entry_a(filed, "\n  Sam: a waits on the schema PR.\n")
        }),
        ("an entry inside an HTML comment", |filed| {
            format!("{filed}\n<!--\n- `/notes/hidden`: kept out of sight\n\nmore\n-->\n")
        }),
        ("an entry inside a details block", |filed| {
            format!(
                "{filed}\n<details>\n<summary>Older</summary>\n- `/notes/folded`: folded away\nmore\n</details>\n\n"
            )
        }),
    ]
}

#[test]
fn a_warned_put_appends_its_entry_at_the_end_of_the_task_under_every_block_a_person_wrote() {
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let mut failed = Vec::new();
    for (case, edit) in blocks_under_entries() {
        let (scenario, edited) = edited_task(edit);
        put(&scenario, "/notes/b", invalid).unwrap();
        let text = task_text(&scenario, INVALID_TASK);
        let added = text.strip_prefix(edited.as_str());
        if !added.is_some_and(|line| {
            line.starts_with("- `/notes/b`: ") && line.matches('\n').count() == 1
        }) {
            failed.push(format!("{case}: the entry is not at the end:\n{text}"));
        }
        if let Err(why) = appends_one_line(invalid, edit) {
            failed.push(format!("{case}: {why}"));
        }
    }
    assert_eq!(failed, [] as [String; 0]);
}

#[test]
fn a_warned_put_appends_one_entry_line_and_keeps_every_byte_a_person_wrote() {
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let edits = shaped_edits().into_iter().chain(broken_lists());
    let failed: Vec<String> = (edits.filter_map(|(case, edit)| {
        appends_one_line(invalid, edit)
            .err()
            .map(|why| format!("{case}: {why}"))
    }))
    .collect();
    assert_eq!(failed, [] as [String; 0]);
}

/// Whether warned puts into a task `edit` rewrote add one entry line for
/// each path it does not list and leave every other byte as it was, and
/// whether three rounds of the same puts then leave the task unchanged.
fn appends_one_line(invalid: &str, edit: Edit) -> Result<(), String> {
    let (scenario, edited) = edited_task(edit);
    let mut before = edited;
    for path in ["/notes/b", "/notes/old"] {
        put(&scenario, path, invalid).unwrap();
        let text = task_text(&scenario, INVALID_TASK);
        let line = inserted_line(&before, &text).ok_or_else(|| {
            format!("{path}: the task changed by more than one line:\n{before}\n=>\n{text}")
        })?;
        if !line.starts_with(&format!("- `{path}`: ")) || line.matches('\n').count() != 1 {
            return Err(format!(
                "{path}: the inserted text is not one entry: {line:?}"
            ));
        }
        before = text;
    }
    // A person who deleted the entry of `/notes/a` gets it back once;
    // otherwise its entry, the person's words included, stays as it is.
    put(&scenario, "/notes/a", invalid).unwrap();
    let text = task_text(&scenario, INVALID_TASK);
    if before.contains("\n- `/notes/a`: ") && text != before {
        return Err(format!("/notes/a changed the task:\n{before}\n=>\n{text}"));
    }
    let before = text;
    for _ in 0..3 {
        for path in ["/notes/a", "/notes/b", "/notes/old"] {
            put(&scenario, path, invalid).unwrap();
            let text = task_text(&scenario, INVALID_TASK);
            if text != before {
                return Err(format!(
                    "{path} again changed the task:\n{before}\n=>\n{text}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn a_warned_put_keeps_the_tasks_frontmatter_comments_and_key_order_and_changes_only_its_status_line()
 {
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let (scenario, edited) = edited_task(|filed| {
        let (head, prose) = filed.split_at(filed.find("\n---\n").unwrap() + 5);
        let title = (head.lines())
            .find(|line| line.starts_with("title:"))
            .unwrap();
        let reordered = format!(
            "---\n# Filed by Board; Sam keeps it.\n{title}\n$type: \"tasks/task/v3\"  # the type\nstatus: done # closed by Sam\n---\n"
        );
        format!("{reordered}{prose}")
    });
    put(&scenario, "/notes/b", invalid).unwrap();
    let text = task_text(&scenario, INVALID_TASK);
    let head = |text: &str| text[..text.find("\n---\n").unwrap() + 5].to_owned();
    assert_eq!(
        head(&text),
        head(&edited).replace("status: done # closed by Sam", "status: \"open\""),
        "{text}"
    );
    put(&scenario, "/notes/c", invalid).unwrap();
    let again = task_text(&scenario, INVALID_TASK);
    assert_eq!(
        head(&again),
        head(&text),
        "an open task's frontmatter is kept"
    );
}

#[test]
fn a_path_holding_a_backtick_and_a_colon_is_listed_once_after_three_warned_puts() {
    let scenario = tasked();
    for _ in 0..3 {
        put(&scenario, "/notes/a`: b", r#"{"$type": "lr/task/v1"}"#).unwrap();
    }
    let text = task_text(&scenario, INVALID_TASK);
    assert_eq!(entries(&text).lines().count(), 1, "{text}");
    assert!(text.contains("/notes/a`: b"), "{text}");
}

#[test]
fn a_task_whose_status_is_a_block_is_left_alone_and_the_warning_names_no_task() {
    let (scenario, edited) =
        edited_task(|filed| filed.replace("status: \"open\"\n", "status: >-\n  done\n"));
    let report = put(&scenario, "/notes/b", r#"{"$type": "lr/task/v1"}"#).unwrap();
    assert_eq!(report.writes[0].warnings[0].task, None);
    assert_eq!(task_text(&scenario, INVALID_TASK), edited);
}

/// An indented line after the status line may continue its value, so the
/// put does not replace that one line, even when the line is a comment.
#[test]
fn a_task_whose_status_line_is_followed_by_an_indented_line_is_left_alone() {
    let (scenario, edited) = edited_task(|filed| {
        filed.replace("status: \"open\"\n", "status: done\n  # closed by Sam\n")
    });
    let report = put(&scenario, "/notes/b", r#"{"$type": "lr/task/v1"}"#).unwrap();
    assert_eq!(report.writes[0].warnings[0].task, None);
    assert_eq!(task_text(&scenario, INVALID_TASK), edited);
}

#[test]
fn a_warned_put_adds_an_open_status_to_a_task_that_has_none_and_lists_its_entry() {
    let (scenario, edited) = edited_task(|filed| filed.replace("status: \"open\"\n", ""));
    let report = put(&scenario, "/notes/b", r#"{"$type": "lr/task/v1"}"#).unwrap();
    let task = format!("/tasks/{INVALID_TASK}");
    assert_eq!(
        report.writes[0].warnings[0].task.as_deref(),
        Some(task.as_str())
    );
    let text = task_text(&scenario, INVALID_TASK);
    let close = edited.find("\n---\n").unwrap();
    let reopened = format!("{}\nstatus: \"open\"{}", &edited[..close], &edited[close..]);
    assert_eq!(
        inserted_line(&reopened, &text)
            .as_deref()
            .map(|line| line.starts_with("- `/notes/b`: ")),
        Some(true),
        "{text}"
    );
}

#[test]
fn a_path_ending_with_a_backtick_is_listed_as_a_code_span_padded_with_spaces() {
    let scenario = tasked();
    put(&scenario, "/notes/a`", r#"{"$type": "lr/task/v1"}"#).unwrap();
    let text = task_text(&scenario, INVALID_TASK);
    assert!(entries(&text).starts_with("- `` /notes/a` ``: "), "{text}");
}

/// A task with no body: its frontmatter alone, each line ending with
/// `newline`, and `last` after its closing `---` line.
fn bodyless(newline: &str, last: &str) -> String {
    format!(
        "---{newline}$type: \"tasks/task/v3\"{newline}title: \"Records fail\"{newline}status: \"open\"{newline}---{last}"
    )
}

#[test]
fn a_warned_put_lists_its_entry_on_its_own_line_under_a_task_with_no_body_and_later_puts_leave_it_unchanged()
 {
    let cases = [
        ("no final line ending", "\n", ""),
        ("a final line ending", "\n", "\n"),
        ("CRLF and no final line ending", "\r\n", ""),
        ("CRLF and a final line ending", "\r\n", "\r\n"),
    ];
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    for (case, newline, last) in cases {
        let scenario = tasked();
        scenario.write(
            &format!("tasks/{INVALID_TASK}"),
            Item::File(&bodyless(newline, last)),
        );
        let report = put(&scenario, "/notes/z2", invalid).unwrap();
        let task = format!("/tasks/{INVALID_TASK}");
        assert_eq!(
            report.writes[0].warnings[0].task.as_deref(),
            Some(task.as_str()),
            "{case}"
        );
        let text = task_text(&scenario, INVALID_TASK);
        let added = text.strip_prefix(&bodyless(newline, newline));
        assert!(
            added.is_some_and(|line| line.starts_with("- `/notes/z2`: ")
                && line.ends_with(newline)
                && line.matches('\n').count() == 1
                && line.matches('\r').count() == newline.matches('\r').count()),
            "{case}: the closing line stays on its own line and the entry follows it: {text:?}"
        );
        let read = open(&scenario).get(&path(&task)).unwrap();
        let record = read
            .record
            .unwrap_or_else(|refusal| panic!("{case}: {refusal:?}"));
        assert_eq!(record["$type"], "tasks/task/v3", "{case}");
        assert_eq!(record["status"], "open", "{case}");
        for _ in 0..3 {
            let again = put(&scenario, "/notes/z2", invalid).unwrap();
            assert_eq!(
                again.writes[0].warnings[0].task.as_deref(),
                Some(task.as_str()),
                "{case}"
            );
            assert_eq!(task_text(&scenario, INVALID_TASK), text, "{case}");
        }
    }
}

/// A new task's hint line gives the hint for every record it lists, so
/// it names no one record's path, even for a code whose hint names the
/// path it is given.
#[test]
fn a_new_tasks_hint_line_names_no_single_records_path() {
    let at = path("/notes/a");
    let fields = Fields {
        path: Some(at.clone()),
        ..Fields::default()
    };
    assert!(Code::RecordNotARecord.hint(&fields).contains("/notes/a"));
    let warning = crate::put::Warning {
        code: Code::RecordNotARecord,
        message: "not a record".to_owned(),
        refusal: "not a record".to_owned(),
        fields,
        record_type: None,
        task: None,
        shown_task: None,
        listed: "not a record".to_owned(),
        faults: 1,
        listing: None,
    };
    let text = crate::put::warn::task_text(None, &[(at, &warning)]).unwrap();
    let fix = (text.lines())
        .find(|line| line.starts_with("To fix each: "))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(!fix.contains("/notes/a"), "{fix}");
    assert!(text.contains("- `/notes/a`: "), "{text}");
}
