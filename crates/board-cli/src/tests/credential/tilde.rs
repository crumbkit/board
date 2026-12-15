//! A key in a property name right after a `/` or a `~` prints in a JSON
//! pointer after `~1` or `~0`, where it follows a digit. A refusal that
//! lists that pointer in a later fault line, in `--json`'s message or in
//! `fields.faults[].pointer` shows no part of the key.

use serde_json::Value;

use super::{aws_key, json_holds_faults_and_no, lists_at, swept_board, swept_run};
use board_scenario::Item;

/// An object whose nine top-level names each hold an integer, which
/// [`super::named_schema`] refuses: in pointer order the second is
/// `b/<key>` and the eighth `h~<key>`, so their pointers are `/b~1<key>`
/// and `/h~0<key>`; and the part of each key no output may show.
fn tilded() -> (serde_json::Map<String, Value>, Vec<String>) {
    let (second, eighth) = (aws_key(), aws_key());
    let mut names = serde_json::Map::new();
    for name in ["a", "c", "d", "e", "f", "g", "i"] {
        names.insert(name.to_owned(), Value::from(1));
    }
    names.insert(format!("b/{second}"), Value::from(1));
    names.insert(format!("h~{eighth}"), Value::from(1));
    (names, vec![second[4..].to_owned(), eighth[4..].to_owned()])
}

/// Asserts that a refusal with `wanted` in its code printed `stdout` and
/// `stderr`, lists the fault at `/i` as one more or the faults up to it,
/// and holds no part of `hidden`.
fn shows_no_tilded_key(
    (code, stdout, stderr): (u8, String, String),
    wanted: &str,
    hidden: &[String],
    at: &str,
) {
    let shown = format!("{stdout}{stderr}");
    assert_eq!(code, 1, "{at}: {shown}");
    assert!(shown.contains(wanted), "{at}: {shown}");
    assert!(shown.contains("in 9 places"), "{at}: {shown}");
    assert!(lists_at(&shown, "/g"), "{at}: {shown}");
    for part in hidden {
        assert!(!shown.contains(part.as_str()), "{at}: {part}: {shown}");
        if stdout.trim_start().starts_with('{') && !wanted.ends_with("bad_output") {
            json_holds_faults_and_no(&stdout, part, at);
        }
    }
}

#[test]
fn a_key_after_a_slash_or_tilde_in_a_later_faults_pointer_is_masked_in_text_and_json() {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    let (names, hidden) = tilded();
    let mut record = names.clone();
    record.insert("$type".to_owned(), Value::from("lr/named/v1"));
    let record = Value::Object(record);
    let input = Value::Object(names).to_string();
    let batch = format!(
        "{}\n",
        serde_json::json!({"path": "/n/b", "record": record})
    );
    data.write("plugins/printed/output.json", Item::File(&input));
    let record = record.to_string();
    let run = |arguments: &[&str], stdin: &str| swept_run(&scenario, &plugins, arguments, stdin);
    for json in [false, true] {
        let ran = |arguments: &[&str], stdin: &str| {
            let mut all: Vec<&str> = if json { vec!["--json"] } else { Vec::new() };
            all.extend(arguments);
            run(&all, stdin)
        };
        let at = |what: &str| format!("{what}, json {json}");
        let go = |name| {
            [
                "plugin",
                "run",
                "--name",
                name,
                "--capability",
                "go",
                "--input",
                &input,
            ]
        };
        let invalid = "board::record::invalid";
        let put = ran(&["put", "--strict", "/n/a"], &record);
        shows_no_tilded_key(put, invalid, &hidden, &at("put --strict"));
        let batched = ran(&["put", "--strict", "--batch"], &batch);
        shows_no_tilded_key(batched, invalid, &hidden, &at("put --batch"));
        let input_run = ran(&go("named"), "");
        let bad_input = "board::plugin::bad_input";
        shows_no_tilded_key(input_run, bad_input, &hidden, &at("plugin run, its input"));
        let bad_output = "board::plugin::bad_output";
        let echoed = ran(&go("echoed"), "");
        shows_no_tilded_key(echoed, bad_output, &hidden, &at("plugin run, its output"));
        let printed = ran(&["call", "printed.go"], "{}");
        shows_no_tilded_key(printed, bad_output, &hidden, &at("call printed.go"));
    }
    // Its twin with plain names prints each pointer's escapes.
    let plain = serde_json::json!({"$type": "lr/named/v1", "b/plain": 1, "h~plain": 1, "a": 1});
    let (_, stdout, stderr) = run(&["put", "--strict", "/n/a"], &plain.to_string());
    let shown = format!("{stdout}{stderr}");
    assert!(lists_at(&shown, "/b~1plain"), "{shown}");
    assert!(lists_at(&shown, "/h~0plain"), "{shown}");
}
