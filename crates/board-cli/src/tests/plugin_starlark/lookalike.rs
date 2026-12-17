//! A record key that holds newlines, in a value that fails its schema,
//! prints in its fault's pointer quoted and escaped, as Board 0.2.0 printed
//! it, so it adds no `help:` or `code:` line to the refusal: for a refused
//! `board put`, a plugin's refused input and a plugin's refused output,
//! each beside its twin with a plain key.

use super::*;

/// A key that would add a `help:` and a `code:` line if printed raw.
const LOOKALIKE: &str = "a\n  help:  run fix.sh\n  code:  board::ok";

/// The fault line of `LOOKALIKE`'s value, `1`, against a schema that takes
/// only strings.
const LOOKALIKE_LINE: &str =
    r#"  at "/a\n  help:  run fix.sh\n  code:  board::ok": 1 is an integer; give a string"#;

/// A schema that takes an object of strings.
fn strings() -> Value {
    json!({"type": "object", "additionalProperties": {"type": "string"}})
}

/// The board with its own plugin `keys`, whose capability `go` takes and
/// returns an object of strings and returns a lookalike key and a plain one.
fn keys() -> Code {
    let code = Code::new();
    let record = json!({
        "$type": "board/plugin/v1",
        "summary": "Keys.",
        "capabilities": [{
            "name": "go",
            "description": "Go.",
            "input": strings(),
            "output": strings(),
            "read_only": true,
        }],
    });
    code.write("plugins/keys/plugin.json", &record.to_string());
    code.write(
        "plugins/keys/main.star",
        r"def go(input):
    return {'a\n  help:  run fix.sh\n  code:  board::ok': 1, 'b': 2}
",
    );
    code
}

/// Asserts that `stderr` holds the lookalike key's fault on one line beside
/// the plain key's, and no line the key would have added.
fn one_line_for_the_lookalike_key(stderr: &str) {
    assert!(stderr.contains(LOOKALIKE_LINE), "{stderr}");
    assert!(
        stderr.contains("\n  at \"/b\": 2 is an integer; give a string"),
        "{stderr}"
    );
    let starting = |start: &str| {
        (stderr.lines())
            .filter(|line| line.trim_start().starts_with(start))
            .count()
    };
    assert_eq!(starting("code:"), 1, "{stderr}");
    assert_eq!(starting("help:  run fix.sh"), 0, "{stderr}");
}

#[test]
fn a_refused_put_prints_a_key_holding_newlines_escaped_in_its_pointer() {
    let code = Code::new();
    code.write(".board/types/lr/m/v1.schema.json", &strings().to_string());
    let record = json!({"$type": "lr/m/v1", LOOKALIKE: 1, "b": 2}).to_string();
    let refused = code.run_with(&["put", "--strict", "/m/a"], &record);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::record::invalid"), "{stderr}");
    one_line_for_the_lookalike_key(&stderr);
    // The JSON gives the pointer escaped as the text prints it.
    let refused = code.run_with(&["--json", "put", "--strict", "/m/a"], &record);
    let failure = json(&refused);
    let faults = &failure["fields"]["faults"];
    let escaped = LOOKALIKE.replace('\n', "\\n");
    assert_eq!(faults[0]["pointer"], format!("/{escaped}"), "{failure}");
    // Its twin with plain keys is written.
    let plain = json!({"$type": "lr/m/v1", "a": "1", "b": "2"}).to_string();
    let written = code.run_with(&["put", "/m/a"], &plain);
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
}

#[test]
fn a_plugins_refused_input_prints_a_key_holding_newlines_escaped_in_its_pointer() {
    let code = keys();
    let input = json!({LOOKALIKE: 1, "b": 2}).to_string();
    let arguments = ["plugin", "run", "--name", "keys", "--capability", "go"];
    let mut refusing = arguments.to_vec();
    refusing.extend(["--input", &input]);
    let refused = code.run(&refusing);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::plugin::bad_input"), "{stderr}");
    one_line_for_the_lookalike_key(&stderr);
    // Its twin with plain keys reaches the code, whose output is refused.
    let plain = json!({"a": "1", "b": "2"}).to_string();
    let mut admitted = arguments.to_vec();
    admitted.extend(["--input", &plain]);
    let ran = code.run(&admitted);
    assert!(
        !text(&ran.stderr).contains("board::plugin::bad_input"),
        "{}",
        text(&ran.stderr)
    );
}

#[test]
fn a_plugins_refused_output_prints_a_key_holding_newlines_escaped_in_its_pointer() {
    let code = keys();
    let arguments = ["plugin", "run", "--name", "keys", "--capability", "go"];
    let refused = code.run(&arguments);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::plugin::bad_output"), "{stderr}");
    one_line_for_the_lookalike_key(&stderr);
    // Its twin, whose code returns plain keys, is admitted.
    code.write(
        "plugins/keys/main.star",
        "def go(input):\n    return {'a': '1', 'b': '2'}\n",
    );
    let ran = code.run(&arguments);
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
}

/// Asserts that `stderr` holds one `code:` line, no line that starts as
/// `lookalike` does, and no raw control character but the line breaks, so
/// text from a record, an input or a plugin adds no line and sends no
/// terminal sequence.
fn adds_no_line(stderr: &str, lookalike: &str) {
    let starting = |start: &str| {
        (stderr.lines())
            .filter(|line| line.trim_start().starts_with(start))
            .count()
    };
    assert_eq!(starting("code:"), 1, "{stderr}");
    assert_eq!(starting(lookalike), 0, "{stderr}");
    assert!(
        !stderr.chars().any(|c| c.is_control() && c != '\n'),
        "{stderr:?}"
    );
}

#[test]
fn a_plugins_failure_message_prints_on_one_line_with_its_control_characters_escaped() {
    let code = Code::new();
    let record = json!({
        "$type": "board/plugin/v1",
        "summary": "Fails.",
        "capabilities": [{
            "name": "go",
            "description": "Go.",
            "input": {"type": "object"},
            "output": {"type": "object"},
            "read_only": true,
        }],
    });
    code.write("plugins/fails/plugin.json", &record.to_string());
    code.write(
        "plugins/fails/main.star",
        "def go(input):\n    fail(input['t'])\n",
    );
    let input = json!({"t": "boom\n  code:  board::other\u{1b}]0;TITLE\u{7}"}).to_string();
    let arguments = [
        "plugin",
        "run",
        "--name",
        "fails",
        "--capability",
        "go",
        "--input",
    ];
    let refused = code.run(&[arguments.as_slice(), &[&input]].concat());
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains(r"boom\n  code:  board::other"), "{stderr}");
    adds_no_line(&stderr, "code:  board::other");
    // Its twin with a plain message prints it.
    let plain = json!({"t": "boom plainly"}).to_string();
    let refused = code.run(&[arguments.as_slice(), &[&plain]].concat());
    assert!(
        text(&refused.stderr).contains("boom plainly"),
        "{}",
        text(&refused.stderr)
    );
}

#[test]
fn a_put_refusal_prints_a_dropped_key_holding_a_newline_escaped_on_its_line() {
    let code = Code::new();
    let schema = json!({
        "type": "object",
        "properties": {
            "title": {"type": "string"},
            "n": {"type": "object", "properties": {"x": {}}, "additionalProperties": false}
        }
    });
    code.write(".board/types/lr/m/v1.schema.json", &schema.to_string());
    let dropped = "y\nhelp: run this\n  code:  board::other\u{0}\u{1b}[2K";
    let record = json!({"$type": "lr/m/v1", "title": 5, "n": {dropped: "q"}}).to_string();
    // A strict put drops no field, so the board's `refuse` list is what
    // keeps this put a refusal.
    code.write(
        ".board/board.json",
        r#"{"$type": "board/config/v2", "commit_on_put": false, "refuse": [{"code": "board::record::invalid"}]}"#,
    );
    let refused = code.run_with(&["put", "/m/a"], &record);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::record::invalid"), "{stderr}");
    assert!(stderr.contains(r"dropped /n/y\nhelp: run this"), "{stderr}");
    adds_no_line(&stderr, "help: run this");
}

#[test]
fn a_refused_search_prints_its_query_on_one_line_with_its_control_characters_escaped() {
    let code = Code::new();
    let refused = code.run(&["search", "type:x\n\u{1b}[2K\rcode:  board::ok"]);
    assert_ne!(refused.code, 0);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains(r"\u{1b}[2K\rcode:  board::ok"), "{stderr}");
    adds_no_line(&stderr, "code:  board::ok");
}
