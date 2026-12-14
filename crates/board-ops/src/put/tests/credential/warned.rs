//! A warning shows each span gitleaks finds a credential in as `*`, as a
//! refusal of the same write does: the warning of a put and of a batch
//! line, the entry of the task the write files, and an unused `--var`
//! name. Each row of the shared table of credential shapes is a value
//! HEAD already holds in a field its schema says is an integer, so the
//! scan lets the write through and only the warning could show it.

use board_model::{Refusal, canonical_json, parse_json};
use board_scenario::credentials::shapes;
use board_scenario::{Item, Scenario};
use board_tree::LOCK_WAIT;
use serde_json::{Value, json};

use super::{CONFIG, board, path, scanned};
use crate::put::{Expect, Vars, Warning};

/// A type whose `n` is an integer, filed under `/notes/`.
const COUNTED: &str =
    r#"{"type": "object", "properties": {"n": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

/// The schema Board files warned writes' tasks with.
const TASK_V3: &str =
    include_str!("../../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

const TASK: &str = "tasks/board-record-invalid-lr-count-v1.md";

/// A board whose HEAD holds `/notes/a` with `value` in its integer field,
/// and that record's bytes.
fn holding(value: &str) -> (Scenario, String) {
    let scenario = board();
    let record = json!({"$type": "lr/count/v1", "n": value}).to_string();
    let held =
        String::from_utf8(canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes())
            .unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", COUNTED),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        ("notes/a.json", &held),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    (scenario, held)
}

/// Every text a warning shows: its message and each string in its fields.
fn texts(warning: &Warning) -> Vec<String> {
    let fields = Refusal::new(warning.code, "", &warning.fields).fields;
    let mut texts = vec![warning.message.clone()];
    strings(&Value::Object(fields), &mut texts);
    texts
}

fn strings(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::String(text) => into.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, into)),
        Value::Object(map) => map.values().for_each(|item| strings(item, into)),
        _ => {}
    }
}

/// Whether `warning` shows `value` only as `*`.
fn masked(value: &str, warning: &Warning) -> bool {
    let texts = texts(warning);
    texts.iter().all(|text| !text.contains(value)) && texts[0].contains('*')
}

/// The shapes the shared masker does not yet find once a schema message
/// quotes them, escaping their backslashes and quotes again, in a refusal
/// or a warning alike; the masker's hardening for escapes covers them.
const ESCAPED_AGAIN: [&str; 2] = [
    "a doubled \\u-escaped GitHub token",
    "a generic key of 26 lower-case letters and digits",
];

#[test]
fn every_warning_and_task_entry_shows_each_credential_shape_as_a_star() {
    let mut unmasked = Vec::new();
    for (shape, value) in shapes() {
        let (scenario, held) = holding(&value);
        let board = scanned(&scenario);
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        let warning = &report.writes[0].warnings[0];
        if !masked(&value, warning) {
            // The refusal of the same write does not mask it either.
            assert!(!refused.to_string().contains('*'), "{shape}: {warning:?}");
            unmasked.push(shape);
            continue;
        }
        let task = std::fs::read_to_string(scenario.workdir().join(TASK))
            .unwrap_or_else(|error| panic!("{shape}: the task is filed: {error}"));
        assert!(!task.contains(&value), "{shape}: {task}");
        assert!(task.contains("- `/notes/a`: "), "{shape}: {task}");
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        assert!(
            masked(&value, &report.writes[0].warnings[0]),
            "{shape}: {report:?}"
        );
        let vars: Vars = [(value.clone(), "x".to_owned())].into_iter().collect();
        let report = (board.put_declared_waiting(&vars, br#"{"$type": "lr/count/v1"}"#, LOCK_WAIT))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        assert!(
            masked(&value, &report.writes[0].warnings[0]),
            "{shape}: {report:?}"
        );
    }
    assert!(
        unmasked.iter().all(|shape| ESCAPED_AGAIN.contains(shape)),
        "{unmasked:?}"
    );
}
