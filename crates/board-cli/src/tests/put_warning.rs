//! What `board put` prints when it writes a record that fails its schema:
//! the code, the fault as a refusal states it, and the task it filed,
//! with no word that says the record was refused. A `--strict` put keeps
//! the refusal's wording.

use board_scenario::{Item, Scenario};
use serde_json::Value;

use super::{board_with, json, text};

/// The schema Board files warned writes' tasks with, as the tasks plugin
/// ships it.
const TASK_V3: &str = include_str!("../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// The warning the plan shows for `/notes/<name>` missing its title.
fn planned(name: &str) -> String {
    format!(
        "warning: board::record::invalid: the record for /notes/{name} fails its schema at its \
         root: \"title\" is a required property (task /tasks/board-record-invalid-demo-note-v1.md)\n"
    )
}

/// A board with a `demo/note/v1` schema that requires a title, and the task
/// schema.
fn noted() -> Scenario {
    let scenario = Scenario::board();
    scenario
        .write(
            ".board/types/demo/note/v1.schema.json",
            Item::File(r#"{"type": "object", "required": ["title"]}"#),
        )
        .write(
            ".board/types/tasks/task/v3.schema.json",
            Item::File(TASK_V3),
        )
        .identified();
    scenario
}

fn put(scenario: &Scenario, arguments: &[&str], stdin: &str) -> crate::report::Output {
    board_with(scenario.workdir(), None, arguments, stdin.as_bytes())
}

/// The lines of stderr that are warnings.
fn warnings(stderr: &[u8]) -> String {
    (text(stderr).lines())
        .filter(|line| line.starts_with("warning: "))
        .flat_map(|line| [line, "\n"])
        .collect()
}

fn task(scenario: &Scenario) -> String {
    std::fs::read_to_string(
        scenario
            .workdir()
            .join("tasks/board-record-invalid-demo-note-v1.md"),
    )
    .unwrap()
}

#[test]
fn a_single_put_and_a_batch_put_warn_in_the_plans_words_and_no_warning_says_refused() {
    let scenario = noted();
    let flour = r#"{"$type": "demo/note/v1", "titel": "Buy flour"}"#;
    let single = put(&scenario, &["put", "/notes/flour"], flour);
    assert_eq!(single.code, 0, "{}", text(&single.stderr));
    assert_eq!(warnings(&single.stderr), planned("flour"));
    let batch = "{\"path\": \"/notes/oats\", \"record\": {\"$type\": \"demo/note/v1\", \"title\": \"Buy oats\"}}\n\
         {\"path\": \"/notes/milk\", \"record\": {\"$type\": \"demo/note/v1\", \"titel\": \"Buy milk\"}}\n";
    let batched = put(&scenario, &["put", "--batch"], batch);
    assert_eq!(batched.code, 0, "{}", text(&batched.stderr));
    assert_eq!(warnings(&batched.stderr), planned("milk"));
    let rye = r#"{"$type": "demo/note/v1", "titel": "Buy rye"}"#;
    let reported = put(&scenario, &["--json", "put", "/notes/rye"], rye);
    let document = json(&reported);
    let listed: Vec<&Value> = (document["data"]["writes"].as_array().into_iter().flatten())
        .flat_map(|write| write["warnings"].as_array().into_iter().flatten())
        .collect();
    assert_eq!(listed.len(), 1, "{document}");
    let bare = put(&scenario, &["put", "/notes/bare"], r#"{"title": "t"}"#);
    assert_eq!(
        warnings(&bare.stderr),
        "warning: board::put::invalid: the record for /notes/bare: it has no $type \
         (task /tasks/board-put-invalid-untyped.md)\n"
    );
    let task = task(&scenario);
    for said in [
        text(&single.stderr),
        text(&batched.stderr),
        text(&bare.stderr),
        document.to_string(),
        (task.lines())
            .filter(|line| line.starts_with("- `"))
            .collect(),
    ] {
        assert!(!said.contains("refused"), "{said}");
    }
    assert!(
        task.contains(
            "- `/notes/flour`: the record for /notes/flour fails its schema at its root: \
             \"title\" is a required property"
        ),
        "{task}"
    );
}

#[test]
fn a_strict_put_keeps_the_refusals_words() {
    let scenario = noted();
    let flour = r#"{"$type": "demo/note/v1", "titel": "Buy flour"}"#;
    let refused = put(&scenario, &["put", "--strict", "/notes/flour"], flour);
    assert_eq!(refused.code, 1);
    assert!(
        text(&refused.stderr).starts_with(
            "error: the record for /notes/flour fails its schema at its root: \"title\" is a \
             required property\n"
        ),
        "{}",
        text(&refused.stderr)
    );
    let untyped = put(
        &scenario,
        &["put", "--strict", "/notes/bare"],
        r#"{"title": "t"}"#,
    );
    assert!(
        text(&untyped.stderr)
            .starts_with("error: the record for /notes/bare is refused: it has no $type\n"),
        "{}",
        text(&untyped.stderr)
    );
}
