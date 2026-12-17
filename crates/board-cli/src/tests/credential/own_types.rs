//! A record of `board/attachment/v1`, `board/conflict/v1` or
//! `board/foreign/v1`, which Board reads by a Rust type, that does not
//! read: a refused put, a refused batch line and `board check` each say
//! what the reader found and that the type has no schema file, on one
//! line, and show a credential there as `*`.

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::straddled::shows_no_part;
use super::{aws_key, scanned_run, uncommitted};

/// The reader's words for an unknown field.
const UNKNOWN: &str = "unknown field `bogus`, expected one of `$type`, ";

/// A record of each type that reads, with its path.
fn readable() -> [(&'static str, Value); 3] {
    let id = "ab".repeat(20);
    let side = json!({"blob": null, "commit": id, "author": "Ana <ana@example.com>"});
    [
        (
            "/held/attachment",
            json!({
                "$type": "board/attachment/v1",
                "digest": format!("sha256:{}", "ab".repeat(32)),
                "size": 1,
                "media_type": "text/plain",
                "location": "/store/a",
            }),
        ),
        (
            "/held/conflict",
            json!({
                "$type": "board/conflict/v1",
                "path": "tasks/a.json",
                "kind": "edit_delete",
                "kept": "local",
                "base": null,
                "local": side,
                "remote": side,
            }),
        ),
        (
            "/held/foreign",
            json!({
                "$type": "board/foreign/v1",
                "target": "board://~05h8xgjwbwbkphmq0aqfj1kzy6/projects/board",
                "blob": id,
                "seen": "2026-12-05T10:00:00Z",
            }),
        ),
    ]
}

/// `record` with the property `name` its type does not name.
fn with_field(record: &Value, name: &str) -> Value {
    let mut record = record.clone();
    record[name] = json!(1);
    record
}

/// The hint for a record of Board's own type `kind`.
fn own_hint(kind: &Value) -> String {
    let kind = kind.as_str().unwrap();
    format!(
        "fix the value the message names; {kind} is Board's own type, checked with no schema in `.board/types/`, and docs/architecture.md lists its fields"
    )
}

/// A batch line that puts `record` at `path`.
fn line(path: &str, record: &Value, strict: bool) -> String {
    json!({"path": path, "record": record, "strict": strict}).to_string() + "\n"
}

/// A board whose working tree holds `record` at `path`.
fn holding(path: &str, record: &Value) -> Scenario {
    let scenario = uncommitted();
    scenario.write(
        &format!("{}.json", &path[1..]),
        Item::File(&record.to_string()),
    );
    scenario
}

#[test]
fn a_refused_put_of_a_record_of_boards_own_type_names_the_field_and_its_twin_is_written() {
    for (path, record) in readable() {
        let faulty = with_field(&record, "bogus").to_string();
        let hint = own_hint(&record["$type"]);
        for strict in [&[][..], &["--strict"][..]] {
            let scenario = uncommitted();
            let text = [&["put", path][..], strict].concat();
            let (code, stdout, stderr) = scanned_run(&scenario, &text, &faulty);
            assert_eq!(code, 1, "{stdout}{stderr}");
            let said = format!("error: the record for {path} is refused: ");
            let first = stderr.lines().next().unwrap();
            assert!(first.starts_with(&said), "{stderr}");
            assert!(first.contains(UNKNOWN), "{stderr}");
            assert!(stderr.contains(&format!("  help:  {hint}\n")), "{stderr}");

            let json = [&["--json"][..], &text].concat();
            let (code, stdout, stderr) = scanned_run(&scenario, &json, &faulty);
            assert_eq!(code, 1, "{stdout}{stderr}");
            let failure: Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(failure["code"], "board::record::invalid", "{failure}");
            assert!(
                failure["message"].as_str().unwrap().contains(UNKNOWN),
                "{failure}"
            );
            assert_eq!(failure["recovery"]["text"], hint, "{failure}");

            let (code, stdout, stderr) = scanned_run(&scenario, &text, &record.to_string());
            assert_eq!(code, 0, "{stdout}{stderr}");
        }
    }
}

#[test]
fn a_refused_batch_line_of_boards_own_type_names_the_field_and_its_twin_is_written() {
    for strict in [false, true] {
        let scenario = uncommitted();
        let batch: String = (readable().iter())
            .map(|(path, record)| line(path, &with_field(record, "bogus"), strict))
            .collect();
        let (code, stdout, stderr) = scanned_run(&scenario, &["put", "--batch"], &batch);
        assert_eq!(code, 1, "{stdout}{stderr}");
        let (code, stdout, json_stderr) =
            scanned_run(&scenario, &["--json", "put", "--batch"], &batch);
        assert_eq!(code, 1, "{stdout}{json_stderr}");
        let failure: Value = serde_json::from_str(&stdout).unwrap();
        for (at, (path, _)) in readable().iter().enumerate() {
            let said = format!("the record for {path} is refused: ");
            let line = stderr.lines().find(|line| line.contains(&said));
            assert!(line.is_some_and(|line| line.contains(UNKNOWN)), "{stderr}");
            let refused = &failure["fields"]["refusals"][at];
            let message = refused["message"].as_str().unwrap();
            assert!(message.starts_with(&said), "{failure}");
            assert!(message.contains(UNKNOWN), "{failure}");
        }
        let batch: String = (readable().iter())
            .map(|(path, record)| line(path, record, strict))
            .collect();
        let (code, stdout, stderr) = scanned_run(&scenario, &["put", "--batch"], &batch);
        assert_eq!(code, 0, "{stdout}{stderr}");
    }
}

#[test]
fn check_names_the_field_of_a_record_of_boards_own_type_also_when_the_index_answers() {
    for (path, record) in readable() {
        let scenario = holding(path, &with_field(&record, "bogus"));
        let hint = own_hint(&record["$type"]);
        // The second run reads what the first one kept.
        for _ in 0..2 {
            let (code, stdout, stderr) = scanned_run(&scenario, &["check"], "");
            assert_eq!(code, 1, "{stdout}{stderr}");
            let said = format!("{path} is invalid: ");
            let line = stdout.lines().find(|line| line.contains(&said));
            assert!(line.is_some_and(|line| line.contains(UNKNOWN)), "{stdout}");
            assert!(
                stderr.contains(&format!("hint: {path}: {hint}\n")),
                "{stderr}"
            );
            let (code, stdout, stderr) = scanned_run(&scenario, &["--json", "check"], "");
            assert_eq!(code, 1, "{stdout}{stderr}");
            assert!(stdout.contains(UNKNOWN), "{stdout}");
            assert!(stdout.contains(&hint), "{stdout}");
        }
        let scenario = holding(path, &record);
        let (code, stdout, stderr) = scanned_run(&scenario, &["check"], "");
        assert_eq!(code, 0, "{stdout}{stderr}");
    }
}

/// `record` with a name of `backslashes`, a NUL, a fresh key and a line
/// break, as a property its type does not name or, when `quoted`, as the
/// value of its last field, and the key.
fn keyed(record: &Value, backslashes: usize, quoted: bool) -> (Value, String) {
    let key = aws_key();
    let name = format!("n{}\0{key}\nnext", "\\".repeat(backslashes));
    if !quoted {
        return (with_field(record, &name), key);
    }
    let mut faulty = record.clone();
    let mut fields = record.as_object().unwrap().keys();
    let last = fields.rfind(|field| *field != "$type");
    faulty[last.unwrap()] = json!(name);
    (faulty, key)
}

#[test]
fn what_the_reader_quotes_of_a_record_shows_no_credential_and_stays_on_one_line() {
    let commands = [&["put"][..], &["put", "--batch"], &["check"]];
    // Each run takes the next count of backslashes, 0 to 3.
    let mut runs = 0;
    for (path, record) in readable() {
        for (quoted, command) in [false, true]
            .into_iter()
            .flat_map(|quoted| commands.map(|command| (quoted, command)))
        {
            for format in [&[][..], &["--json"][..]] {
                let (faulty, key) = keyed(&record, runs % 4, quoted);
                runs += 1;
                let mut arguments = [format, command].concat();
                let input = match command {
                    ["put"] => {
                        arguments.push(path);
                        faulty.to_string()
                    }
                    ["check"] => String::new(),
                    _ => line(path, &faulty, false),
                };
                let scenario = holding(path, &faulty);
                let (code, stdout, stderr) = scanned_run(&scenario, &arguments, &input);
                let shown = format!("{stdout}{stderr}");
                assert_eq!(code, 1, "{shown}");
                assert!(shown.contains("board::record::invalid"), "{shown}");
                shows_no_part(&shown, &key, &format!("{arguments:?}"));
                assert!(
                    !shown.lines().any(|line| line.starts_with("next")),
                    "{shown}"
                );
            }
        }
    }
}

/// Characters that a property name or a value can hold right before a
/// key: an escaped character after a backslash, a line break, and
/// characters that JSON output does not escape.
const GLUES: [&str; 8] = [
    "\\\n", "\\\t", "\\\r", "\n", "\u{202e}", "\u{7f}", "\u{85}", "\u{1b}",
];

/// Characters that no output shows raw, in text or in JSON.
const RAW: [char; 6] = ['\u{202e}', '\u{7f}', '\u{85}', '\u{1b}', '\r', '\t'];

#[test]
fn what_the_reader_quotes_after_an_escaped_character_shows_no_credential_and_no_raw_character() {
    for (path, record) in readable() {
        // One board holds a record for each character, as a field's name
        // and as a value, at its own path.
        let scenario = uncommitted();
        let mut keys = Vec::new();
        let mut batch = String::new();
        for (at, (glue, quoted)) in GLUES
            .iter()
            .flat_map(|glue| [(glue, false), (glue, true)])
            .enumerate()
        {
            let key = aws_key();
            let name = format!("n{glue}{key}");
            let faulty = if quoted {
                let mut faulty = record.clone();
                let mut fields = record.as_object().unwrap().keys();
                let last = fields.rfind(|field| *field != "$type");
                faulty[last.unwrap()] = json!(name);
                faulty
            } else {
                with_field(&record, &name)
            };
            let held = format!("{path}{at}");
            scenario.write(
                &format!("{}.json", &held[1..]),
                Item::File(&faulty.to_string()),
            );
            batch.push_str(&line(&held, &faulty, false));
            keys.push(key);
        }
        // The second check reads what the first one kept.
        let runs: [(&[&str], &str); 5] = [
            (&["check"], ""),
            (&["check"], ""),
            (&["--json", "check"], ""),
            (&["put", "--batch"], &batch),
            (&["--json", "put", "--batch"], &batch),
        ];
        for (arguments, input) in runs {
            let (code, stdout, stderr) = scanned_run(&scenario, arguments, input);
            let shown = format!("{stdout}{stderr}");
            assert_eq!(code, 1, "{arguments:?}: {shown}");
            for key in &keys {
                shows_no_part(&shown, key, &format!("{path} {arguments:?}"));
            }
            assert!(!shown.contains(RAW), "{path} {arguments:?}: {shown:?}");
        }
    }
}

#[test]
fn a_refused_batch_line_of_a_repository_record_prints_its_readers_words_escaped_on_one_line() {
    let scenario = uncommitted();
    let mut record = json!({"$type": "board/repo/v2", "remote": "crumbkit/board"});
    record["x\nnext\u{202e}"] = json!(1);
    let batch = json!({"path": "/repos/r", "record": record, "strict": true}).to_string() + "\n";
    let (code, stdout, stderr) = scanned_run(&scenario, &["put", "--batch"], &batch);
    let shown = format!("{stdout}{stderr}");
    assert_eq!(code, 1, "{shown}");
    let refused = (shown.lines()).find(|line| line.contains("/repos/r"));
    assert!(
        refused.is_some_and(|line| line.contains(r"x\nnext\u{202e}")),
        "{shown}"
    );
    assert!(
        !shown.lines().any(|line| line.starts_with("next")),
        "{shown}"
    );
    assert!(!shown.contains('\u{202e}'), "{shown:?}");
}
