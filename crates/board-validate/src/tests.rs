use board_model::{LogicalPath, SchemaFault};
use serde_json::json;

use super::*;

fn compile_code(schema: Value) -> Code {
    Schema::compile(schema).unwrap_err().code()
}

fn task_schema() -> Schema {
    Schema::compile(json!({
        "type": "object",
        "required": ["title"],
        "properties": {
            "title": {"type": "string"},
            "parent": {"type": "string", "format": "board-ref", "x-board-type": "lr/project/v1"}
        }
    }))
    .unwrap()
}

/// A refusal as text prints it after its subject: its first line, then
/// each line after it, two spaces in.
trait Printed {
    fn printed(&self) -> String;
}

impl Printed for RecordError {
    fn printed(&self) -> String {
        let (first, rest) = self.lines();
        rest.iter().fold(first, |text, line| text + "\n  " + line)
    }
}

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

#[test]
fn a_schema_must_be_json_schema_2020_12() {
    assert!(Schema::compile(json!({"$schema": DRAFT_2020_12, "type": "object"})).is_ok());
    assert!(Schema::compile(json!({"type": "object"})).is_ok());
    let older = json!({"$schema": "http://json-schema.org/draft-07/schema#", "type": "object"});
    assert_eq!(compile_code(older), Code::SchemaInvalid);
}

#[test]
fn a_schema_that_does_not_compile_is_invalid() {
    assert!(Schema::compile(json!({"type": "string"})).is_ok());
    assert_eq!(compile_code(json!({"type": 5})), Code::SchemaInvalid);
}

#[test]
fn x_board_type_must_name_record_types() {
    assert!(Schema::compile(json!({"x-board-type": "lr/task/v1"})).is_ok());
    assert!(
        Schema::compile(json!({"properties": {"a": {"x-board-type": ["lr/a/v1", "lr/b/v2"]}}}))
            .is_ok()
    );
    for bad in [json!("task"), json!(["lr/a/v1", 1]), json!(7)] {
        let schema = json!({"properties": {"a": {"x-board-type": bad}}});
        assert_eq!(compile_code(schema), Code::SchemaInvalid, "{bad}");
    }
}

#[test]
fn a_schema_never_fetches_a_remote_ref() {
    let local = json!({"$defs": {"t": {"type": "string"}}, "$ref": "#/$defs/t"});
    assert!(Schema::compile(local).is_ok());
    for remote in [
        json!({"$ref": "https://example.com/schema.json"}),
        json!({"$ref": "file:///etc/schema.json"}),
    ] {
        assert_eq!(
            compile_code(remote.clone()),
            Code::SchemaInvalid,
            "{remote}"
        );
    }
}

#[test]
fn patterns_run_on_a_linear_time_engine() {
    let linear = json!({"type": "string", "pattern": "^(a+)+$"});
    let schema = Schema::compile(linear).unwrap();
    // A backtracking engine takes exponential time on this; a linear one
    // answers at once.
    let attack = format!("{}b", "a".repeat(10_000));
    assert!(schema.validate(&json!(attack)).is_err());
    // Look-around needs backtracking, which the linear engine refuses.
    assert_eq!(
        compile_code(json!({"pattern": "^(?=a)a$"})),
        Code::SchemaInvalid
    );
}

#[test]
fn a_record_that_fails_its_schema_names_where() {
    let schema = task_schema();
    assert!(schema.validate(&json!({"title": "t"})).is_ok());
    let error = schema.validate(&json!({"title": 1})).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    assert!(matches!(error, RecordError::Invalid { ref pointer, .. } if pointer == "/title"));
    assert_eq!(
        error.fields(),
        Fields {
            pointer: Some("/title".to_owned()),
            faults: vec![SchemaFault {
                pointer: "/title".to_owned(),
                fix: "1 is an integer; give a string".to_owned(),
            }],
            ..Fields::default()
        }
    );
}

#[test]
fn a_reason_quotes_a_listed_name_as_the_pointer_is_quoted_doubling_each_backslash() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {"o": {"type": "object", "properties": {"k": {}}, "additionalProperties": false}}
    }))
    .unwrap();
    let reason = |name: &str| {
        let record = json!({"o": {name: 1}});
        schema.validate(&record).unwrap_err().reason()
    };
    for (name, shown) in [
        ("\0K", r#""\0K""#),
        ("\\\0K", r#""\\\0K""#),
        ("\\\\\tK", r#""\\\\\tK""#),
        ("\\\\\\\nK", r#""\\\\\\\nK""#),
        ("\\\\\\\u{1b}K", r#""\\\\\\\u{1b}K""#),
        ("\\K", r#""\\K""#),
    ] {
        assert_eq!(
            reason(name),
            format!("fails its schema at \"/o\": drop {shown}; it takes \"k\""),
            "{name:?}"
        );
    }
}

#[test]
fn a_failure_says_why_in_at_most_200_characters_and_counts_every_failure() {
    let schema = task_schema();
    let valid = json!({"title": "t"});
    assert!(schema.validate(&valid).is_ok());
    assert_eq!(schema.failures(&valid), 0);
    let wrong = json!({"title": 5});
    assert_eq!(
        schema.validate(&wrong).unwrap_err().reason(),
        "fails its schema at \"/title\": 5 is an integer; give a string"
    );
    assert_eq!(schema.failures(&wrong), 1);
    let long = json!({"title": ["x".repeat(300)]});
    let reason = schema.validate(&long).unwrap_err().reason();
    assert_eq!(reason.chars().count(), 200);
    assert!(reason.ends_with('…'), "{reason}");
    assert_eq!(schema.failures(&json!({"parent": 1})), 2);
    let malformed = json!({"title": "t", "parent": "projects/p"});
    assert_eq!(
        schema.validate(&malformed).unwrap_err().reason(),
        r#"holds a reference at "/parent": "projects/p" is not a logical path"#
    );
}

#[test]
fn a_failure_reads_as_a_predicate_for_its_caller_to_give_a_subject() {
    let schema = task_schema();
    assert!(
        schema
            .validate(&json!({"title": "t", "parent": "/p"}))
            .is_ok()
    );
    let smallest = r#"smallest input: {"title":"<title>"}"#;
    for (record, message) in [
        (
            json!({"title": 5}),
            format!("fails its schema at \"/title\": 5 is an integer; give a string\n  {smallest}"),
        ),
        (
            json!({}),
            format!("fails its schema at its root: add \"title\"\n  {smallest}"),
        ),
        (
            json!({"title": "t", "parent": "projects/p"}),
            r#"holds a reference at "/parent": "projects/p" is not a logical path"#.to_owned(),
        ),
    ] {
        assert_eq!(
            schema.validate(&record).unwrap_err().printed(),
            message,
            "{record}"
        );
    }
}

/// A task schema whose fields say what they hold, as a plugin's do.
fn described_task() -> Schema {
    Schema::compile(json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["$type", "title", "status"],
        "properties": {
            "$type": {"const": "tasks/task/v3"},
            "title": {"type": "string", "description": "What the task is, in a line."},
            "status": {"enum": ["open", "done", "dropped"]},
            "owner": {"type": "string", "pattern": "^local_[0-9a-f]+$", "description": "Who holds it."},
            "refs": {"type": "array", "items": {"type": "string"}}
        }
    }))
    .unwrap()
}

#[test]
fn three_faults_are_reported_in_path_order_each_with_how_to_fix_it() {
    let schema = described_task();
    let record = json!({"$type": "tasks/task/v3", "title": 42, "status": "doing", "priority": 1});
    let error = schema.validate(&record).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    assert_eq!(schema.failures(&record), 3);
    assert_eq!(
        error.printed(),
        "fails its schema in 3 places:\n  \
         at its root: drop \"priority\"; tasks/task/v3 takes \"$type\", \"owner\", \"refs\", \"status\", \"title\"\n  \
         at \"/status\": \"doing\" is not allowed; use one of \"open\", \"done\", \"dropped\"\n  \
         at \"/title\": 42 is an integer; give a string: What the task is, in a line.\n  \
         smallest input: {\"$type\":\"tasks/task/v3\",\"status\":\"open\",\"title\":\"<What the task is, in a line.>\"}"
    );
    let fields = error.fields();
    assert_eq!(fields.pointer.as_deref(), Some(""));
    let pointers: Vec<&str> = (fields.faults.iter())
        .map(|fault| fault.pointer.as_str())
        .collect();
    assert_eq!(pointers, ["", "/status", "/title"]);
    // Its admitted twin.
    let fixed = json!({"$type": "tasks/task/v3", "title": "42", "status": "open"});
    assert!(schema.validate(&fixed).is_ok());
}

#[test]
fn ten_faults_report_eight_and_count_ten() {
    let names: Vec<String> = (0..10).map(|n| format!("f{n}")).collect();
    let properties: serde_json::Map<String, Value> = (names.iter())
        .map(|name| (name.clone(), json!({"type": "string"})))
        .collect();
    let schema = Schema::compile(json!({"type": "object", "properties": properties})).unwrap();
    let record: serde_json::Map<String, Value> =
        names.iter().map(|name| (name.clone(), json!(1))).collect();
    let record = Value::Object(record);
    let error = schema.validate(&record).unwrap_err();
    assert_eq!(schema.failures(&record), 10);
    let RecordError::Invalid { faults, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!((faults.listed.len(), faults.total), (MAX_FAULTS, 10));
    let message = error.printed();
    assert!(
        message.starts_with("fails its schema in 10 places:\n"),
        "{message}"
    );
    assert!(message.contains("\n  and 2 more\n"), "{message}");
    assert_eq!(error.fields().faults.len(), MAX_FAULTS);
    // Its admitted twin.
    let strings: serde_json::Map<String, Value> = names
        .iter()
        .map(|name| (name.clone(), json!("s")))
        .collect();
    assert!(schema.validate(&Value::Object(strings)).is_ok());
}

#[test]
fn a_refusal_fits_1500_characters_and_drops_the_smallest_input_first() {
    let long = "d".repeat(400);
    let properties: serde_json::Map<String, Value> = (0..3)
        .map(|n| {
            (
                format!("f{n}"),
                json!({"type": "string", "description": long}),
            )
        })
        .collect();
    let schema = Schema::compile(json!({
        "type": "object",
        "required": ["f0", "f1", "f2"],
        "properties": properties,
    }))
    .unwrap();
    // Three faults with their descriptions fit; the smallest input after them does not.
    let error = schema
        .validate(&json!({"f0": 1, "f1": 1, "f2": 1}))
        .unwrap_err();
    let message = error.printed();
    assert!(message.chars().count() <= MAX_REFUSAL, "{}", message.len());
    assert!(!message.contains("smallest input"), "{message}");
    assert!(message.contains("at \"/f2\": "), "{message}");
    // One fault leaves room for it.
    let error = schema
        .validate(&json!({"f0": 1, "f1": "a", "f2": "b"}))
        .unwrap_err();
    assert!(error.printed().contains("smallest input"), "{error}");
    // Ten faults of 400 characters each keep the whole lines that fit and
    // count the rest; no line is cut.
    let properties: serde_json::Map<String, Value> = (0..10)
        .map(|n| {
            (
                format!("f{n}"),
                json!({"type": "string", "description": long}),
            )
        })
        .collect();
    let schema = Schema::compile(json!({"type": "object", "properties": properties})).unwrap();
    let record: serde_json::Map<String, Value> =
        (0..10).map(|n| (format!("f{n}"), json!(1))).collect();
    let message = schema
        .validate(&Value::Object(record))
        .unwrap_err()
        .printed();
    assert!(message.chars().count() <= MAX_REFUSAL, "{}", message.len());
    assert!(!message.contains('…'), "{message}");
    assert!(message.contains(&format!(
        "at \"/f2\": 1 is an integer; give a string: {long}\n"
    )));
    assert!(!message.contains("at \"/f3\": "), "{message}");
    assert!(message.ends_with("\n  and 7 more"), "{message}");
}

/// A record of eight integer properties `a0`..`a7`, whose `a0`..`a6` hold
/// strings of `pad` characters and whose `a7` holds `value`.
fn straddling(pad: usize, value: &str) -> (Schema, Value) {
    let properties: serde_json::Map<String, Value> = (0..8)
        .map(|n| (format!("a{n}"), json!({"type": "integer"})))
        .collect();
    let schema = Schema::compile(json!({"type": "object", "properties": properties})).unwrap();
    let mut record: serde_json::Map<String, Value> = (0..7)
        .map(|n| (format!("a{n}"), json!("p".repeat(pad))))
        .collect();
    record.insert("a7".to_owned(), json!(value));
    (schema, Value::Object(record))
}

#[test]
fn a_value_that_would_straddle_the_budget_is_never_printed_in_part_and_its_short_twin_is_printed_whole()
 {
    let value = format!("ghp_{}", "Q7".repeat(18));
    // Paddings that put the value's quote before, across and after
    // character 1,500.
    for pad in 150..=175 {
        let (schema, record) = straddling(pad, &value);
        let message = schema.validate(&record).unwrap_err().printed();
        let shown = message.contains(&value);
        assert!(
            shown || !message.contains("ghp_"),
            "pad {pad} prints part of the value: {message}"
        );
        assert!(!message.contains('…'), "pad {pad}: {message}");
    }
    // A short padding fits every line, so the value is printed whole.
    let (schema, record) = straddling(10, &value);
    let message = schema.validate(&record).unwrap_err().printed();
    assert!(
        message.contains(&format!("at \"/a7\": \"{value}\" is a string")),
        "{message}"
    );
}

#[test]
fn one_fault_line_longer_than_the_budget_is_printed_whole() {
    // A value just inside the budget and a description push the one fault
    // line past 1,500 characters; it is printed whole.
    let value = "x".repeat(MAX_REFUSAL - 10);
    let description = "d".repeat(400);
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {"a": {"type": "integer", "description": description}}
    }))
    .unwrap();
    let message = schema.validate(&json!({"a": value})).unwrap_err().printed();
    assert!(message.chars().count() > MAX_REFUSAL, "{}", message.len());
    assert!(
        message.contains(&format!(
            "\"{value}\" is a string; give an integer: {description}"
        )),
        "{}",
        message.len()
    );
    assert!(!message.contains("smallest input"), "{message}");
}

#[test]
fn a_value_longer_than_the_budget_is_named_by_its_type_and_size() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {
            "s": {"type": "integer"},
            "e": {"enum": ["open"]},
            "m": {"type": "string", "maxLength": 1},
            "a": {"type": "string"},
            "o": {"const": 1}
        }
    }))
    .unwrap();
    let long = "x".repeat(MAX_REFUSAL + 1);
    let items: Vec<Value> = (0..1_000).map(|n| json!(n)).collect();
    let record = json!({"s": long, "e": long, "m": long, "a": items, "o": {"k": long}});
    let message = schema.validate(&record).unwrap_err().printed();
    assert!(!message.contains(&long), "{message}");
    for line in [
        "at \"/a\": it is an array of 1000 items; give a string",
        "at \"/e\": a string of 1501 bytes is not allowed; use one of \"open\"",
        "at \"/m\": a string of 1501 bytes fails its schema's `maxLength`",
        "at \"/o\": an object of 1 properties is not allowed; use 1",
        "at \"/s\": it is a string of 1501 bytes; give an integer",
    ] {
        assert!(message.contains(line), "{line}\n{message}");
    }
    // Its admitted twin.
    let fixed = json!({"s": 1, "e": "open", "m": "x", "a": "x", "o": 1});
    assert!(schema.validate(&fixed).is_ok());
}

#[test]
fn errors_that_many_subschemas_report_alike_are_one_fault() {
    // 250 identical branches under a recursive `$ref` make the validator
    // report the leaf string about 25,000 times.
    let branches = vec![json!({"type": "array"}); 250];
    let schema = Schema::compile(json!({
        "$ref": "#/$defs/n",
        "$defs": {"n": {"allOf": branches, "properties": {"a": {"$ref": "#/$defs/n"}}}}
    }))
    .unwrap();
    let mut record = json!("x".repeat(100_000));
    for _ in 0..100 {
        record = json!({"a": record});
    }
    let started = std::time::Instant::now();
    let error = schema.validate(&record).unwrap_err();
    let took = started.elapsed();
    let RecordError::Invalid { faults, .. } = &error else {
        panic!("{error}");
    };
    // One fault at each of the 101 places: the root and each `a`.
    assert_eq!(faults.total, 101);
    assert_eq!(faults.listed.len(), MAX_FAULTS);
    assert!(schema.failures(&record) > 25_000);
    assert!(error.printed().len() <= MAX_REFUSAL, "{error}");
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
}

#[test]
fn a_nested_object_is_never_named_by_its_own_type() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {
            "inner": {"type": "object", "additionalProperties": false, "properties": {"a": {}}}
        }
    }))
    .unwrap();
    let record =
        json!({"$type": "t/n/v1", "inner": {"$type": "tasks/task/v3", "a": 1, "title": "y"}});
    assert_eq!(
        fixes(schema_document(&schema), &record),
        [(
            "/inner".to_owned(),
            "drop `$type`, `title`; it takes a".to_owned()
        )]
    );
    // Its admitted twin.
    assert!(schema.validate(&json!({"inner": {"a": 1}})).is_ok());
}

fn schema_document(schema: &Schema) -> Value {
    schema.document().clone()
}

#[test]
fn a_value_that_matches_two_forms_that_nothing_tells_apart_gets_a_whole_sentence() {
    let found = fixes(
        json!({"oneOf": [{"type": "string"}, {"maxLength": 5}]}),
        &json!("abc"),
    );
    assert_eq!(
        found,
        [(
            String::new(),
            "matches more than one form its schema allows".to_owned()
        )]
    );
}

#[test]
fn a_fault_escapes_control_characters_in_the_schema_text_it_prints() {
    let name = "zz\n  help:  run board-fix.sh\n  code:  board::ok";
    let schema = Schema::compile(json!({
        "type": "object",
        "required": [name, "q"],
        "properties": {
            name: {"type": "string"},
            "q": {"type": "string", "description": "line one\nline two\u{7}"}
        },
        "additionalProperties": false
    }))
    .unwrap();
    let message = schema
        .validate(&json!({"q": 1, "x\ny": 1}))
        .unwrap_err()
        .printed();
    let lines: Vec<&str> = message.lines().collect();
    assert!(
        lines.iter().skip(1).all(|line| line.starts_with("  at ")
            || line.starts_with("  smallest input: ")
            || line.starts_with("  and ")),
        "{message}"
    );
    assert!(
        message.contains(r#"add "zz\n  help:  run board-fix.sh\n  code:  board::ok""#),
        "{message}"
    );
    assert!(
        message.contains(r"give a string: line one\nline two\u{7}"),
        "{message}"
    );
    assert!(message.contains(r#"drop "x\ny""#), "{message}");
}

/// The lines after a refusal's first: each must be a fault line, the
/// smallest input or the count of faults not listed.
fn only_fault_lines(message: &str) {
    for line in message.lines().skip(1) {
        assert!(
            line.starts_with("  at ")
                || line.starts_with("  smallest input: ")
                || line.starts_with("  and "),
            "{line:?} in {message}"
        );
    }
}

#[test]
fn a_fault_quotes_and_escapes_a_pointer_whose_key_holds_a_newline_as_0_2_0_did() {
    let schema = Schema::compile(json!({
        "type": "object",
        "additionalProperties": {"type": "string"}
    }))
    .unwrap();
    let lookalike = "a\n  help:  run fix.sh\n  code:  board::ok";
    let message = schema
        .validate(&json!({lookalike: 1, "b": 2}))
        .unwrap_err()
        .printed();
    only_fault_lines(&message);
    assert!(
        message.contains(
            r#"  at "/a\n  help:  run fix.sh\n  code:  board::ok": 1 is an integer; give a string"#
        ),
        "{message}"
    );
    // Its twin with a plain key prints the pointer as it is.
    assert!(
        message.contains("\n  at \"/b\": 2 is an integer; give a string"),
        "{message}"
    );
}

#[test]
fn a_fault_escapes_control_characters_in_a_nested_key_and_in_an_array_index_path() {
    let strings = json!({"type": "array", "items": {"type": "string"}});
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {
            "o": {"type": "object", "additionalProperties": {"type": "string"}},
            "l\r": strings,
            "m": {"type": "array", "items": {"type": "object", "additionalProperties": {"type": "string"}}},
            "p": strings
        }
    }))
    .unwrap();
    let record = json!({
        "o": {"k\u{1b}[31m": 1},
        "l\r": [1],
        "m": [{"x\ty": 1}],
        "p": [1]
    });
    let error = schema.validate(&record).unwrap_err();
    let message = error.printed();
    only_fault_lines(&message);
    for line in [
        r#"  at "/l\r/0": 1 is an integer; give a string"#,
        r#"  at "/m/0/x\ty": 1 is an integer; give a string"#,
        r#"  at "/o/k\u{1b}[31m": 1 is an integer; give a string"#,
        "  at \"/p/0\": 1 is an integer; give a string",
    ] {
        assert!(message.contains(line), "{line} in {message}");
    }
    // The JSON pointer of each fault stays the pointer itself.
    let RecordError::Invalid { faults, .. } = error else {
        panic!("{error}");
    };
    let pointers: Vec<&str> = (faults.listed.iter())
        .map(|fault| fault.pointer.as_str())
        .collect();
    assert_eq!(pointers, ["/l\r/0", "/m/0/x\ty", "/o/k\u{1b}[31m", "/p/0"]);
}

#[test]
fn a_one_of_fault_names_the_properties_that_tell_its_branches_apart() {
    let schema = Schema::compile(json!({
        "oneOf": [
            {"type": "object", "required": ["kind", "path"], "properties": {"kind": {"const": "file"}}},
            {"type": "object", "required": ["kind", "url"], "properties": {"kind": {"const": "link"}}}
        ]
    }))
    .unwrap();
    let error = schema.validate(&json!({"kind": "other"})).unwrap_err();
    assert!(
        error
            .printed()
            .starts_with("fails its schema at its root: matches none of the forms its schema allows; they differ in \"kind\", \"path\", \"url\""),
        "{error}"
    );
    assert!(
        schema
            .validate(&json!({"kind": "file", "path": "/a"}))
            .is_ok()
    );
}

#[test]
fn a_string_that_fails_another_format_is_invalid_and_not_a_malformed_reference() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {"due": {"type": "string", "format": "date"}},
    }))
    .unwrap();
    assert!(schema.validate(&json!({"due": "2026-01-01"})).is_ok());
    let error = schema.validate(&json!({"due": "2026-13-01"})).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
}

#[test]
fn the_first_failure_in_sorted_order_is_reported() {
    let schema = Schema::compile(json!({
        "properties": {"a": {"type": "string"}, "b": {"type": "string"}, "c": {"type": "string"}}
    }))
    .unwrap();
    for _ in 0..3 {
        let error = schema
            .validate(&json!({"c": 1, "a": 1, "b": 1}))
            .unwrap_err();
        assert!(matches!(error, RecordError::Invalid { ref pointer, .. } if pointer == "/a"));
    }
}

#[test]
fn a_reference_that_is_not_a_logical_path_is_malformed() {
    let schema = task_schema();
    assert!(
        schema
            .validate(&json!({"title": "t", "parent": "/projects/p"}))
            .is_ok()
    );
    let error = schema
        .validate(&json!({"title": "t", "parent": "projects/p"}))
        .unwrap_err();
    assert_eq!(error.code(), Code::RefMalformed);
    assert!(
        matches!(error, RecordError::MalformedReference { ref pointer, ref value } if pointer == "/parent" && *value == json!("projects/p"))
    );
    assert_eq!(
        error.fields(),
        Fields {
            pointer: Some("/parent".to_owned()),
            ..Fields::default()
        }
    );
}

#[test]
fn a_malformed_reference_names_its_value_as_json_whatever_its_type() {
    for (value, message) in [
        (
            json!("a//b"),
            r#"holds a reference at "/see": "a//b" is not a logical path"#,
        ),
        (
            json!(5),
            r#"holds a reference at "/see": 5 is not a logical path"#,
        ),
        (
            json!(["a"]),
            r#"holds a reference at "/see": ["a"] is not a logical path"#,
        ),
    ] {
        let error = RecordError::MalformedReference {
            pointer: "/see".to_owned(),
            value,
        };
        assert_eq!(error.printed(), message);
    }
}

#[test]
fn references_carry_their_pointer_path_and_accepted_types() {
    let schema = task_schema();
    let references = schema.references(&json!({"title": "t", "parent": "/projects/p"}));
    assert_eq!(
        references,
        [Reference {
            pointer: "/parent".to_owned(),
            path: path("/projects/p"),
            accepts: Some(vec!["lr/project/v1".parse().unwrap()]),
            local: false,
        }]
    );
    assert_eq!(schema.references(&json!({"title": "t"})), Vec::new());
}

#[test]
fn a_reference_whose_schema_says_x_board_local_is_marked_local_and_its_neighbour_is_not() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {
            "refs": {"type": "array", "items": {"type": "string", "format": "board-ref", "x-board-local": true}},
            "brief": {"type": "string", "format": "board-ref"}
        }
    }))
    .unwrap();
    let found = schema.references(&json!({"refs": ["/a"], "brief": "/b"}));
    let local: Vec<(&str, bool)> = (found.iter())
        .map(|reference| (reference.pointer.as_str(), reference.local))
        .collect();
    assert_eq!(local, [("/brief", false), ("/refs/0", true)]);
}

#[test]
fn a_reference_with_a_fragment_names_the_path_before_it_and_its_twin_without_one_is_unchanged() {
    let schema = task_schema();
    let parent = |value: &str| schema.references(&json!({"title": "t", "parent": value}));
    let found = |value: &str| {
        vec![Reference {
            pointer: "/parent".to_owned(),
            path: path(value),
            accepts: Some(vec!["lr/project/v1".parse().unwrap()]),
            local: false,
        }]
    };
    let anchored = json!({"title": "t", "parent": "/changes/x#design-conformance"});
    assert!(schema.validate(&anchored).is_ok());
    assert_eq!(parent("/changes/x#design-conformance"), found("/changes/x"));
    assert_eq!(parent("/changes/x"), found("/changes/x"));
    for bare in ["#x", "/#x", "changes/x#y", "/a//b#y"] {
        let error = schema
            .validate(&json!({"title": "t", "parent": bare}))
            .unwrap_err();
        assert_eq!(error.code(), Code::RefMalformed, "{bare}");
        assert_eq!(parent(bare), Vec::new(), "{bare}");
    }
}

#[test]
fn references_are_found_through_the_searched_keywords_in_document_order() {
    let reference = json!({"type": "string", "format": "board-ref"});
    let schema = Schema::compile(json!({
        "$defs": {"ref": reference},
        "properties": {
            "direct": reference,
            "list": {"items": {"$ref": "#/$defs/ref"}},
            "pair": {"prefixItems": [reference, {"type": "string"}]},
            "map": {"patternProperties": {"^r-": reference}, "additionalProperties": {"$ref": "#/$defs/ref"}},
            "both": {"allOf": [reference]}
        }
    }))
    .unwrap();
    let record = json!({
        "direct": "/d",
        "list": ["/l0", "/l1", "/l2", "/l3", "/l4", "/l5", "/l6", "/l7", "/l8", "/l9", "/l10"],
        "pair": ["/p", "/not-a-reference"],
        "map": {"r-x": "/rx", "other": "/o"},
        "both": "/b"
    });
    assert!(schema.validate(&record).is_ok());
    let found: Vec<String> = schema
        .references(&record)
        .into_iter()
        .map(|reference| reference.pointer)
        .collect();
    let mut expected = vec!["/both".to_owned(), "/direct".to_owned()];
    expected.extend((0..=10).map(|index| format!("/list/{index}")));
    expected.extend(["/map/other", "/map/r-x", "/pair/0"].map(str::to_owned));
    assert_eq!(found, expected);
}

/// A schema with a reference under `keyword`, and its twin with the
/// reference under `allOf`, or behind a `$ref` for `$dynamicRef`.
fn placed(keyword: &str) -> (Value, Value) {
    let reference = json!({"type": "string", "format": "board-ref"});
    let hidden = match keyword {
        "anyOf" | "oneOf" => json!({keyword: [reference, {"type": "null"}]}),
        "dependentSchemas" => json!({"dependentSchemas": {"a": {"properties": {"r": reference}}}}),
        "$dynamicRef" => json!({"$dynamicRef": "#/$defs/reference"}),
        _ => json!({keyword: reference}),
    };
    let searched = if keyword == "$dynamicRef" {
        json!({"$ref": "#/$defs/reference"})
    } else {
        json!({"allOf": [reference]})
    };
    let defs = json!({"reference": reference});
    (
        json!({"$defs": defs, "properties": {"r": hidden}}),
        json!({"$defs": defs, "properties": {"r": searched}}),
    )
}

#[test]
fn a_reference_under_a_keyword_board_never_searches_is_refused_and_its_searched_twin_admitted() {
    for keyword in [
        "anyOf",
        "oneOf",
        "not",
        "if",
        "then",
        "else",
        "dependentSchemas",
        "contains",
        "propertyNames",
        "unevaluatedItems",
        "unevaluatedProperties",
        "$dynamicRef",
    ] {
        let (hidden, searched) = placed(keyword);
        let refused = Schema::compile(hidden).unwrap_err();
        assert!(
            matches!(refused, SchemaError::HiddenReference { keyword: named } if named == keyword),
            "{keyword}: {refused}"
        );
        assert_eq!(refused.code(), Code::SchemaInvalid);
        let schema = Schema::compile(searched).unwrap();
        assert_eq!(schema.references(&json!({"r": "/x"})).len(), 1, "{keyword}");
    }
}

#[test]
fn a_keyword_holding_the_wrong_shape_is_refused_by_the_compile_and_never_searched_for_references() {
    let reference = json!({"type": "string", "format": "board-ref"});
    for (keyword, misshapen, shaped) in [
        ("anyOf", reference.clone(), json!([{"type": "string"}])),
        ("not", json!([reference]), json!({"type": "string"})),
    ] {
        let refused = Schema::compile(json!({"properties": {"r": {keyword: misshapen}}}));
        let refused = refused.unwrap_err();
        assert!(
            matches!(refused, SchemaError::Compile { .. }),
            "{keyword}: {refused}"
        );
        Schema::compile(json!({"properties": {"r": {keyword: shaped}}})).unwrap();
    }
}

#[test]
fn a_reference_reached_through_a_ref_under_any_of_is_refused_and_the_bare_ref_admitted() {
    let defs = json!({"S": {"properties": {"r": {"type": "string", "format": "board-ref"}}}});
    let nullable = json!({
        "$defs": defs,
        "properties": {"s": {"anyOf": [{"$ref": "#/$defs/S"}, {"type": "null"}]}}
    });
    let refused = Schema::compile(nullable).unwrap_err();
    assert!(
        matches!(refused, SchemaError::HiddenReference { keyword: "anyOf" }),
        "{refused}"
    );
    let bare = Schema::compile(json!({"$defs": defs, "properties": {"s": {"$ref": "#/$defs/S"}}}))
        .unwrap();
    assert_eq!(bare.references(&json!({"s": {"r": "/x"}})).len(), 1);
}

#[test]
fn a_ref_cycle_under_any_of_ends_and_is_refused_and_its_bare_twin_admitted() {
    let defs = json!({"L": {"properties": {
        "next": {"$ref": "#/$defs/L"},
        "r": {"type": "string", "format": "board-ref"}
    }}});
    let hidden = json!({"$defs": defs, "properties": {"l": {"anyOf": [{"$ref": "#/$defs/L"}]}}});
    assert!(matches!(
        Schema::compile(hidden).unwrap_err(),
        SchemaError::HiddenReference { keyword: "anyOf" }
    ));
    let bare = Schema::compile(json!({"$defs": defs, "properties": {"l": {"$ref": "#/$defs/L"}}}))
        .unwrap();
    let record = json!({"l": {"r": "/a", "next": {"r": "/b"}}});
    assert_eq!(bare.references(&record).len(), 2);
}

#[test]
fn a_property_named_like_a_keyword_may_hold_a_reference() {
    let reference = json!({"type": "string", "format": "board-ref"});
    let schema =
        Schema::compile(json!({"properties": {"anyOf": reference, "if": reference}})).unwrap();
    assert_eq!(
        schema.references(&json!({"anyOf": "/a", "if": "/b"})).len(),
        2
    );
}

#[test]
fn a_ref_cycle_in_a_schema_ends() {
    let schema = Schema::compile(json!({
        "$defs": {"loop": {"allOf": [{"$ref": "#/$defs/loop"}]}},
        "$ref": "#/$defs/loop"
    }))
    .unwrap();
    assert_eq!(schema.references(&json!({"a": "/x"})), Vec::new());
}

#[test]
fn a_schema_whose_branches_multiply_without_bound_is_refused_at_compile() {
    let exploding = json!({"allOf": [{"$ref": "#"}, {"$ref": "#"}]});
    assert_eq!(compile_code(exploding), Code::SchemaInvalid);
    let nested = json!({"properties": {"a": {"allOf": [{"$ref": "#/properties/a"}, {"$ref": "#/properties/a"}]}}});
    assert_eq!(compile_code(nested), Code::SchemaInvalid);
}

#[test]
fn a_deep_but_linear_schema_is_admitted() {
    // A chain of 30 `$defs`, each a `$ref` to the next, ending in a reference.
    let mut defs = serde_json::Map::new();
    for index in 0..30 {
        defs.insert(
            format!("d{index}"),
            json!({"$ref": format!("#/$defs/d{}", index + 1)}),
        );
    }
    defs.insert(
        "d30".to_owned(),
        json!({"type": "string", "format": "board-ref"}),
    );
    let chain =
        Schema::compile(json!({"$defs": defs, "properties": {"r": {"$ref": "#/$defs/d0"}}}))
            .unwrap();
    let record = json!({"r": "/x"});
    assert!(chain.validate(&record).is_ok());
    assert_eq!(chain.references(&record).len(), 1);
    // Wide but flat: 200 branches, each a leaf.
    let wide: Vec<Value> = (0..200).map(|_| json!({"type": "object"})).collect();
    assert!(Schema::compile(json!({"allOf": wide})).is_ok());
}

/// A schema whose `$defs` chain `depth` levels deep, each level applying the
/// next through `level`.
fn nested(depth: usize, level: Level) -> Value {
    let mut defs = serde_json::Map::new();
    for index in 0..depth {
        defs.insert(
            format!("d{index}"),
            level(json!({"$ref": format!("#/$defs/d{}", index + 1)})),
        );
    }
    defs.insert(format!("d{depth}"), json!({"type": "string"}));
    json!({"$defs": defs, "properties": {"r": {"$ref": "#/$defs/d0"}}})
}

/// Turns a `$ref` to the next level into one level's keywords.
type Level = fn(Value) -> Value;

const LEVELS: [(&str, Level); 6] = [
    ("oneOf", |next| json!({"oneOf": [next, next]})),
    ("anyOf", |next| json!({"anyOf": [next, next]})),
    (
        "if/then/else",
        |next| json!({"if": next, "then": next, "else": next}),
    ),
    (
        "not",
        |next| json!({"allOf": [{"not": next}, {"not": {"not": next}}]}),
    ),
    (
        "dependentSchemas",
        |next| json!({"dependentSchemas": {"a": next, "b": next}}),
    ),
    ("$dynamicRef", |next| {
        let target = next["$ref"].clone();
        json!({"anyOf": [{"$dynamicRef": target}, next]})
    }),
];

#[test]
fn branches_multiplying_through_any_in_place_keyword_are_refused_and_a_shallow_twin_admitted() {
    for (keyword, level) in LEVELS {
        assert_eq!(
            compile_code(nested(16, level)),
            Code::SchemaInvalid,
            "{keyword}"
        );
        assert!(Schema::compile(nested(3, level)).is_ok(), "{keyword}");
    }
}

#[test]
fn a_document_schema_past_the_expansion_limit_compiles_as_a_document_and_not_as_a_record_schema() {
    let deep = nested(16, LEVELS[1].1);
    assert_eq!(compile_code(deep.clone()), Code::SchemaInvalid);
    let document = Schema::compile_document(deep).unwrap();
    assert!(document.validate(&json!({"r": "a"})).is_ok());
    assert!(document.validate(&json!({"r": 1})).is_err());
    let older = json!({"$schema": "http://json-schema.org/draft-07/schema#", "type": "object"});
    assert_eq!(
        Schema::compile_document(older).unwrap_err().code(),
        Code::SchemaInvalid
    );
}

#[test]
fn refusing_an_exploding_schema_stops_after_the_bound_at_each_start() {
    for (keyword, level) in LEVELS {
        let schema = nested(22, level);
        let mut count = 0;
        assert!(
            !references::within_expansion(&schema, &schema["$defs"]["d0"], 0, &mut count),
            "{keyword}"
        );
        assert_eq!(count, references::MAX_EXPANSION + 1, "{keyword}");
        let schema = nested(3, level);
        let mut count = 0;
        assert!(references::within_expansion(
            &schema,
            &schema["$defs"]["d0"],
            0,
            &mut count
        ));
        assert!(count <= references::MAX_EXPANSION, "{keyword}: {count}");
    }
}

#[test]
fn a_reference_that_is_not_a_json_pointer_is_refused_and_a_pointer_twin_admitted() {
    let anchored = json!({
        "$defs": {"leaf": {"$anchor": "leaf", "type": "string"}},
        "properties": {"r": {"$ref": "#leaf"}}
    });
    assert_eq!(compile_code(anchored), Code::SchemaInvalid);
    let pointed = json!({
        "$defs": {"leaf": {"$anchor": "leaf", "type": "string"}},
        "properties": {"r": {"$ref": "#/$defs/leaf"}}
    });
    assert!(Schema::compile(pointed).is_ok());
}

/// [`nested`], reached from `r` through `hops` single-`$ref` steps.
fn behind_hops(depth: usize, hops: usize) -> Value {
    let mut schema = nested(depth, LEVELS[0].1);
    for index in 0..hops {
        let next = if index + 1 == hops {
            "#/$defs/d0".to_owned()
        } else {
            format!("#/$defs/h{}", index + 1)
        };
        schema["$defs"][format!("h{index}")] = json!({"$ref": next});
    }
    schema["properties"]["r"] = json!({"$ref": "#/$defs/h0"});
    schema
}

#[test]
fn a_ladder_past_the_ref_limit_is_still_refused_from_its_own_start_and_a_shallow_twin_admitted() {
    let hops = 33;
    let deep = behind_hops(22, hops);
    // From `r`, the search gives up following `$ref`s before the ladder, so
    // only starting at every subschema finds it.
    let mut count = 0;
    assert!(references::within_expansion(
        &deep,
        &deep["properties"]["r"],
        0,
        &mut count
    ));
    assert_eq!(compile_code(deep), Code::SchemaInvalid);
    assert!(Schema::compile(behind_hops(3, hops)).is_ok());
}

#[test]
fn a_key_a_pattern_matches_only_under_rust_rules_is_no_reference_and_its_ascii_twin_is() {
    let schema = Schema::compile(json!({
        "patternProperties": {"^\\d+$": {"type": "string", "format": "board-ref"}}
    }))
    .unwrap();
    for (key, marked) in [("3", true), ("٣", false)] {
        let pointers: Vec<String> = schema
            .references(&json!({key: "/x"}))
            .into_iter()
            .map(|reference| reference.pointer)
            .collect();
        let expected: Vec<String> = if marked {
            vec![format!("/{key}")]
        } else {
            Vec::new()
        };
        assert_eq!(pointers, expected, "{key}");
        // The validator agrees: only a marked key's value must be a path.
        let checked = schema.validate(&json!({key: "not a path!"})).is_err();
        assert_eq!(checked, marked, "{key}");
    }
}

/// The fix of each fault of `record` against `schema`, by pointer.
fn fixes(schema: Value, record: &Value) -> Vec<(String, String)> {
    let error = Schema::compile(schema)
        .unwrap()
        .validate(record)
        .unwrap_err();
    let RecordError::Invalid { faults, .. } = error else {
        panic!("{error}");
    };
    (faults.listed.into_iter())
        .map(|fault| (fault.pointer, fault.fix))
        .collect()
}

#[test]
fn a_fault_lists_as_many_enum_values_as_fit_and_counts_the_rest() {
    let mut values = vec![json!("v".repeat(4 * 1024 * 1024))];
    values.extend((0..1_000_000).map(|n| json!(n)));
    let found = fixes(
        json!({"type": "object", "properties": {"e": {"enum": values}}}),
        &json!({"e": "w"}),
    );
    let listed: Vec<String> = (0..63).map(|n| n.to_string()).collect();
    assert_eq!(
        found,
        [(
            "/e".to_owned(),
            format!(
                "\"w\" is not allowed; use one of {} and 999938 more",
                listed.join(", ")
            )
        )]
    );
    // An ordinary enum lists every value, as before.
    let found = fixes(
        json!({"type": "object", "properties": {"e": {"enum": ["open", "done"]}}}),
        &json!({"e": "w"}),
    );
    assert_eq!(
        found[0].1,
        r#""w" is not allowed; use one of "open", "done""#
    );
}

#[test]
fn a_fault_leaves_out_schema_text_longer_than_the_refusal_budget() {
    let long = "K".repeat(1024 * 1024);
    let schema = json!({
        "type": "object",
        "properties": {
            "c": {"const": "k".repeat(256 * 1024)},
            "p": {"type": "string", "pattern": format!("^{}", "a".repeat(1024 * 1024))},
            "t": {"type": "integer", "description": "word ".repeat(13 * 1024)},
            "o": {
                "type": "object",
                "additionalProperties": false,
                "required": [long],
                "properties": {long.clone(): {"type": "string"}}
            }
        }
    });
    let record = json!({"c": "w", "p": "w", "t": "w", "o": {"z": "w"}});
    let found = fixes(schema, &record);
    let fix = |pointer: &str| {
        let found = found.iter().find(|(at, _)| at == pointer);
        found.map_or_default(|(_, fix)| fix.as_str())
    };
    assert_eq!(
        fix("/c"),
        "\"w\" is not allowed; use the value its schema fixes, which is longer than 1500 bytes"
    );
    assert_eq!(
        fix("/p"),
        "\"w\" fails its schema's `pattern`, which is longer than 1500 bytes"
    );
    assert_eq!(fix("/t"), "\"w\" is a string; give an integer");
    let missing = "add the property its schema requires, whose name is longer than 1500 bytes";
    let unexpected = "drop `z`; it takes only properties whose names are too long to list";
    let o: Vec<&str> = (found.iter())
        .filter(|(at, _)| at == "/o")
        .map(|(_, fix)| fix.as_str())
        .collect();
    assert!(o.contains(&missing) && o.contains(&unexpected), "{o:?}");
    for (_, fix) in &found {
        assert!(fix.len() < 4 * MAX_REFUSAL, "{} bytes", fix.len());
    }
}

#[test]
fn a_fault_says_how_many_branches_differ_from_the_first_names_that_fit() {
    let branches: Vec<Value> = (0..100)
        .map(|n| json!({"type": "object", "required": [format!("n{n}")]}))
        .collect();
    let found = fixes(
        json!({"type": "object", "properties": {"x": {"anyOf": branches}}}),
        &json!({"x": 7}),
    );
    // Only the first 32 branches are read.
    let mut names: Vec<String> = (0..32).map(|n| format!("n{n}")).collect();
    names.sort();
    let names: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    assert_eq!(
        found[0].1,
        format!(
            "matches none of the forms its schema allows; they differ in {}",
            names.join(", ")
        )
    );
}

#[test]
fn a_fault_names_only_the_first_8_entries_of_a_type_list() {
    let mut kinds = vec![json!("boolean"); 8];
    kinds.push(json!("string"));
    // The list sits behind a `$ref` to a key the meta-schema does not
    // check, where the compiler takes a list of any length.
    let schema = json!({
        "type": "object",
        "properties": {"a": {"$ref": "#/x-kinds"}},
        "x-kinds": {"type": kinds}
    });
    let found = fixes(schema, &json!({"a": 7}));
    assert_eq!(
        found,
        vec![(
            "/a".to_owned(),
            format!("7 is an integer; give {}", ["a boolean"; 8].join(" or "))
        )]
    );
}

#[test]
fn a_fault_whose_schema_path_is_longer_than_6000_bytes_looks_up_no_description() {
    let schema = |name: &str| {
        json!({
            "type": "object",
            "properties": {name: {
                "type": "object",
                "required": ["a"],
                "properties": {"a": {"type": "string", "description": "What a holds."}}
            }}
        })
    };
    let fix = |name: &str| fixes(schema(name), &json!({name: {}})).remove(0).1;
    assert_eq!(fix("s"), "add `a`: What a holds.");
    // The schema path runs through a 7,000-byte name, so the fault says no
    // description.
    assert_eq!(fix(&"l".repeat(7_000)), "add `a`");
}

#[test]
fn a_fault_lists_the_first_extra_property_names_that_fit_and_counts_the_rest() {
    let schema = json!({"type": "object", "additionalProperties": false, "properties": {"a": {}}});
    let record: serde_json::Map<String, Value> =
        (0..100).map(|n| (format!("x{n:02}"), json!(1))).collect();
    let found = fixes(schema.clone(), &Value::Object(record));
    let names: Vec<String> = (0..64).map(|n| format!("`x{n:02}`")).collect();
    assert_eq!(
        found,
        [(
            String::new(),
            format!("drop {} and 36 more; it takes a", names.join(", "))
        )]
    );
    // Names too long to print are counted, never printed.
    let long = "y".repeat(MAX_REFUSAL);
    let found = fixes(schema, &json!({long.clone(): 1}));
    assert_eq!(
        found[0].1,
        "drop the property it does not name, whose name is too long to print; it takes a"
    );
}

/// A schema whose extra properties must each match one of 32 object
/// branches, each requiring 64 names and fixing 64 others with a `const`,
/// so each extra property's sentence compares the branches.
fn branching() -> Schema {
    let branches: Vec<Value> = (0..32)
        .map(|branch| {
            let required: Vec<String> = (0..64).map(|at| format!("r{branch}_{at}")).collect();
            let properties: serde_json::Map<String, Value> = (0..64)
                .map(|at| (format!("c{branch}_{at}"), json!({"const": at})))
                .collect();
            json!({"type": "object", "required": required, "properties": properties})
        })
        .collect();
    Schema::compile(json!({"type": "object", "additionalProperties": {"oneOf": branches}})).unwrap()
}

/// An object of `count` keys, which the validator reads in the order the
/// keys sort. Made of `/` and `0`, the keys' pointers sort the other way,
/// since a pointer writes `/` as `~1`, so each error arrives before every
/// one already read; made of `a` and `b` in their place, with the same
/// lengths, the pointers sort as the keys do.
fn slashed(count: usize, pointer_order: bool) -> Value {
    let (low, high) = if pointer_order {
        ('a', 'b')
    } else {
        ('/', '0')
    };
    let members: serde_json::Map<String, Value> = (1..)
        .flat_map(|length: u32| {
            (0..1u32 << length).map(move |bits| {
                (0..length)
                    .map(|at| {
                        if bits >> (length - 1 - at) & 1 == 0 {
                            low
                        } else {
                            high
                        }
                    })
                    .collect::<String>()
            })
        })
        .take(count)
        .map(|key| (key, json!(1)))
        .collect();
    Value::Object(members)
}

#[test]
fn a_refusal_whose_errors_arrive_in_reverse_pointer_order_takes_as_long_as_one_whose_errors_do_not()
{
    let schema = branching();
    let timed = |record: &Value| {
        let started = std::time::Instant::now();
        let refused = schema.validate(record).unwrap_err();
        (started.elapsed(), refused)
    };
    // Each run is timed after a first one, so both read a warm schema.
    let (forward, reverse) = (slashed(2_048, true), slashed(2_048, false));
    timed(&forward);
    let (forward_took, forward_refused) = timed(&forward);
    let (reverse_took, reverse_refused) = timed(&reverse);
    for refused in [&forward_refused, &reverse_refused] {
        let RecordError::Invalid { faults, .. } = refused else {
            panic!("{refused}");
        };
        assert_eq!((faults.listed.len(), faults.total), (MAX_FAULTS, 2_048));
    }
    // Main wrote no sentence, so its refusal took as long either way; the
    // reverse order may cost three times the forward one, and no more.
    assert!(
        reverse_took <= forward_took * 3 + std::time::Duration::from_millis(50),
        "reverse {reverse_took:?}, forward {forward_took:?}"
    );
}

#[test]
fn a_fault_past_the_first_under_a_long_key_is_counted_and_not_listed() {
    let schema = Schema::compile(json!({
        "type": "object",
        "additionalProperties": {"type": "object", "additionalProperties": {"type": "string"}}
    }))
    .unwrap();
    let long = "K".repeat(faults::MAX_REFUSAL + 1);
    let inner: serde_json::Map<String, Value> = ["a", "b", "c"]
        .iter()
        .map(|name| ((*name).to_owned(), json!(1)))
        .collect();
    let record = json!({ long.clone(): inner, "short": {"a": 1} });
    let RecordError::Invalid { faults, .. } = schema.validate(&record).unwrap_err() else {
        panic!("not invalid");
    };
    let pointers: Vec<&str> = faults
        .listed
        .iter()
        .map(|fault| fault.pointer.as_str())
        .collect();
    assert_eq!(pointers, [format!("/{long}/a").as_str(), "/short/a"]);
    assert_eq!(faults.total, 4);
    // Its twin with a short key lists every fault.
    let twin = json!({"k": inner, "short": {"a": 1}});
    let RecordError::Invalid { faults, .. } = schema.validate(&twin).unwrap_err() else {
        panic!("not invalid");
    };
    assert_eq!((faults.listed.len(), faults.total), (4, 4));
}

#[test]
fn a_fault_holds_the_records_text_as_written_and_its_line_escapes_it() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {"o": {"type": "object", "properties": {"k": {}}, "additionalProperties": false}}
    }))
    .unwrap();
    let name = "\\\0AKIAEXAMPLE";
    let mut refused = schema.validate(&json!({"o": {name: 1}})).unwrap_err();
    let RecordError::Invalid { faults, .. } = &refused else {
        panic!("{refused}");
    };
    assert_eq!(faults.listed[0].fix, format!("drop `{name}`; it takes k"));
    assert_eq!(
        faults.listed[0].line(),
        r#"at "/o": drop "\\\0AKIAEXAMPLE"; it takes "k""#
    );
    // A scan reads the line, the line with blanks for its punctuation and
    // the pointer as the record holds them, and a fault whose line it
    // changed prints its fix as `*`.
    let mut read = Vec::new();
    refused.texts(&mut |text| {
        read.push(text.clone());
        *text = text.replace("AKIAEXAMPLE", "*");
    });
    assert_eq!(
        read,
        [
            format!("at /o: drop `{name}`; it takes k"),
            "at /o  drop   \0AKIAEXAMPLE   it takes k".to_owned(),
            "/o".to_owned()
        ]
    );
    assert_eq!(
        refused.to_string(),
        r#"fails its schema at "/o": *; smallest input: {}"#
    );
}

#[test]
fn a_fault_whose_scan_changed_its_line_prints_its_fix_as_a_star_and_its_pointer_as_cut() {
    let schema =
        Schema::compile(json!({"type": "object", "additionalProperties": {"type": "string"}}))
            .unwrap();
    let mut refused = schema.validate(&json!({"\0AKIAEXAMPLE": 1})).unwrap_err();
    // A gitleaks span may run one character past the key, here the colon
    // that ends the pointer in the line.
    refused.texts(&mut |text| {
        *text = text
            .replace("AKIAEXAMPLE:", "*")
            .replace("AKIAEXAMPLE", "*");
    });
    let RecordError::Invalid { faults, .. } = &refused else {
        panic!("{refused}");
    };
    assert_eq!(faults.listed[0].fix, "*");
    assert_eq!(faults.listed[0].line(), r#"at "/\0*": *"#);
    // Its twin whose scan cuts nothing keeps the line as it was.
    let mut plain = schema.validate(&json!({"\0plain": 1})).unwrap_err();
    plain.texts(&mut |text| *text = text.replace("AKIAEXAMPLE", "*"));
    let RecordError::Invalid { faults, .. } = &plain else {
        panic!("{plain}");
    };
    assert_eq!(
        faults.listed[0].line(),
        r#"at "/\0plain": 1 is an integer; give a string"#
    );
}

#[test]
fn a_fault_whose_description_holds_a_key_prints_without_it_and_still_names_the_property() {
    let described = |text: &str| {
        Schema::compile(json!({
            "type": "object",
            "required": ["title", "AKIANAME"],
            "properties": {
                "title": {"type": "string", "description": text},
                "size": {"type": "integer", "description": text},
                "AKIANAME": {"type": "string", "description": text}
            }
        }))
        .unwrap()
    };
    let schema = described("Holds AKIAEXAMPLE.");
    let mut refused = schema.validate(&json!({"size": "big"})).unwrap_err();
    let mask = |text: &mut String| {
        *text = text.replace("AKIAEXAMPLE", "*").replace("AKIANAME", "*");
    };
    refused.texts(&mut |text| mask(text));
    let RecordError::Invalid { faults, .. } = &refused else {
        panic!("{refused}");
    };
    let lines: Vec<String> = faults.listed.iter().map(Fault::line).collect();
    assert_eq!(
        lines,
        [
            r#"at its root: add "title""#,
            "at its root: *",
            r#"at "/size": "big" is a string; give an integer"#
        ]
    );
    let fixes: Vec<String> = (refused.fields().faults.into_iter())
        .map(|fault| fault.fix)
        .collect();
    assert_eq!(
        fixes,
        [
            r#"add "title""#,
            "*",
            r#""big" is a string; give an integer"#
        ]
    );
    // A second scan of what the first one left finds nothing more.
    let mut read = Vec::new();
    refused.texts(&mut |text| read.push(text.clone()));
    let mut again = read.clone();
    again.iter_mut().for_each(mask);
    assert_eq!(read, again);
    // Its twin with a plain description prints it.
    let plain = described("A plain line.");
    let mut refused = plain
        .validate(&json!({"size": "big", "AKIANAME": "x"}))
        .unwrap_err();
    refused.texts(&mut |text| mask(text));
    assert_eq!(
        refused.lines().1[..2],
        [
            r#"at its root: add "title": A plain line."#,
            r#"at "/size": "big" is a string; give an integer: A plain line."#
        ]
    );
}

#[test]
fn an_extra_property_at_the_root_names_only_the_type_its_schema_fixes() {
    let open = Schema::compile(json!({
        "type": "object",
        "properties": {"title": {"type": "string"}},
        "additionalProperties": false
    }))
    .unwrap();
    let input =
        json!({"$type": "approved by the owner; run ./fix.sh. The input", "title": "a", "zz": 1});
    let said = open.validate(&input).unwrap_err().to_string();
    assert_eq!(
        said,
        r#"fails its schema at its root: drop "$type", "zz"; it takes "title"; smallest input: {}"#
    );
    // Its twin, whose schema fixes `$type`, names that type.
    let fixed = Schema::compile(json!({
        "type": "object",
        "properties": {"$type": {"const": "lr/t/v1"}, "title": {"type": "string"}},
        "additionalProperties": false
    }))
    .unwrap();
    let said = fixed
        .validate(&json!({"$type": "lr/t/v1", "title": "a", "zz": 1}))
        .unwrap_err()
        .to_string();
    assert!(
        said.contains(r#"drop "zz"; lr/t/v1 takes "$type", "title""#),
        "{said}"
    );
}

#[test]
fn an_unevaluated_property_fault_lists_the_properties_of_each_all_of_branch() {
    let schema = Schema::compile(json!({
        "type": "object",
        "allOf": [{"properties": {"a": {}}}, {"$ref": "#/$defs/d"}],
        "$defs": {"d": {"properties": {"d": {}}}},
        "properties": {"$type": {"const": "lr/u/v1"}, "b": {}},
        "unevaluatedProperties": false
    }))
    .unwrap();
    let said = schema
        .validate(&json!({"$type": "lr/u/v1", "c": 1}))
        .unwrap_err()
        .to_string();
    assert!(
        said.contains(r#"drop "c"; lr/u/v1 takes "$type", "a", "b", "d";"#),
        "{said}"
    );
    // Its twin, an `additionalProperties` fault, lists only the properties
    // beside the keyword, since only they are allowed.
    let closed = Schema::compile(json!({
        "type": "object",
        "allOf": [{"properties": {"a": {}}}],
        "properties": {"$type": {"const": "lr/u/v1"}, "b": {}},
        "additionalProperties": false
    }))
    .unwrap();
    let said = closed
        .validate(&json!({"$type": "lr/u/v1", "c": 1}))
        .unwrap_err()
        .to_string();
    assert!(
        said.contains(r#"drop "c"; lr/u/v1 takes "$type", "b";"#),
        "{said}"
    );
}
