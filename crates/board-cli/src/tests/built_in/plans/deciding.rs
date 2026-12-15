//! `plans.decide` records a decision from its flags at the board's own
//! `/decisions/`.

use super::*;

const DECIDING: [&str; 4] = ["--decision", "Ship it.", "--why", "It is ready."];

fn stored(board: &Fixture, path: &str) -> Value {
    serde_json::from_str(&board.read(&format!("{}.json", &path[1..]))).unwrap()
}

#[test]
fn decide_records_every_flag_and_fills_in_its_type_and_time() {
    let board = board();
    board
        .write("projects/a.md", "# A\n")
        .write("questions/q.json", &open(&json!({})));
    let flags = [
        &DECIDING[..],
        &[
            "--session",
            "local_0a1b",
            "--person",
            "pat",
            "--program",
            "claude-code",
            "--refs",
            "/projects/a",
            "--refs",
            "/questions/q#check",
            "--decides",
            "/questions/q",
            "--urls",
            "https://example.com/pull/1",
            "--alternatives",
            "Wait.",
            "--alternatives",
            "Drop it.",
            "--review",
        ],
    ]
    .concat();
    let output = board.call("plans.decide", &flags);
    let path = output["path"].as_str().unwrap();
    assert!(path.starts_with("/decisions/"), "{output}");
    assert_eq!(
        output,
        json!({"path": path, "line": format!("Recorded {path}.")})
    );
    let mut record = stored(&board, path);
    let decided = record.as_object_mut().unwrap().remove("decided").unwrap();
    assert!(board_model::moment(decided.as_str().unwrap()).is_some());
    assert_eq!(
        record,
        json!({
            "$type": "plans/decision/v1",
            "decision": "Ship it.",
            "why": "It is ready.",
            "by": {"session": "local_0a1b", "person": "pat", "program": "claude-code"},
            "refs": ["/projects/a.md", "/questions/q#check"],
            "decides": "/questions/q",
            "urls": ["https://example.com/pull/1"],
            "alternatives": ["Wait.", "Drop it."],
            "review": "wanted",
        })
    );
    assert_eq!(board.checked(path), codes(&[(path, None)]));
}

#[test]
fn a_repeat_of_the_same_call_writes_a_second_decision() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [&DECIDING[..], &["--person", "pat", "--refs", "/projects/a"]].concat();
    let first = board.call("plans.decide", &flags);
    let second = board.call("plans.decide", &flags);
    assert_ne!(first["path"], second["path"]);
    assert_eq!(board.checked("/decisions/").len(), 2);
}

#[test]
fn decide_reads_its_input_on_stdin_and_refuses_one_with_no_session_person_or_agent() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let mut input = json!({"decision": "Ship it.", "why": "It is ready.",
        "refs": ["/projects/a"], "program": "codex"});
    let refused = board.run_with(&["--json", "plans", "decide"], &input.to_string());
    let refusal = json(&refused);
    assert_eq!(refusal["code"], "plans::decide::no_author", "{refusal}");
    assert!(
        (refusal["recovery"].to_string()).contains("--program claude-code --agent"),
        "{refusal}"
    );
    assert!(!board.board.workdir().join("decisions").exists());
    input["person"] = json!("pat");
    let written = board.run_with(&["--json", "plans", "decide"], &input.to_string());
    assert_eq!(written.code, 0, "{}", text(&written.stdout));
}

#[test]
fn decide_names_an_agent_by_program_and_name_else_the_session_the_environment_names() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [
        &DECIDING[..],
        &["--refs", "/projects/a", "--program", "codex"],
    ]
    .concat();
    let named = [&flags[..], &["--agent", "release checker"]].concat();
    let decided = board.call("plans.decide", &named);
    assert_eq!(
        stored(&board, decided["path"].as_str().unwrap())["by"],
        json!({"program": "codex", "agent": "release checker"})
    );
    let arguments = [&["--json", "call", "plans.decide"][..], &flags].concat();
    let session = [("BOARD_SESSION", "local_5e55")];
    let written = board.run_inheriting(&arguments, "", &session);
    assert_eq!(written.code, 0, "{}", text(&written.stdout));
    let output = json(&written)["data"]["output"].clone();
    assert_eq!(
        stored(&board, output["path"].as_str().unwrap())["by"],
        json!({"session": "local_5e55", "program": "codex"})
    );
}

#[test]
fn decide_refuses_a_ref_that_names_nothing_or_no_ref_and_records_the_twin_whose_ref_resolves() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let with = |refs: &[&'static str]| [&DECIDING[..], &["--person", "pat"], refs].concat();
    let refused = board.refusal("plans.decide", &with(&["--refs", "/projects/gone"]));
    assert_eq!(refused["code"], "plans::board::refused", "{refused}");
    assert_eq!(refused["fields"]["code"], "board::path::not_found");
    let refused = board.refusal("plans.decide", &with(&[]));
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    assert!(!board.board.workdir().join("decisions").exists());
    board.call("plans.decide", &with(&["--refs", "/projects/a"]));
}
