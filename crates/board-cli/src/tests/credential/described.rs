//! A fault that quotes a property's description, such as a missing
//! required property or a value of the wrong type, still names the
//! property and the type when the description holds a key: the fault
//! prints without the description, as Board 0.2.0 printed it, and only a
//! fault whose own words hold the key prints as `*`.

use serde_json::{Value, json};

use super::straddled::{installed, shows_no_part};
use super::{aws_key, swept_run, uncommitted};
use board_scenario::credentials::stripe;
use board_scenario::{Item, Scenario};

/// A schema that requires `title` and `size`, each described as
/// `described`, `size` an integer.
fn schema(described: &str) -> Value {
    json!({
        "type": "object",
        "required": ["title", "size"],
        "properties": {
            "title": {"type": "string", "description": described},
            "size": {"type": "integer", "description": described}
        }
    })
}

/// A board whose type `lr/described/v1` is [`schema`] of `described`, and
/// which enables the installed plugin `said`, whose capability `go` takes
/// the same input; and the folder of installed plugins.
fn described_board(described: &str) -> (Scenario, Scenario) {
    let scenario = uncommitted();
    scenario
        .write(
            ".board/board.json",
            Item::File(
                r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["said"]}"#,
            ),
        )
        .write(
            ".board/types/lr/described/v1.schema.json",
            Item::File(&schema(described).to_string()),
        );
    let data = installed(
        "said",
        &json!({
            "name": "go",
            "description": "Said.",
            "inputSchema": schema(described),
            "outputSchema": {"type": "object"}
        }),
    );
    (scenario, data)
}

#[test]
fn a_fault_whose_description_holds_a_key_still_names_the_property_in_put_and_call() {
    let key = aws_key();
    let (scenario, data) = described_board(&format!("Holds aws_access_key_id = {key} here."));
    let plugins = data.workdir().join("plugins");
    let record = json!({"$type": "lr/described/v1", "size": "big"}).to_string();
    let input = json!({"size": "big"}).to_string();
    let runs: [(&[&str], &str); 2] = [
        (&["put", "--strict", "/n/a"], &record),
        (&["call", "said.go"], &input),
    ];
    for (arguments, stdin) in runs {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, stdin);
        assert_eq!(code, 1, "{arguments:?}: {stdout}{stderr}");
        shows_no_part(
            &format!("{stdout}{stderr}"),
            &key,
            &format!("{arguments:?}"),
        );
        assert!(
            stderr.contains(r#"at its root: add "title""#),
            "{arguments:?}: {stderr}"
        );
        assert!(
            stderr.contains(r#"at "/size": "big" is a string; give an integer"#),
            "{arguments:?}: {stderr}"
        );
        let json: Vec<&str> = std::iter::once("--json")
            .chain(arguments.iter().copied())
            .collect();
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, &json, stdin);
        assert_eq!(code, 1, "{json:?}: {stdout}{stderr}");
        shows_no_part(&format!("{stdout}{stderr}"), &key, &format!("{json:?}"));
        let document: Value = serde_json::from_str(stdout.trim()).unwrap();
        let fixes: Vec<&str> = (document["fields"]["faults"].as_array().unwrap().iter())
            .filter_map(|fault| fault["fix"].as_str())
            .collect();
        assert_eq!(
            fixes,
            [r#"add "title""#, r#""big" is a string; give an integer"#],
            "{json:?}: {stdout}"
        );
    }
    // Its twin with a plain description prints it.
    let (scenario, data) = described_board("A plain line.");
    let plugins = data.workdir().join("plugins");
    let (code, _, stderr) = swept_run(&scenario, &plugins, &["put", "--strict", "/n/a"], &record);
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.contains(r#"at its root: add "title": A plain line."#),
        "{stderr}"
    );
}

#[test]
fn a_description_whose_key_ends_with_a_full_stop_prints_no_part_of_it() {
    // gitleaks's stripe rule needs a quote, a blank or a line end after the
    // key, so it reports none in `such as <key>.` as written.
    let key = stripe();
    let (scenario, data) = described_board(&format!("A key, such as {key}."));
    let plugins = data.workdir().join("plugins");
    let record = json!({"$type": "lr/described/v1", "size": "big"}).to_string();
    let input = json!({"size": "big"}).to_string();
    let tail = &key["sk_live_".len()..];
    for (arguments, stdin) in [
        (&["put", "--strict", "/n/a"][..], &record),
        (&["--json", "put", "--strict", "/n/a"][..], &record),
        (&["call", "said.go"][..], &input),
        (&["--json", "call", "said.go"][..], &input),
    ] {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, stdin);
        assert_eq!(code, 1, "{arguments:?}: {stdout}{stderr}");
        let shown = format!("{stdout}{stderr}");
        shows_no_part(&shown, tail, &format!("{arguments:?}"));
        // The fault still names the property.
        assert!(
            shown.contains(r#"add \"title\""#) || shown.contains(r#"add "title""#),
            "{arguments:?}: {shown}"
        );
    }
    // Its twin with a plain description prints it.
    let (scenario, data) = described_board("A plain line.");
    let plugins = data.workdir().join("plugins");
    let (code, _, stderr) = swept_run(&scenario, &plugins, &["put", "--strict", "/n/a"], &record);
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.contains(r#"at its root: add "title": A plain line."#),
        "{stderr}"
    );
}

#[test]
fn check_says_why_a_record_is_degraded_without_the_description_of_a_missing_property() {
    // `board check` runs no credential scan, so the reason it keeps for a
    // degraded record names a missing property without its description,
    // as Board 0.2.0 did, whatever the description holds.
    let key = stripe();
    let tail = &key["sk_live_".len()..];
    for described in [format!("A key, such as {key}."), "A plain line.".to_owned()] {
        let (scenario, data) = described_board(&described);
        let plugins = data.workdir().join("plugins");
        let record = json!({"$type": "lr/described/v1", "size": 1}).to_string();
        scenario.write("c/a.json", Item::File(&record));
        for arguments in [
            &["check", "/c", "--all"][..],
            &["--json", "check", "/c", "--all"],
        ] {
            let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, "");
            let shown = format!("{stdout}{stderr}");
            assert_eq!(code, 1, "{arguments:?}: {shown}");
            shows_no_part(&shown, tail, &format!("{arguments:?}"));
            assert!(
                shown.contains(r#"at its root: add "title""#)
                    || shown.contains(r#"at its root: add \"title\""#),
                "{arguments:?}: {shown}"
            );
            assert!(!shown.contains("A plain line"), "{arguments:?}: {shown}");
        }
    }
}
