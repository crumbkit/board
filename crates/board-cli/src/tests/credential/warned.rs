//! `board put` warns of a record HEAD already holds a credential in, and
//! shows each span gitleaks finds as `*`: on stderr, in `--json`'s
//! warnings and for a `--batch` line, for each row of the shared table of
//! credential shapes.

use board_model::{canonical_json, parse_json};
use board_scenario::credentials::{ESCAPED_AGAIN, shapes};
use board_scenario::{Item, Scenario};
use serde_json::json;

use super::{gitleaks, scanned, text};

/// A type whose `n` is an integer.
const COUNTED: &str = r#"{"type": "object", "properties": {"n": {"type": "integer"}}}"#;

/// A board whose HEAD holds `/notes/a` with `value` in its integer field,
/// and that record's bytes.
fn holding(value: &str) -> (Scenario, String) {
    let scenario = Scenario::board();
    let record = json!({"$type": "lr/count/v1", "n": value}).to_string();
    let held = canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes();
    let held = String::from_utf8(held).unwrap();
    let files = [
        (".board/types/lr/count/v1.schema.json", COUNTED),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    (scenario, held)
}

#[test]
fn a_put_warning_on_stderr_in_json_and_for_a_batch_line_shows_each_credential_shape_as_a_star() {
    for (shape, value) in shapes() {
        if ESCAPED_AGAIN.contains(&shape) {
            continue;
        }
        let (scenario, held) = holding(&value);
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        for (arguments, stdin) in [
            (&["put", "/notes/a"][..], held.as_str()),
            (&["--json", "put", "/notes/a"][..], held.as_str()),
            (&["put", "--batch"][..], line.as_str()),
        ] {
            let ran = scanned(
                scenario.workdir(),
                gitleaks(),
                None,
                arguments,
                stdin.as_bytes(),
            );
            let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
            assert_eq!(ran.code, 0, "{shape} {arguments:?}: {stdout}{stderr}");
            assert!(
                !stdout.contains(&value) && !stderr.contains(&value),
                "{shape} {arguments:?}: {stdout}{stderr}"
            );
            let warned = if arguments[0] == "--json" {
                &stdout
            } else {
                &stderr
            };
            assert!(
                warned.contains("board::record::invalid") && warned.contains('*'),
                "{shape} {arguments:?}: {stdout}{stderr}"
            );
        }
    }
}

/// The schema Board files warned writes' tasks with.
const TASK_V3: &str = include_str!("../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// A GitLab trigger token, made for this run, with its prefix split so no
/// file holds it whole.
fn trigger_token() -> String {
    format!(
        "{}{}",
        ["glp", "tt-"].concat(),
        board_scenario::credentials::drawn(board_scenario::credentials::HEX, 40)
    )
}

#[test]
fn a_warnings_task_path_on_stderr_and_in_json_shows_a_credential_in_the_record_type_as_a_star() {
    let token = trigger_token();
    let scenario = Scenario::board();
    let held = format!(r#"{{"$type":"{token}/x/v1","n":1}}"#);
    let held = canonical_json(&parse_json(held.as_bytes()).unwrap()).into_bytes();
    let held = String::from_utf8(held).unwrap();
    let task = format!("tasks/board-record-unknown-type-{token}-x-v1.md");
    let files = [
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        ("notes/a.json", held.as_str()),
        (
            task.as_str(),
            "---\n$type: \"tasks/task/v3\"\ntitle: \"t\"\nstatus: \"open\"\n---\n",
        ),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    for arguments in [&["put", "/notes/a"][..], &["--json", "put", "/notes/a"][..]] {
        let ran = scanned(
            scenario.workdir(),
            gitleaks(),
            None,
            arguments,
            held.as_bytes(),
        );
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, 0, "{arguments:?}: {stdout}{stderr}");
        assert!(
            !stdout.contains(&token) && !stderr.contains(&token),
            "{arguments:?}: {stdout}{stderr}"
        );
        let warned = if arguments[0] == "--json" {
            &stdout
        } else {
            &stderr
        };
        assert!(
            warned.contains("board-record-unknown-type-*"),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}

#[test]
fn a_key_a_json_pointer_escapes_is_shown_as_a_star_in_a_warning_and_a_strict_refusal_in_text_and_json()
 {
    let (_, webhook) = (shapes().into_iter())
        .find(|(shape, _)| *shape == "a Slack incoming webhook")
        .unwrap();
    let tail = webhook.rsplit('/').next().unwrap().to_owned();
    let scenario = Scenario::board();
    let mut record = serde_json::Map::new();
    record.insert("$type".to_owned(), json!("lr/count/v1"));
    record.insert(webhook.clone(), json!("x"));
    let held =
        String::from_utf8(canonical_json(&serde_json::Value::Object(record)).into_bytes()).unwrap();
    let files = [
        (
            ".board/types/lr/count/v1.schema.json",
            r#"{"type": "object", "properties": {"$type": {"type": "string"}}, "additionalProperties": {"type": "integer"}}"#,
        ),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    for arguments in [
        &["put", "--strict", "/notes/a"][..],
        &["--json", "put", "--strict", "/notes/a"][..],
        &["put", "/notes/a"][..],
        &["--json", "put", "/notes/a"][..],
    ] {
        let ran = scanned(
            scenario.workdir(),
            gitleaks(),
            None,
            arguments,
            held.as_bytes(),
        );
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        let strict = arguments.contains(&"--strict");
        assert_eq!(
            ran.code,
            u8::from(strict),
            "{arguments:?}: {stdout}{stderr}"
        );
        assert!(
            stdout.contains("board::record::invalid") || stderr.contains("board::record::invalid"),
            "{arguments:?}: {stdout}{stderr}"
        );
        assert!(
            !stdout.contains(&tail) && !stderr.contains(&tail),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}

/// Board 0.2.0's refusal of a put of a record whose `$type`, which names
/// no schema, holds a GitLab trigger token, on stderr and in `--json`.
const REFUSED_IN_0_2_0: &str = "error: the record for /notes/a is refused: no schema for *x/v1 at .board/types/*x/v1.schema.json
  help:  add the type's schema at `.board/types/*x/v1.schema.json`, or fix `$type`
  code:  board::record::unknown_type
";
const REFUSED_IN_0_2_0_JSON: &str = r#"{"schema":"board/failure/v1","code":"board::record::unknown_type","message":"the record for /notes/a is refused: no schema for *x/v1 at .board/types/*x/v1.schema.json","fields":{"path":"/notes/a","schema":".board/types/*x/v1.schema.json"},"recovery":{"kind":"hint","text":"add the type's schema at `.board/types/*x/v1.schema.json`, or fix `$type`"}}
"#;

#[test]
fn a_put_whose_new_task_path_would_hold_a_credential_from_the_record_type_is_refused_byte_for_byte_as_in_board_0_2_0()
 {
    let token = trigger_token();
    let sent = format!(r#"{{"$type":"{token}/x/v1","n":1}}"#);
    let canonical = canonical_json(&parse_json(sent.as_bytes()).unwrap()).into_bytes();
    let canonical = String::from_utf8(canonical).unwrap();
    // HEAD holds the record as the put writes it, so the scan of the
    // record finds nothing new; holds it on one line, so the put adds the
    // line that holds the token; or does not hold it.
    for (case, held) in [Some(canonical.as_str()), Some(sent.as_str()), None]
        .into_iter()
        .enumerate()
    {
        let scenario = Scenario::board();
        let mut files = vec![(".board/types/tasks/task/v3.schema.json", TASK_V3)];
        files.extend(held.map(|held| ("notes/a.json", held)));
        for (at, text) in &files {
            scenario.write(at, Item::File(text));
        }
        scenario.commit(&files);
        scenario.identified();
        for (arguments, stdout, stderr) in [
            (&["put", "/notes/a"][..], "", REFUSED_IN_0_2_0),
            (
                &["--json", "put", "/notes/a"][..],
                REFUSED_IN_0_2_0_JSON,
                "",
            ),
        ] {
            let ran = scanned(
                scenario.workdir(),
                gitleaks(),
                None,
                arguments,
                sent.as_bytes(),
            );
            assert_eq!(
                (
                    ran.code,
                    text(&ran.stdout).as_str(),
                    text(&ran.stderr).as_str()
                ),
                (1, stdout, stderr),
                "case {case} {arguments:?}"
            );
        }
        assert!(!scenario.workdir().join("tasks").exists());
    }
}
