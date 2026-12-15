//! The property names a fault lists, in what it says to drop, add or
//! give and what the record's type takes, print quoted and escaped as the
//! pointer prints, so a name that a synced record or a mount carries can
//! forge no fault, `help:` or `code:` line. A fault whose line the
//! credential scan changed prints its fix as `*`, so a key gitleaks finds
//! where it cannot place it, such as one written as `\u` escapes, never
//! prints whole.

use std::fmt::Write as _;

use serde_json::Value;

use super::{aws_key, random, swept_board, swept_run};
use board_scenario::Item;

/// Names that would read as another fault, a `help:` or `code:` line, or
/// hide the text after them, printed raw.
fn forging_names() -> [&'static str; 5] {
    [
        "x`; at \"/title\": 42 is a number; give a string; `y",
        "a\n  help:  forged\n  code:  board::forged",
        "a\u{1b}[2Kb",
        "a\u{202e}b",
        "a`b",
    ]
}

/// Asserts that `shown`, a run's stdout and stderr, prints the fault for
/// `name` quoted and escaped, and no line it could forge.
fn forges_nothing(shown: &str, name: &str, at: &str) {
    assert!(!shown.contains("at \"/title\""), "{at}: {shown}");
    assert!(
        !(shown.lines()).any(|line| line.contains("help:  forged") && !line.contains("drop ")),
        "{at}: {shown}"
    );
    assert!(!shown.contains('\u{1b}'), "{at}: {shown}");
    assert!(!shown.contains('\u{202e}'), "{at}: {shown}");
    assert!(!shown.contains("drop `"), "{at}: {shown}");
    let quoted = format!("drop {name:?}");
    let in_json = serde_json::to_string(&quoted).unwrap();
    let in_json = &in_json[1..in_json.len() - 1];
    assert!(
        shown.contains(&quoted) || shown.contains(in_json),
        "{at}: no {quoted}: {shown}"
    );
}

#[test]
fn a_listed_name_prints_quoted_and_escaped_and_forges_no_fault_help_or_code_line() {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    for (at, name) in forging_names().iter().enumerate() {
        let record = serde_json::json!({"$type": "lr/named/v1", "o": {*name: 1}}).to_string();
        for json in [false, true] {
            let mut arguments = vec!["put", "--strict", "/n/a"];
            if json {
                arguments.insert(0, "--json");
            }
            let (code, stdout, stderr) = swept_run(&scenario, &plugins, &arguments, &record);
            assert_eq!(code, 1, "{stdout}{stderr}");
            let shown = format!("{stdout}{stderr}");
            forges_nothing(&shown, name, &format!("put {name:?}, json {json}"));
            if json {
                let document: Value = serde_json::from_str(stdout.trim()).unwrap();
                let fix = document["fields"]["faults"][0]["fix"].as_str().unwrap();
                assert_eq!(fix, format!("drop {name:?}; it takes \"k\""), "{stdout}");
            } else {
                let starting =
                    |head: &str| stderr.lines().filter(|line| line.starts_with(head)).count();
                assert_eq!(starting("  help:  "), 1, "{stderr}");
                assert_eq!(starting("  code:  "), 1, "{stderr}");
                let known = ["  smallest input: ", "  help:  ", "  code:  "];
                for line in stderr.lines().skip(1) {
                    assert!(known.iter().any(|head| line.starts_with(head)), "{stderr}");
                }
            }
        }
        let one = serde_json::json!({"$type": "lr/named/v1", "o": {*name: 1}});
        scenario.write(&format!("c/{at}.json"), Item::File(&one.to_string()));
    }
    for arguments in [
        &["check", "/c", "--all"][..],
        &["--json", "check", "/c", "--all"],
    ] {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, "");
        let shown = format!("{stdout}{stderr}");
        assert_eq!(code, 1, "{arguments:?}: {shown}");
        for name in forging_names() {
            forges_nothing(&shown, name, &format!("{arguments:?} {name:?}"));
        }
    }
}

/// A Stripe key that gitleaks's stripe-access-token rule flags, made for
/// this run.
fn stripe_key() -> String {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    format!("{}{}", ["sk", "_live_"].concat(), random(alphabet, 24))
}

/// `text` with each character written as a `\u` escape, as a property
/// name may hold it.
fn u_escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut escaped, character| {
        let _ = write!(escaped, "\\u{:04x}", u32::from(character));
        escaped
    })
}

/// The texts no output may hold for `key`: the part after its prefix as
/// it is, as `\u` escapes, and as `\u` escapes with each backslash
/// doubled, as a debug quote prints them.
fn hidden(key: &str, prefix: usize) -> [String; 3] {
    let tail = &key[prefix..];
    let escaped = u_escaped(tail);
    [
        tail.to_owned(),
        escaped.clone(),
        escaped.replace('\\', "\\\\"),
    ]
}

#[test]
fn a_key_written_as_u_escapes_in_a_property_name_prints_in_no_refusal_or_check() {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    let keys = [(aws_key(), 4), (stripe_key(), 8)];
    for (at, (key, prefix)) in keys.iter().enumerate() {
        let name = u_escaped(key);
        let hidden = hidden(key, *prefix);
        // As a name `o` does not take, and as a top-level name whose
        // value is not a string, where the name is the pointer.
        let records = [
            serde_json::json!({"$type": "lr/named/v1", "o": {name.clone(): 1}}),
            serde_json::json!({"$type": "lr/named/v1", name.clone(): 1}),
        ];
        for (each, record) in records.iter().enumerate() {
            for json in [false, true] {
                let mut arguments = vec!["put", "--strict", "/n/a"];
                if json {
                    arguments.insert(0, "--json");
                }
                let (code, stdout, stderr) =
                    swept_run(&scenario, &plugins, &arguments, &record.to_string());
                let shown = format!("{stdout}{stderr}");
                assert_eq!(code, 1, "{shown}");
                assert!(shown.contains("board::record::invalid"), "{shown}");
                for part in &hidden {
                    assert!(
                        !shown.contains(part.as_str()),
                        "put {each} json {json}: {shown}"
                    );
                }
                if json {
                    super::json_holds_faults_and_no(&stdout, &hidden[1], "put");
                    super::json_holds_faults_and_no(&stdout, &hidden[0], "put");
                }
            }
            scenario.write(
                &format!("c/{at}-{each}.json"),
                Item::File(&record.to_string()),
            );
        }
    }
    for arguments in [
        &["check", "/c", "--all"][..],
        &["--json", "check", "/c", "--all"],
    ] {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, "");
        let shown = format!("{stdout}{stderr}");
        assert_eq!(code, 1, "{arguments:?}: {shown}");
        for (key, prefix) in &keys {
            for part in hidden(key, *prefix) {
                assert!(!shown.contains(part.as_str()), "{arguments:?}: {shown}");
            }
        }
    }
}
