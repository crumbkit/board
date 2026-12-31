//! A put writes a record that fails a check whose class warns and returns
//! the warning; a strict put, or a board whose `refuse` list names the
//! code, refuses it as before. A check whose class is harmful refuses
//! whatever the setting.

use board_model::Code;
use board_scenario::{Item, Scenario};

use super::{board, file, path};
use crate::put::{Expect, PutError, PutReport};
use crate::tests::{open, task};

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

/// Each warn-class record and the code it warns with.
const WARNED: [(&str, Code); 3] = [
    (r#"{"$type": "lr/task/v1"}"#, Code::RecordInvalid),
    (
        r#"{"$type": "lr/none/v1", "title": "t"}"#,
        Code::RecordUnknownType,
    ),
    (r#"{"$type": "Not A Type"}"#, Code::RecordBadType),
];

#[test]
fn each_warn_class_record_is_written_with_a_warning_and_a_valid_twin_carries_none() {
    for (record, code) in WARNED {
        let scenario = board();
        let report = put(&scenario, "/notes/a", record).unwrap();
        assert!(
            file(&scenario, "notes/a.json").is_some(),
            "{code}: the record is written"
        );
        assert_eq!(report.writes.len(), 1, "{code}: no extra file is written");
        let warnings = &report.writes[0].warnings;
        assert_eq!(warnings.len(), 1, "{code}: {warnings:?}");
        assert_eq!(warnings[0].code, code);
        assert!(!scenario.workdir().join("tasks").exists(), "{code}");
    }
    let scenario = board();
    let report = put(&scenario, "/notes/a", &task("")).unwrap();
    assert_eq!(report.writes[0].warnings, []);
    assert_eq!(report.writes.len(), 1);
}

#[test]
fn a_strict_put_refuses_each_warn_class_record_and_writes_nothing() {
    for (record, code) in WARNED {
        let scenario = board();
        let mut board = open(&scenario);
        board.put_strictly();
        let refused = board
            .put(&path("/notes/a"), Expect::Any, record.as_bytes())
            .unwrap_err();
        assert_eq!(refused.code(), code);
        assert_eq!(file(&scenario, "notes/a.json"), None);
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
fn valid_json_with_no_type_is_written_in_canonical_form_with_one_warning() {
    for untyped in UNTYPED {
        let scenario = board();
        let report = put(&scenario, "/notes/a", untyped).unwrap();
        assert_eq!(
            file(&scenario, "notes/a.json"),
            Some(super::canonical(untyped)),
            "{untyped}"
        );
        assert_eq!(report.writes.len(), 1, "{untyped}");
        let warnings = &report.writes[0].warnings;
        assert_eq!(warnings.len(), 1, "{untyped}: {warnings:?}");
        assert_eq!(warnings[0].code, Code::PutInvalid, "{untyped}");
        let said = if untyped.starts_with('{') {
            "the record for /notes/a: it has no $type"
        } else {
            "the record for /notes/a: it is not a json object"
        };
        assert_eq!(warnings[0].message, said, "{untyped}");
        assert!(!scenario.workdir().join("tasks").exists(), "{untyped}");
    }
}

#[test]
fn a_strict_put_refuses_valid_json_with_no_type_and_writes_nothing() {
    for untyped in UNTYPED {
        let scenario = board();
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
    let scenario = board();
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
fn an_as_is_put_stores_bytes_that_are_not_json_unchanged_with_one_unchecked_warning() {
    let scenario = board();
    let bytes = b"counts: {a: 1,\n";
    let report = as_is(&scenario, "/notes/a", bytes).unwrap();
    assert_eq!(file(&scenario, "notes/a.json").as_deref(), Some(&bytes[..]));
    assert_eq!(report.writes.len(), 1);
    let warnings = &report.writes[0].warnings;
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].code, Code::PutUnchecked);
    assert!(
        warnings[0].message.contains("`board check`"),
        "{}",
        warnings[0].message
    );
    assert!(!scenario.workdir().join("tasks").exists());
}

#[test]
fn an_as_is_put_keeps_every_byte_and_field_of_valid_json_and_says_nothing_of_check() {
    let scenario = board();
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
    let scenario = board();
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
    let scenario = board();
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
    let scenario = board();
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
    let scenario = board();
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
    let scenario = board();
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
    let scenario = board();
    let over = vec![b'x'; board_model::MAX_RECORD_BYTES + 1];
    let refused = as_is(&scenario, "/notes/a", &over).unwrap_err();
    assert_eq!(refused.code(), Code::JsonTooLarge);
    assert_eq!(file(&scenario, "notes/a.json"), None);
    as_is(&scenario, "/notes/a", &over[1..]).unwrap();
}

#[test]
fn an_as_is_put_keeps_expect() {
    let scenario = board();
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
    let scenario = board();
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
        let scenario = board();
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
    let scenario = board();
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
fn a_harmful_check_still_refuses_and_its_twin_is_written() {
    let scenario = board();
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
fn a_warned_record_lands_in_one_commit() {
    let scenario = super::committing();
    let before = commits(&scenario);
    let report = put(&scenario, "/notes/a", r#"{"$type": "lr/task/v1"}"#).unwrap();
    assert_eq!(commits(&scenario), before + 1);
    let head = scenario.head().unwrap();
    assert_eq!(Some(head.id), report.commit);
    let index = scenario.index();
    assert!(index.contains_key("notes/a.json"));
}

#[test]
fn a_batch_refused_at_write_time_writes_nothing() {
    let scenario = board();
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
}

#[test]
fn a_batch_writes_every_line_when_one_warns_and_a_strict_line_or_a_harmful_line_refuses_it() {
    let scenario = board();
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
    let scenario = board();
    let report = open(&scenario)
        .put_file(&path("/notes/a.txt"), Expect::Any, b"a\0b")
        .unwrap();
    assert_eq!(report.writes[0].warnings[0].code, Code::PutNul);
    let mut strict = open(&scenario);
    strict.put_strictly();
    let refused = strict
        .put_file(&path("/notes/b.txt"), Expect::Any, b"a\0b")
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutNul);
}

#[test]
fn a_markdown_file_whose_frontmatter_fails_its_schema_is_written_with_a_warning() {
    let scenario = board();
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
        let scenario = board();
        let before = file(&scenario, ".board/board.json");
        let refused = put(&scenario, "/.board/board", record).unwrap_err();
        assert_eq!(refused.code(), code, "{case}");
        assert_eq!(file(&scenario, ".board/board.json"), before, "{case}");
        assert!(
            crate::Board::open(scenario.workdir(), None).is_ok(),
            "{case}: the board still opens"
        );
    }
    let scenario = board();
    let config = r#"{"$type": "board/config/v2", "commit_on_put": false, "refuse": []}"#;
    let report = put(&scenario, "/.board/board", config).unwrap();
    assert_eq!(report.writes[0].warnings, []);
    assert!(crate::Board::open(scenario.workdir(), None).is_ok());
}

#[test]
fn a_warning_states_the_fault_and_never_says_the_record_was_refused() {
    let said = [
        None,
        Some(
            "the record for /notes/a: no schema for lr/none/v1 at .board/types/lr/none/v1.schema.json",
        ),
        Some("the record for /notes/a: its $type is not of the form <namespace>/<kind>/v<n>"),
    ];
    for ((record, code), said) in WARNED.into_iter().zip(said) {
        let scenario = board();
        let report = put(&scenario, "/notes/a", record).unwrap();
        let message = &report.writes[0].warnings[0].message;
        if let Some(said) = said {
            assert_eq!(message, said, "{code}");
        }
        assert!(!message.contains("refused"), "{code}: {message}");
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
    let scenario = board();
    let report = open(&scenario)
        .put_file(&path("/notes/a.txt"), Expect::Any, b"a\0b")
        .unwrap();
    let message = &report.writes[0].warnings[0].message;
    assert_eq!(message, "/notes/a.txt holds NUL at byte offset 1");
}

#[test]
fn a_put_under_the_boards_own_folder_keeps_each_refusal_that_warns_elsewhere() {
    for (at, record) in [
        ("/.board/types/demo/note/v1.schema", r#"{"type": 5}"#),
        ("/.board/types/board/x/v1.schema", r#"{"type": "object"}"#),
        ("/.board/plugins/evil/plugin", r#"{"name": 5}"#),
        ("/.board/notes/a", r#"{"$type": "lr/none/v1"}"#),
    ] {
        let scenario = board();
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
