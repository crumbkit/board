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
