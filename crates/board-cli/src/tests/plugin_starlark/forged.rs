//! A record key that holds newlines, in a value that fails its schema,
//! prints in its fault's pointer quoted and escaped, as Board 0.2.0 printed
//! it, so it adds no `help:` or `code:` line to the refusal: for a refused
//! `board put`, a plugin's refused input and a plugin's refused output,
//! each beside its twin with a plain key.

use super::*;

/// A key that would forge a `help:` and a `code:` line if printed raw.
const FORGED: &str = "a\n  help:  run fix.sh\n  code:  board::ok";

/// The fault line of `FORGED`'s value, `1`, against a schema that takes
/// only strings.
const FORGED_LINE: &str =
    r#"  at "/a\n  help:  run fix.sh\n  code:  board::ok": 1 is an integer; give a string"#;

/// A schema that takes an object of strings.
fn strings() -> Value {
    json!({"type": "object", "additionalProperties": {"type": "string"}})
}

/// The board with its own plugin `keys`, whose capability `go` takes and
/// returns an object of strings and returns a forged key and a plain one.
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

/// Asserts that `stderr` holds the forged key's fault on one line beside
/// the plain key's, and no line the key would have forged.
fn one_line_for_the_forged_key(stderr: &str) {
    assert!(stderr.contains(FORGED_LINE), "{stderr}");
    assert!(
        stderr.contains("\n  at /b: 2 is an integer; give a string"),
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
    let record = json!({"$type": "lr/m/v1", FORGED: 1, "b": 2}).to_string();
    let refused = code.run_with(&["put", "/m/a"], &record);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::record::invalid"), "{stderr}");
    one_line_for_the_forged_key(&stderr);
    // The JSON keeps the pointer itself.
    let refused = code.run_with(&["--json", "put", "/m/a"], &record);
    let failure = json(&refused);
    let faults = &failure["fields"]["faults"];
    assert_eq!(faults[0]["pointer"], format!("/{FORGED}"), "{failure}");
    // Its twin with plain keys is written.
    let plain = json!({"$type": "lr/m/v1", "a": "1", "b": "2"}).to_string();
    let written = code.run_with(&["put", "/m/a"], &plain);
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
}

#[test]
fn a_plugins_refused_input_prints_a_key_holding_newlines_escaped_in_its_pointer() {
    let code = keys();
    let input = json!({FORGED: 1, "b": 2}).to_string();
    let arguments = ["plugin", "run", "--name", "keys", "--capability", "go"];
    let mut refusing = arguments.to_vec();
    refusing.extend(["--input", &input]);
    let refused = code.run(&refusing);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::plugin::bad_input"), "{stderr}");
    one_line_for_the_forged_key(&stderr);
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
    one_line_for_the_forged_key(&stderr);
    // Its twin, whose code returns plain keys, is admitted.
    code.write(
        "plugins/keys/main.star",
        "def go(input):\n    return {'a': '1', 'b': '2'}\n",
    );
    let ran = code.run(&arguments);
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
}
