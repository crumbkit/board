//! How a refusal is printed, from a hand-built value.

use board_model::{Code, Fields, Lined, Next, PluginCode, Refusal};
use serde_json::{Map, Value, json};

use board_cli::render::{self, Printer};

fn past() -> PluginCode {
    PluginCode::parse(&"tasks".parse().unwrap(), "tasks::due::past".to_owned()).unwrap()
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

fn refused(json: bool, refusal: &Refusal) -> board_cli::report::Output {
    render::refused(Printer::of(json, 1 << 20, &[]), refusal.clone())
}

/// A refusal given steps prints its first step as its recovery and each
/// other step as an alternative, each on a `help:` line of its own, and a
/// command as a call.
#[test]
fn a_refusal_given_steps_prints_the_first_as_its_recovery_and_the_rest_as_alternatives() {
    let refusal = Refusal::new(
        Code::CliUsage,
        "rm's path /tasks/ ends in /, which names a folder",
        &Fields::default(),
    )
    .with_steps(vec![
        Next::Hint("leave out the slash to remove a file".to_owned()),
        Next::Run(vec!["rm".to_owned(), "-r".to_owned(), "/tasks".to_owned()]),
        Next::Help(vec!["rm".to_owned()]),
    ]);
    let plain = refused(false, &refusal);
    assert_eq!(plain.code, 2);
    assert_eq!(
        text(&plain.stderr),
        "error: rm's path /tasks/ ends in /, which names a folder\n\
         \x20 help:  leave out the slash to remove a file\n\
         \x20 help:  run `board rm -r /tasks`\n\
         \x20 help:  run `board rm -h`\n\
         \x20 code:  board::cli::usage\n"
    );
    let document = refused(true, &refusal);
    assert_eq!(document.code, 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&document.stdout).unwrap(),
        json!({
            "schema": "board/failure/v1",
            "code": "board::cli::usage",
            "message": "rm's path /tasks/ ends in /, which names a folder",
            "recovery": {"kind": "hint", "text": "leave out the slash to remove a file"},
            "alternatives": [
                {"kind": "run", "call": "board rm -r /tasks"},
                {"kind": "run", "call": "board rm -h"},
            ],
        })
    );
}

/// A refusal with a hint and no steps prints the hint alone, as before.
#[test]
fn a_refusal_without_steps_prints_its_hint_as_its_one_recovery() {
    let refusal = Refusal::new(Code::CliUsage, "no", &Fields::default()).with_hint("say yes");
    let document = refused(true, &refusal);
    let failure = serde_json::from_slice::<Value>(&document.stdout).unwrap();
    assert_eq!(
        failure["recovery"],
        json!({"kind": "hint", "text": "say yes"})
    );
    assert!(failure.get("alternatives").is_none(), "{failure}");
}

#[test]
fn a_refusal_prints_its_code_message_hint_and_stderr_as_text_and_its_fields_as_json() {
    let refusal = Refusal {
        stderr: Some(b"Traceback: boom".as_slice().into()),
        ..Refusal::new(
            Code::PluginBadOutput,
            "plugin tasks gave a bad answer",
            &Fields {
                plugin: Some("tasks".parse().unwrap()),
                ..Fields::default()
            },
        )
    };
    let plain = refused(false, &refusal);
    assert_eq!(plain.code, 1);
    assert_eq!(plain.stdout, b"");
    assert_eq!(
        text(&plain.stderr),
        "error: plugin tasks gave a bad answer\n\
         \x20 help:  the plugin answered outside its contract; report it to the plugin's author\n\
         \x20 code:  board::plugin::bad_output\n\
         Traceback: boom\n"
    );
    let document = refused(true, &refusal);
    assert_eq!(document.code, 1);
    assert_eq!(document.stderr, b"");
    assert_eq!(
        serde_json::from_slice::<Value>(&document.stdout).unwrap(),
        json!({
            "schema": "board/failure/v1",
            "code": "board::plugin::bad_output",
            "message": "plugin tasks gave a bad answer",
            "fields": {"plugin": "tasks"},
            "recovery": {
                "kind": "hint",
                "text": "the plugin answered outside its contract; report it to the plugin's author",
            },
        })
    );
}

#[test]
fn a_plugins_refusal_says_it_has_no_hint_and_a_refused_command_line_exits_2() {
    let plugin = Refusal::plugin(past(), "the date is past".to_owned(), Map::new());
    let plain = refused(false, &plugin);
    assert_eq!(
        (text(&plain.stderr), plain.code),
        (
            "error: the date is past\n  help:  no next step: the plugin gave no hint\n  code:  tasks::due::past\n",
            1
        )
    );
    let usage = Refusal::new(Code::CliUsage, "no such command", &Fields::default());
    assert_eq!(refused(false, &usage).code, 2);
    assert_eq!(refused(true, &usage).code, 2);
}

#[test]
fn a_refusal_that_lists_refused_lines_prints_each_after_crumbkits_text() {
    let line = |line, message: &str| Lined::new(line, Code::PutInvalid, message, Fields::default());
    let batch = Refusal::new(
        Code::PutInvalid,
        "the batch is refused",
        &Fields {
            refusals: vec![line(2, "it has no $type"), line(4, "it is empty")],
            ..Fields::default()
        },
    );
    assert!(text(&refused(false, &batch).stderr).ends_with(
        "  line 2: board::put::invalid: it has no $type\n\
             \x20 line 4: board::put::invalid: it is empty\n"
    ));
    let single = Refusal::new(Code::PutInvalid, "it has no $type", &Fields::default());
    assert!(!text(&refused(false, &single).stderr).contains("line"));
}

#[test]
fn a_plugins_refusal_whose_fields_hold_refusals_prints_no_refused_lines() {
    let fields = Map::from_iter([(
        "refusals".to_owned(),
        json!([{"line": 1, "code": "tasks::due::past", "message": "past"}, {"line": null}]),
    )]);
    let plugin = Refusal {
        stderr: Some(b"a log line".as_slice().into()),
        ..Refusal::plugin(past(), "the date is past".to_owned(), fields)
    };
    assert_eq!(
        text(&refused(false, &plugin).stderr),
        "error: the date is past\n  help:  no next step: the plugin gave no hint\n\
         \x20 code:  tasks::due::past\na log line\n"
    );
}

#[test]
fn a_batch_refusal_prints_every_refused_line_in_order_as_text_and_as_json() {
    let line = |line, message: &str| Lined::new(line, Code::PutInvalid, message, Fields::default());
    let batch = Refusal::new(
        Code::PutInvalid,
        "the batch is refused",
        &Fields {
            refusals: vec![
                line(2, "it has no $type"),
                line(4, "it is empty"),
                line(7, "it is stale"),
            ],
            ..Fields::default()
        },
    );
    let plain = refused(false, &batch);
    assert_eq!(
        text(&plain.stderr),
        "error: the batch is refused\n\
         \x20 help:  fix each line listed, then send the whole batch again; nothing was written\n\
         \x20 code:  board::put::invalid\n\
         \x20 line 2: board::put::invalid: it has no $type\n\
         \x20 line 4: board::put::invalid: it is empty\n\
         \x20 line 7: board::put::invalid: it is stale\n"
    );
    let document: Value = serde_json::from_slice(&refused(true, &batch).stdout).unwrap();
    assert_eq!(
        document["fields"],
        json!({"refusals": [
            {"line": 2, "code": "board::put::invalid", "message": "it has no $type"},
            {"line": 4, "code": "board::put::invalid", "message": "it is empty"},
            {"line": 7, "code": "board::put::invalid", "message": "it is stale"},
        ]})
    );
}

mod listed;
mod smallest;
