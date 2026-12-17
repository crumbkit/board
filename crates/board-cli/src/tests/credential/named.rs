//! A property name that holds a key before a full stop, a comma or another
//! punctuation mark, which gitleaks reports only in the copy of a text with
//! blanks for punctuation: the fault at that name prints its place and its
//! fix as `*`, the record's other faults print whole, and the smallest input
//! prints the name as `*`, in a strict put, a batch and a warned put, text
//! and `--json`.

use serde_json::{Value, json};

use super::straddled::shows_no_part;
use super::{swept_run, uncommitted};
use board_scenario::Item;
use board_scenario::credentials::stripe;

/// The marks after the key that gitleaks's stripe rule does not take as
/// the key's end.
const MARKS: [&str; 5] = [".", ",", "!", ")", ">"];

/// Whether `shown` holds the line for `/z`'s fault, in text or escaped
/// inside a JSON string.
fn lists_z(shown: &str) -> bool {
    shown.contains(r#"at "/z": "big" is a string; give an integer"#)
        || shown.contains(r#"at \"/z\": \"big\" is a string; give an integer"#)
}

#[test]
fn a_property_name_whose_key_ends_with_a_mark_stars_only_its_own_fault() {
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/named/v1.schema.json",
        Item::File(
            &json!({
                "type": "object",
                "properties": {"$type": {"type": "string"}, "z": {"type": "integer"}},
                "additionalProperties": {"type": "integer"}
            })
            .to_string(),
        ),
    );
    let plugins = scenario.workdir().join("../plugins");
    for (at, mark) in MARKS.iter().enumerate() {
        let key = stripe();
        let tail = &key["sk_live_".len()..];
        let record = json!({"$type": "lr/named/v1", format!("{key}{mark}"): "x", "z": "big"});
        let strict = |path: &str| {
            format!(
                "{}\n",
                json!({"path": path, "record": record, "strict": true})
            )
        };
        let warned = |path: &str| format!("{}\n", json!({"path": path, "record": record}));
        let (a, b) = (format!("/n/s{at}"), format!("/n/w{at}"));
        let (c, d) = (format!("/n/bs{at}"), format!("/n/bw{at}"));
        let text = record.to_string();
        let runs: [(&[&str], String, u8); 8] = [
            (&["put", "--strict", &a], text.clone(), 1),
            (&["--json", "put", "--strict", &a], text.clone(), 1),
            (&["put", "--batch"], strict(&c), 1),
            (&["--json", "put", "--batch"], strict(&c), 1),
            (&["put", &b], text.clone(), 0),
            (&["--json", "put", &format!("{b}j")], text.clone(), 0),
            (&["put", "--batch"], warned(&d), 0),
            (&["--json", "put", "--batch"], warned(&format!("{d}j")), 0),
        ];
        // Every mark in a strict put, and every kind of put for the first.
        let kinds = if at == 0 { runs.len() } else { 1 };
        for (arguments, stdin, expected) in runs.into_iter().take(kinds) {
            let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, &stdin);
            let shown = format!("{stdout}{stderr}");
            let at = format!("{mark} {arguments:?}");
            assert_eq!(code, expected, "{at}: {shown}");
            shows_no_part(&shown, tail, &at);
            if expected == 1 {
                // The plain fault still prints whole.
                assert!(lists_z(&shown), "{at}: {shown}");
            }
            if arguments[0] == "--json" && expected == 1 {
                assert!(stdout.contains(r#""pointer":"/z""#), "{at}: {stdout}");
            }
        }
    }
}

#[test]
fn a_required_property_name_whose_key_ends_with_a_full_stop_prints_as_a_star_in_the_smallest_input()
{
    let key = stripe();
    let tail = &key["sk_live_".len()..];
    let name = format!("a {key}. b");
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/named/v1.schema.json",
        Item::File(
            &json!({
                "type": "object",
                "required": [name, "size"],
                "properties": {
                    "$type": {"type": "string"},
                    name.clone(): {"type": "string"},
                    "size": {"type": "integer"}
                }
            })
            .to_string(),
        ),
    );
    let plugins = scenario.workdir().join("../plugins");
    let record = json!({"$type": "lr/named/v1", "size": "big"}).to_string();
    let line = format!(
        "{}\n",
        json!({"path": "/n/b", "record": serde_json::from_str::<Value>(&record).unwrap(), "strict": true})
    );
    for (arguments, stdin) in [
        (&["put", "--strict", "/n/a"][..], &record),
        (&["--json", "put", "--strict", "/n/a"][..], &record),
        (&["put", "--batch"][..], &line),
        (&["--json", "put", "--batch"][..], &line),
    ] {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, stdin);
        let shown = format!("{stdout}{stderr}");
        assert_eq!(code, 1, "{arguments:?}: {shown}");
        shows_no_part(&shown, tail, &format!("{arguments:?}"));
        assert!(
            shown.contains(r#"at "/size": "big" is a string; give an integer"#)
                || shown.contains(r#"at \"/size\": \"big\" is a string; give an integer"#),
            "{arguments:?}: {shown}"
        );
        // The smallest input still prints, with the name as `*`.
        assert!(
            shown.contains(r#"smallest input: {"*":"<*>","size":0}"#)
                || shown.contains(r#"smallest input: {\"*\":\"<*>\",\"size\":0}"#),
            "{arguments:?}: {shown}"
        );
    }
}
