//! A put writes a record that fails a check whose class warns, returns the
//! warning and files one task for it; a strict put, or a board whose
//! `refuse` list names the code, refuses it as before. A check whose class
//! is harmful refuses whatever the setting.

use board_model::Code;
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

/// Each warn-class record, the code it warns with and the task it files.
const WARNED: [(&str, Code, &str); 4] = [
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
        r#"{"title": "no type"}"#,
        Code::PutInvalid,
        "board-put-invalid-untyped.md",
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
fn a_second_warned_write_extends_the_same_task_and_a_listed_path_is_listed_once() {
    let scenario = tasked();
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    put(&scenario, "/notes/a", invalid).unwrap();
    put(&scenario, "/notes/b", invalid).unwrap();
    put(
        &scenario,
        "/notes/a",
        r#"{"$type": "lr/task/v1", "title": 1}"#,
    )
    .unwrap();
    let text = task_text(&scenario, "board-record-invalid-lr-task-v1.md");
    assert_eq!(text.matches("- `/notes/a`:").count(), 1, "{text}");
    assert_eq!(text.matches("- `/notes/b`:").count(), 1, "{text}");
    assert!(
        text.contains("\"/title\""),
        "the newer message replaces the older: {text}"
    );
}

#[test]
fn a_task_lists_at_most_fifty_paths_and_counts_the_rest() {
    let scenario = tasked();
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let lines: String = (0..crate::MAX_TASK_PATHS + 3)
        .map(|at| format!(r#"{{"path": "/notes/{at}", "record": {invalid}}}"#) + "\n")
        .collect();
    open(&scenario).put_batch(&mut lines.as_bytes()).unwrap();
    let text = task_text(&scenario, "board-record-invalid-lr-task-v1.md");
    assert_eq!(
        text.matches("\n- `").count(),
        crate::MAX_TASK_PATHS,
        "{text}"
    );
    assert!(text.contains("\nand 3 more.\n"), "{text}");
    put(&scenario, "/notes/more", invalid).unwrap();
    let text = task_text(&scenario, "board-record-invalid-lr-task-v1.md");
    assert!(text.contains("\nand 4 more.\n"), "{text}");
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
        ("[1]", Code::PutInvalid),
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
fn a_batch_over_its_line_cap_lands_in_several_commits_and_a_strict_one_is_refused() {
    let scenario = super::committing();
    let lines: String = (0..5)
        .map(|at| format!(r#"{{"path": "/notes/{at}", "record": {}}}"#, task("")) + "\n")
        .collect();
    let before = commits(&scenario);
    let mut board = open(&scenario);
    board.batch_part = 2;
    let report = board.put_batch(&mut lines.as_bytes()).unwrap();
    assert_eq!(report.writes.len(), 5);
    assert_eq!(commits(&scenario), before + 3);
    assert_eq!(report.commit, scenario.head().map(|head| head.id));
    let mut strict = open(&scenario);
    strict.batch_part = 2;
    strict.put_strictly();
    let refused = strict.put_batch(&mut lines.as_bytes()).unwrap_err();
    assert!(matches!(refused, PutError::TooManyLines));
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
        Some("the record for /notes/a: it has no $type"),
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

#[test]
fn a_part_refused_after_earlier_parts_landed_says_which_lines_were_written_and_committed() {
    let scenario = super::committing();
    let mut lines: String = (0..4)
        .map(|at| format!(r#"{{"path": "/notes/{at}", "record": {}}}"#, task("")) + "\n")
        .collect();
    lines.push_str("{\"path\": \"/notes/x\", \"record\": {\"$type\": \"board/nope/v1\"}}\n");
    let before = commits(&scenario);
    let mut board = open(&scenario);
    board.batch_part = 2;
    let refused = board.put_batch(&mut lines.as_bytes()).unwrap_err();
    assert_eq!(commits(&scenario), before + 2, "two parts landed");
    let refusal = refused.refusal();
    assert!(
        refusal
            .message
            .starts_with("lines 1 to 4 of the batch were written and committed in "),
        "{}",
        refusal.message
    );
    let hint = refusal.hint.unwrap_or_default();
    assert!(
        !hint.contains("nothing was written") && hint.contains("after line 4"),
        "{hint}"
    );
    let PutError::PartRefused { refused, .. } = refused else {
        panic!("a part's refusal");
    };
    let PutError::Batch { refusals, .. } = *refused else {
        panic!("the part's batch refusal");
    };
    assert_eq!(
        refusals[0].line, 5,
        "the line is numbered in the whole batch"
    );
}
