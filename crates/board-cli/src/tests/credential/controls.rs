//! The example `-h` and `--help` of a plugin command print, and the
//! examples `board commands list` lists, quote schema text: the first
//! `examples` value, the first `enum` value, the word after `such as` in a
//! description, and in the piped stdin example a `const`. Each prints with
//! its control and format characters escaped, so a plugin's schema cannot
//! move the cursor, set the terminal's title or reorder a line.

use serde_json::{Value, json};

use super::straddled::installed;
use super::{scanned_run, swept_run, uncommitted};
use board_scenario::{Item, Scenario};

/// Text that clears the screen with ESC, sets the terminal's title with an
/// OSC sequence ended by BEL, reverses what follows with U+202E, and holds
/// the line and paragraph separators U+2028 and U+2029.
const CONTROLS: &str = "v\u{1b}[2J\u{1b}]0;title\u{7}\u{202e}evil\u{2028}x\u{2029}y";

/// [`CONTROLS`] as Board prints it, each control and format character
/// escaped.
const ESCAPED: &str = r"v\u{1b}[2J\u{1b}]0;title\u{7}\u{202e}evil\u{2028}x\u{2029}y";

/// [`ESCAPED`] up to U+2028, a blank, which ends the word after `such as`.
const SUCH_ESCAPED: &str = r"v\u{1b}[2J\u{1b}]0;title\u{7}\u{202e}evil";

/// [`CONTROLS`] as the piped example gives it, a JSON string with each
/// control and format character as a `\u` escape.
const JSON_ESCAPED: &str = r"v\u001b[2J\u001b]0;title\u0007\u202eevil\u2028x\u2029y";

/// The raw characters of [`CONTROLS`] that must never print.
const RAW: [char; 5] = ['\u{1b}', '\u{7}', '\u{202e}', '\u{2028}', '\u{2029}'];

/// The input schema of each capability of the plugin `ctl`, whose example
/// quotes `text`: the first `examples` value, the first `enum` value, the
/// word after `such as`, and a `const` the piped example gives.
fn inputs(text: &str) -> [(&'static str, Value); 4] {
    let flagged = |property: Value| json!({"type": "object", "required": ["key"], "properties": {"key": property}});
    [
        (
            "example",
            flagged(json!({"type": "string", "examples": [text]})),
        ),
        ("choice", flagged(json!({"type": "string", "enum": [text]}))),
        (
            "such",
            flagged(
                json!({"type": "string", "description": format!("A key, such as {text} here.")}),
            ),
        ),
        (
            "fixed",
            json!({
                "type": "object",
                "required": ["o", "k"],
                "properties": {"o": {"type": "object"}, "k": {"const": text}}
            }),
        ),
    ]
}

/// A board that enables the installed plugin `ctl`, whose capabilities are
/// [`inputs`] of `text`, and the folder of installed plugins.
fn ctl_board(text: &str) -> (Scenario, Scenario) {
    let scenario = uncommitted();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["ctl"]}"#),
    );
    let capabilities: Vec<Value> = (inputs(text).into_iter())
        .map(|(name, input)| {
            json!({
                "name": name,
                "description": "Control.",
                "inputSchema": input,
                "outputSchema": {"type": "object"}
            })
        })
        .collect();
    let data = installed("ctl", &capabilities[0]);
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "ctl",
        "version": "0.1.0",
        "description": "Help.",
        "run": ["./run"],
        "capabilities": capabilities
    });
    data.write("plugins/ctl/plugin.json", Item::File(&manifest.to_string()));
    (scenario, data)
}

/// The lines of `page` that give an example of `board call ctl.<name>`.
fn example_lines<'p>(page: &'p str, name: &str) -> Vec<&'p str> {
    let flagged = format!("board call ctl.{name} --key ");
    let piped = format!("| board call ctl.{name}");
    (page.lines())
        .map(str::trim_start)
        .filter(|line| {
            line.starts_with(&flagged) || (line.starts_with("echo ") && line.ends_with(&piped))
        })
        .collect()
}

#[test]
fn a_control_or_format_character_in_a_plugin_example_prints_escaped_in_help() {
    let (scenario, data) = ctl_board(CONTROLS);
    let plugins = data.workdir().join("plugins");
    for (name, _) in inputs(CONTROLS) {
        for flag in ["-h", "--help"] {
            let target = format!("ctl.{name}");
            let arguments = ["call", target.as_str(), flag];
            let (code, page, stderr) = swept_run(&scenario, &plugins, &arguments, "");
            assert_eq!(code, 0, "{arguments:?}: {page}{stderr}");
            if flag == "--help" && name == "fixed" {
                // `--help` of a piped command gives no stdin example.
                continue;
            }
            let lines = example_lines(&page, name);
            assert!(!lines.is_empty(), "{arguments:?}: no example in {page:?}");
            let escaped = match name {
                "fixed" => JSON_ESCAPED,
                "such" => SUCH_ESCAPED,
                _ => ESCAPED,
            };
            for line in lines {
                assert!(!line.contains(RAW), "{arguments:?}: {line:?}");
                assert!(line.contains(escaped), "{arguments:?}: {line:?}");
            }
        }
    }
    // The piped example stays JSON and gives the const as the schema
    // fixes it.
    let (_, page, _) = swept_run(&scenario, &plugins, &["call", "ctl.fixed", "-h"], "");
    let piped = super::straddled::piped(&page);
    assert_eq!(piped, json!({"k": CONTROLS, "o": {}}), "{page}");
}

#[test]
fn a_control_or_format_character_in_a_plugin_example_prints_escaped_in_commands_list_json() {
    let (scenario, data) = ctl_board(CONTROLS);
    let plugins = data.workdir().join("plugins");
    let arguments = ["--json", "commands", "list", "--all", "--full"];
    let (code, stdout, stderr) = swept_run(&scenario, &plugins, &arguments, "");
    assert_eq!(code, 0, "{stdout}{stderr}");
    let mut examples = Vec::new();
    for line in stdout.lines() {
        let document: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
        examples_in(&document, &mut examples);
    }
    for name in ["example", "choice", "such"] {
        let command = format!("ctl.{name}");
        let given: Vec<&String> = (examples.iter())
            .filter(|words| words.contains(&command) && words.contains("--key"))
            .collect();
        assert!(!given.is_empty(), "{name}: {examples:?}");
        let escaped = if name == "such" {
            SUCH_ESCAPED
        } else {
            ESCAPED
        };
        for words in given {
            assert!(!words.contains(RAW), "{name}: {words:?}");
            assert!(words.contains(escaped), "{name}: {words:?}");
        }
    }
}

/// Each string under an `examples` key of `value`, joined with spaces when
/// it is a list of words, pushed to `found`.
fn examples_in(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(members) => {
            for (key, member) in members {
                if key == "examples" {
                    strings(member, found);
                } else {
                    examples_in(member, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| examples_in(item, found)),
        _ => {}
    }
}

/// Every string in `value`, each array of strings joined with spaces.
fn strings(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::String(text) => found.push(text.clone()),
        Value::Array(items) if items.iter().all(Value::is_string) => found.push(
            (items.iter().filter_map(Value::as_str))
                .collect::<Vec<_>>()
                .join(" "),
        ),
        Value::Array(items) => items.iter().for_each(|item| strings(item, found)),
        Value::Object(members) => members.values().for_each(|member| strings(member, found)),
        _ => {}
    }
}

#[test]
fn a_plain_plugin_example_prints_as_before() {
    let (scenario, data) = ctl_board("plainword");
    let plugins = data.workdir().join("plugins");
    for name in ["example", "choice", "such"] {
        let target = format!("ctl.{name}");
        let arguments = ["call", target.as_str(), "-h"];
        let (code, page, _) = swept_run(&scenario, &plugins, &arguments, "");
        assert_eq!(code, 0, "{page}");
        assert!(
            page.contains(&format!("board call ctl.{name} --key plainword")),
            "{page}"
        );
    }
    let (_, page, _) = swept_run(&scenario, &plugins, &["call", "ctl.fixed", "-h"], "");
    assert!(
        page.contains(r#"echo '{"k":"plainword","o":{}}' | board call ctl.fixed"#),
        "{page}"
    );
}

#[test]
fn a_control_or_format_character_from_a_record_or_its_schema_prints_escaped_in_a_refusal() {
    let scenario = uncommitted();
    let schema = json!({
        "type": "object",
        "required": ["k"],
        "properties": {
            "n": {"type": "integer", "description": format!("A count {CONTROLS}")},
            "e": {"enum": [CONTROLS]},
            "k": {"type": "string"}
        }
    });
    scenario.write(
        ".board/types/lr/ctl/v1.schema.json",
        Item::File(&schema.to_string()),
    );
    let record = json!({"$type": "lr/ctl/v1", "n": CONTROLS, "e": "x"}).to_string();
    for format in [&[][..], &["--json"][..]] {
        let arguments = [format, &["put", "--strict", "/n/a"]].concat();
        let (code, stdout, stderr) = scanned_run(&scenario, &arguments, &record);
        let shown = format!("{stdout}{stderr}");
        assert_eq!(code, 1, "{shown}");
        assert!(!shown.contains(RAW), "{arguments:?}: {shown:?}");
        let said = if format.is_empty() {
            stderr
        } else {
            let failure: Value = serde_json::from_str(&stdout).unwrap();
            failure["message"].as_str().unwrap().to_owned()
        };
        assert_eq!(said.matches(r"\u{202e}evil").count(), 3, "{said}");
    }
}

#[test]
fn every_faults_pointer_prints_escaped_in_json_in_a_refusal_and_a_warning() {
    let scenario = uncommitted();
    let names = json!({"type": "object", "additionalProperties": {"type": "string"}});
    let schema = json!({"type": "object", "properties": {"a": names, "b": names}});
    scenario.write(
        ".board/types/lr/ptr/v1.schema.json",
        Item::File(&schema.to_string()),
    );
    let mut inner = serde_json::Map::new();
    inner.insert(CONTROLS.to_owned(), json!(1));
    let record = json!({"$type": "lr/ptr/v1", "a": inner, "b": inner}).to_string();
    for arguments in [
        &["--json", "put", "--strict", "/n/a"][..],
        &["--json", "put", "/n/b"][..],
    ] {
        let (_, stdout, stderr) = scanned_run(&scenario, arguments, &record);
        assert!(!stderr.contains(RAW), "{arguments:?}: {stderr:?}");
        let document: Value =
            serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
        let mut found = Vec::new();
        strings(&document, &mut found);
        for text in &found {
            assert!(!text.contains(RAW), "{arguments:?}: {text:?} in {stdout}");
        }
        let escaped = format!("/b/{ESCAPED}");
        assert!(
            found.contains(&escaped),
            "{arguments:?}: no {escaped:?} in {stdout}"
        );
    }
}
