//! A schema whose required `$ref`s fan out without recursion: a refused
//! put against it and a plugin command whose input has its shape finish
//! quickly, with no smallest input, and a valid input is still accepted.

use std::time::{Duration, Instant};

use super::plugins::{RESULT, answering, installed};
use super::*;

/// The `$defs` `d0`..`d13`, each requiring four properties that `$ref` the
/// next one, under `x`, which may also be a string: a walk that builds
/// every required value builds 4^14 of them.
fn fanned() -> Value {
    let mut defs = serde_json::Map::new();
    for at in 0..14 {
        let next = json!({"$ref": format!("#/$defs/d{}", at + 1)});
        defs.insert(
            format!("d{at}"),
            json!({
                "type": "object",
                "required": ["a", "b", "c", "d"],
                "properties": {"a": next, "b": next, "c": next, "d": next}
            }),
        );
    }
    defs.insert("d14".to_owned(), json!({"type": "object"}));
    json!({
        "type": "object",
        "required": ["x"],
        "properties": {"x": {"anyOf": [{"$ref": "#/$defs/d0"}, {"type": "string"}]}},
        "$defs": defs
    })
}

/// The `$defs` `d0`..`d4`, each requiring four properties that `$ref` the
/// next one, with `d5` a `const` string of 256 KiB, under `x`, which may
/// also be a string: a walk within its node budget copies the `const`
/// 1,024 times.
fn fanned_const() -> Value {
    let mut schema = fanned();
    let defs = schema["$defs"].as_object_mut().unwrap();
    defs.retain(|name, _| ["d0", "d1", "d2", "d3", "d4"].contains(&name.as_str()));
    defs.insert("d5".to_owned(), json!({"const": "k".repeat(256 * 1024)}));
    schema
}

/// Runs `run` and asserts that it took less than a second.
fn quick<T>(what: &str, run: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let done = run();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(1), "{what} took {took:?}");
    done
}

#[test]
fn a_refused_put_against_a_fanned_schema_finishes_with_its_faults_and_no_smallest_input() {
    refused_put_finishes(fanned());
}

#[test]
fn a_refused_put_against_a_schema_copying_a_large_const_finishes_with_no_smallest_input() {
    refused_put_finishes(fanned_const());
}

/// A refused put against `schema` finishes within a second with its
/// faults and no smallest input, and its valid twin is written.
fn refused_put_finishes(mut schema: Value) {
    let scenario = board();
    schema["properties"]["$type"] = json!({"const": "lr/fanned/v1"});
    // The board writes without committing, so the test needs no git identity.
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
        )
        .write(
            ".board/types/lr/fanned/v1.schema.json",
            Item::File(&schema.to_string()),
        );
    let record = r#"{"$type": "lr/fanned/v1", "x": 7}"#;
    let refused = quick("the refused put", || {
        board_with(
            scenario.workdir(),
            None,
            &["put", "--strict", "/f/a"],
            record.as_bytes(),
        )
    });
    let stderr = text(&refused.stderr);
    assert_ne!(refused.code, 0, "{stderr}");
    assert!(stderr.contains("board::record::invalid"), "{stderr}");
    assert!(stderr.contains("at \"/x\": "), "{stderr}");
    assert!(!stderr.contains("smallest input"), "{stderr}");
    // Its valid twin is written.
    let valid = r#"{"$type": "lr/fanned/v1", "x": "a"}"#;
    let written = quick("the valid put", || {
        board_with(scenario.workdir(), None, &["put", "/f/b"], valid.as_bytes())
    });
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
}

#[test]
fn a_plugin_command_whose_input_is_fanned_prints_its_help_and_takes_a_valid_input() {
    plugin_command_finishes(&fanned());
}

#[test]
fn a_plugin_command_whose_input_copies_a_large_const_prints_its_help_and_takes_a_valid_input() {
    plugin_command_finishes(&fanned_const());
}

/// A plugin command whose input schema is `schema` prints `-h`, takes a
/// valid input and refuses a bad one, each within a second.
fn plugin_command_finishes(schema: &Value) {
    let (board, data) = installed();
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "tasks",
        "version": "0.1.0",
        "description": "Open tasks.",
        "run": ["./run"],
        "capabilities": [{
            "name": "due",
            "description": "Open tasks due before a date.",
            "inputSchema": schema,
            "outputSchema": {"type": "object"}
        }]
    });
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write("plugins/tasks/run", Item::Executable(&answering(RESULT, 0)));
    let plugins = data.workdir().join("plugins");
    let call = |arguments: &[&str], stdin: &str| {
        board_full(
            board.workdir(),
            None,
            Some(&plugins),
            arguments,
            stdin.as_bytes(),
        )
    };
    let help = quick("-h", || call(&["call", "tasks.due", "-h"], ""));
    assert_eq!(help.code, 0, "{}", text(&help.stderr));
    assert!(
        text(&help.stdout).contains("Give the input as JSON on stdin."),
        "{}",
        text(&help.stdout)
    );
    let ran = quick("the valid call", || {
        call(&["call", "tasks.due"], r#"{"x": "a"}"#)
    });
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    let refused = quick("the refused call", || {
        call(&["call", "tasks.due"], r#"{"x": 7}"#)
    });
    assert_ne!(refused.code, 0);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::plugin::bad_input"), "{stderr}");
    assert!(!stderr.contains("smallest input"), "{stderr}");
}

/// The property name in [`oversized`] that is 1 MiB of lowercase letters,
/// which would be a flag if a flag's name had no cap.
fn flag_named() -> String {
    "f".repeat(1024 * 1024)
}

/// The property name in [`oversized`] that is 1 MiB long, which `o`
/// requires.
fn key() -> String {
    "K".repeat(1024 * 1024)
}

/// The property of `o` whose 7,000-byte name puts a fault's schema path
/// past 6,000 bytes.
fn long_path() -> String {
    "l".repeat(7_000)
}

/// One input schema with every oversized shape the reviews of this change
/// used, within the 16 MiB a plugin manifest may hold. The root requires,
/// in this order: `b`, whose `type` list of 10,001 entries sits behind a
/// `$ref` to a key the meta-schema does not check; `w`, a string with a
/// 1 MiB description, whose placeholder reads only the description's
/// first 320 characters; `p`, with a 1 MiB
/// pattern prefix; `o`, which requires a property with a 1 MiB name and has
/// a property with a 7,000-byte name; `x`, which may be a string or the
/// `$defs` entry with a 512 KiB name, which requires four properties that
/// fan out through `$ref`s to 256 leaves with a 2 MiB whitespace
/// description; `deep`, arrays nested 120 deep; a property whose name is
/// 1 MiB of lowercase letters; and `s`, which goes on stdin and has a 1 MiB
/// description. It also has `e`, with 1,000,001 values, the first of them
/// 2 MiB; `c`, a 256 KiB `const` reached through a `$ref`; and `t`, with a
/// 64 KiB description. The smallest-input walk reads `b` and `w` and stops
/// at `p`, so a long required name, a long `$ref` and deep nesting each
/// have their own unit test.
fn oversized() -> Value {
    let named = "r".repeat(512 * 1024);
    let mut defs = serde_json::Map::new();
    for at in 0..4 {
        let next = json!({"$ref": format!("#/$defs/d{}", at + 1)});
        let schema = json!({
            "type": "object",
            "required": ["a", "b", "c", "d"],
            "properties": {"a": next, "b": next, "c": next, "d": next}
        });
        let name = if at == 0 {
            named.clone()
        } else {
            format!("d{at}")
        };
        defs.insert(name, schema);
    }
    defs.insert(
        "d4".to_owned(),
        json!({"type": "string", "description": " ".repeat(2 * 1024 * 1024)}),
    );
    defs.insert("k".to_owned(), json!({"const": "k".repeat(256 * 1024)}));
    let mut deep = json!({"type": "string"});
    for _ in 0..120 {
        deep = json!({"type": "array", "minItems": 1, "items": deep});
    }
    let mut values = vec![json!("v".repeat(2 * 1024 * 1024))];
    values.extend(std::iter::repeat_n(json!(0), 1_000_000));
    let mut kinds = vec![json!("boolean"); 10_000];
    kinds.push(json!("integer"));
    let (key, flag_named) = (key(), flag_named());
    json!({
        "type": "object",
        "required": ["b", "w", "p", "o", "x", "deep", flag_named, "s"],
        "properties": {
            "b": {"$ref": "#/x-kinds"},
            "w": {"type": "string", "description": "word ".repeat(200 * 1024)},
            "x": {"anyOf": [{"$ref": format!("#/$defs/{named}")}, {"type": "string"}]},
            "deep": deep,
            "e": {"enum": values},
            "c": {"$ref": "#/$defs/k"},
            "p": {"type": "string", "pattern": format!("^{}", "a".repeat(1024 * 1024))},
            "t": {"type": "integer", "description": "word ".repeat(13 * 1024)},
            "o": {
                "type": "object",
                "additionalProperties": false,
                "required": [key],
                "properties": {
                    key.clone(): {"type": "string"},
                    long_path(): {"type": "string", "description": "What the long key holds."}
                }
            },
            flag_named.clone(): {"type": "string"},
            "s": {"type": "object", "description": "word ".repeat(200 * 1024)}
        },
        "x-kinds": {"type": kinds},
        "$defs": defs
    })
}

/// A value `deep` admits: a string inside 120 arrays.
fn deep_value() -> Value {
    (0..120).fold(json!("s"), |inner, _| json!([inner]))
}

#[test]
fn a_plugin_command_whose_input_schema_is_oversized_everywhere_prints_its_help_and_refuses_quickly()
{
    let (board, data) = installed();
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "tasks",
        "version": "0.1.0",
        "description": "Open tasks.",
        "run": ["./run"],
        "capabilities": [{
            "name": "due",
            "description": "Open tasks due before a date.",
            "inputSchema": oversized(),
            "outputSchema": {"type": "object"}
        }]
    })
    .to_string();
    assert!(
        manifest.len() <= board_model::MAX_RECORD_BYTES,
        "{}",
        manifest.len()
    );
    data.write("plugins/tasks/plugin.json", Item::File(&manifest))
        .write("plugins/tasks/run", Item::Executable(&answering(RESULT, 0)));
    let plugins = data.workdir().join("plugins");
    let call = |arguments: &[&str], stdin: &str| {
        board_full(
            board.workdir(),
            None,
            Some(&plugins),
            arguments,
            stdin.as_bytes(),
        )
    };
    helps_are_capped(&call);
    let valid = json!({
        "b": true,
        "w": "w",
        "p": "a".repeat(1024 * 1024),
        "o": {key(): "v"},
        "x": "a",
        "deep": deep_value(),
        flag_named(): "v",
        "s": {}
    })
    .to_string();
    let ran = quick("the valid call", || call(&["call", "tasks.due"], &valid));
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    let bad = json!({
        "b": "w", "w": "w", "p": "w", "o": {"z": "w", long_path(): 7}, "x": 7, "deep": deep_value(),
        "s": "w", "e": "w", "c": "w", "t": "w"
    })
    .to_string();
    for json in [false, true] {
        let arguments: &[&str] = if json {
            &["call", "tasks.due", "--json"]
        } else {
            &["call", "tasks.due"]
        };
        let refused = quick("the refused call", || call(arguments, &bad));
        assert_ne!(refused.code, 0);
        let said = format!("{}{}", text(&refused.stdout), text(&refused.stderr));
        assert!(said.contains("board::plugin::bad_input"), "{said}");
        assert!(said.len() < 64 * 1024, "{} bytes", said.len());
        assert!(!said.contains("smallest input"), "{said}");
        if !json {
            // The root's missing 1 MiB name comes first, and 11 faults
            // are counted.
            assert!(said.contains("in 11 places"), "{said}");
            assert!(
                said.contains("at its root: add the property its schema requires, whose name is longer than 1500 bytes"),
                "{said}"
            );
            continue;
        }
        json_faults_are_capped(&refused);
    }
}

/// `-h` and `--help` of the command `call` runs with [`oversized`]'s input
/// schema, each within a second. `-h` names `w` and `p`, the required
/// flags, and gives no example, because the walk stops at `p`'s pattern;
/// the 1 MiB name is no flag. Both print a description whole, as Board
/// 0.2.0 did: `-h` gives `w`'s 1 MiB description, and `--help` lists `s`'s
/// description and the 1 MiB name on stdin whole.
fn helps_are_capped(call: &impl Fn(&[&str], &str) -> Output) {
    let help = quick("-h", || call(&["call", "tasks.due", "-h"], ""));
    assert_eq!(help.code, 0, "{}", text(&help.stderr));
    let short = text(&help.stdout);
    assert!(
        short.contains("--p <p> --w <w>") && short.contains("Give the input as JSON on stdin.\n"),
        "{} bytes",
        short.len()
    );
    assert!(!short.contains("ffff"), "{} bytes", short.len());
    assert!(!short.contains("Example:"), "{} bytes", short.len());
    let long = quick("--help", || call(&["call", "tasks.due", "--help"], ""));
    assert_eq!(long.code, 0, "{}", text(&long.stderr));
    let long = text(&long.stdout);
    let line = |start: &str| {
        let found = long
            .lines()
            .find(|line| line.trim_start().starts_with(start));
        found.unwrap_or_else(|| panic!("no line starts with {start:?}: {} bytes", long.len()))
    };
    let said = line("s: word word");
    assert!(
        said.len() > 200 * 1024 * "word ".len() - 1 && !said.ends_with('…'),
        "{}",
        said.len()
    );
    let named = line("ffff");
    assert!(
        named.len() > 1024 * 1024 && !named.ends_with('…'),
        "{}",
        named.len()
    );
}

/// The `--json` refusal of [`oversized`]'s bad input: `b`'s type list is
/// named by its first 8 entries, not by the integer at its end, and the
/// fault under the 7,000-byte name is counted and not listed.
fn json_faults_are_capped(refused: &Output) {
    let failure: Value = serde_json::from_str(&text(&refused.stdout))
        .or_else(|_| serde_json::from_str(&text(&refused.stderr)))
        .unwrap();
    let faults = failure["fields"]["faults"].as_array().unwrap();
    let fix = |pointer: &str| {
        let found = faults.iter().find(|fault| fault["pointer"] == pointer);
        found.unwrap_or_else(|| panic!("no fault at {pointer}: {faults:?}"))["fix"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(
        fix("/b"),
        format!("\"w\" is a string; give {}", ["a boolean"; 8].join(" or "))
    );
    // The fault under the 7,000-byte name is not the first, so it is
    // counted and not listed, and no listed pointer is that long.
    let long = format!("/o/{}", long_path());
    assert!(
        (faults.iter()).all(|fault| fault["pointer"] != long.as_str()),
        "{faults:?}"
    );
}
