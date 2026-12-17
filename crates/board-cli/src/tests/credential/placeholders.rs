//! A placeholder of the smallest input prints schema text in angle
//! brackets: a description, a property's name, or a `pattern`'s fixed
//! start. gitleaks rules such as stripe-access-token and generic-api-key
//! need a quote, a space, `;` or a line end after a key, and `>` or `<` is
//! none of these, so the scan reads each part of a placeholder without
//! its brackets, and a placeholder whose part held a key prints as `<*>`.
//! A placeholder masked once is not a fault the scan cut, so the refusal
//! still lists every fault where it is.

use serde_json::{Value, json};

use super::straddled::{installed, piped, shows_no_part};
use super::{api_key, github_token, swept_run, uncommitted};
use board_scenario::credentials::stripe as stripe_key;
use board_scenario::{Item, Scenario};

/// Where a schema puts the text a placeholder quotes.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// The description of the free string `s`.
    Described,
    /// The name of a required free string with no description.
    Named,
    /// The fixed start of the `pattern` of the free string `s`.
    Prefixed,
}

/// A schema that requires the object `o`, so the example pipes its input,
/// and a free string whose placeholder quotes `text` from `place`.
fn schema(place: Place, text: &str) -> Value {
    let (name, string) = match place {
        Place::Described => ("s", json!({"type": "string", "description": text})),
        Place::Named => (text, json!({"type": "string"})),
        Place::Prefixed => (
            "s",
            json!({"type": "string", "pattern": format!("^{text}")}),
        ),
    };
    json!({
        "type": "object",
        "required": ["o", name],
        "properties": {"o": {"type": "object"}, name: string}
    })
}

/// The smallest input of [`schema`] as Board builds it from plain `text`.
fn smallest(place: Place, text: &str) -> Value {
    match place {
        Place::Described => json!({"o": {}, "s": format!("<{text}>")}),
        Place::Named => json!({"o": {}, text: format!("<{text}>")}),
        Place::Prefixed => json!({"o": {}, "s": format!("{text}<s>")}),
    }
}

/// A board whose type `lr/ph/v1` is `input`, and which enables the
/// installed plugin `ph`, whose capability `go` takes `input`; and the
/// folder of installed plugins.
fn placeholder_board(input: &Value) -> (Scenario, Scenario) {
    let scenario = uncommitted();
    scenario
        .write(
            ".board/board.json",
            Item::File(
                r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["ph"]}"#,
            ),
        )
        .write(
            ".board/types/lr/ph/v1.schema.json",
            Item::File(&input.to_string()),
        );
    let data = installed(
        "ph",
        &json!({
            "name": "go",
            "description": "Go.",
            "inputSchema": input,
            "outputSchema": {"type": "object"}
        }),
    );
    (scenario, data)
}

/// The smallest input that each refusal of an empty record or input
/// prints, in put, call, each with `--json`, and the piped example of
/// `-h`, as text, after asserting that none of them prints any 8
/// characters of `key` in a row. A refusal's own scan may take a quote
/// with a key it masks in a property's name, so the text is not always
/// JSON; the `-h` example always is.
fn printed_smallest(input: &Value, key: &str) -> Vec<(String, String)> {
    let (scenario, data) = placeholder_board(input);
    let plugins = data.workdir().join("plugins");
    let record = json!({"$type": "lr/ph/v1"}).to_string();
    let mut printed = Vec::new();
    let runs: [(&[&str], &str); 4] = [
        (&["put", "--strict", "/n/a"], &record),
        (&["--json", "put", "--strict", "/n/a"], &record),
        (&["call", "ph.go"], "{}"),
        (&["--json", "call", "ph.go"], "{}"),
    ];
    for (arguments, stdin) in runs {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, stdin);
        let shown = format!("{stdout}{stderr}");
        assert_ne!(code, 0, "{arguments:?}: {shown}");
        shows_no_part(&shown, key, &format!("{arguments:?}"));
        // A JSON refusal prints the smallest input at the end of its
        // message.
        let said = match serde_json::from_str::<Value>(stdout.trim()) {
            Ok(document) => document["message"].as_str().unwrap_or_default().to_owned(),
            Err(_) => shown.clone(),
        };
        let line = (said.split("smallest input: ").nth(1))
            .and_then(|rest| rest.lines().next())
            .unwrap_or_else(|| panic!("{arguments:?} prints no smallest input: {shown}"));
        printed.push((format!("{arguments:?}"), line.to_owned()));
    }
    let (code, help, stderr) = swept_run(&scenario, &plugins, &["call", "ph.go", "-h"], "");
    assert_eq!(code, 0, "{help}{stderr}");
    let example = (help.lines())
        .find(|line| line.trim_start().starts_with("echo '"))
        .unwrap_or_else(|| panic!("no piped example in {help}"));
    shows_no_part(example, key, "-h");
    printed.push(("-h".to_owned(), piped(&help).to_string()));
    printed
}

#[test]
fn a_key_that_a_placeholder_quotes_from_a_description_a_name_or_a_pattern_prints_as_a_star() {
    let stripe = stripe_key();
    let api = api_key();
    for place in [Place::Described, Place::Named, Place::Prefixed] {
        let texts = match place {
            Place::Described => [
                (format!("The token {stripe}"), stripe.clone()),
                (format!("api_key={api}"), api.clone()),
            ],
            Place::Named => [
                (stripe.clone(), stripe.clone()),
                (format!("api_key={api}"), api.clone()),
            ],
            Place::Prefixed => [
                (stripe.clone(), stripe.clone()),
                (format!("api_key:{api}"), api.clone()),
            ],
        };
        for (text, key) in texts {
            for (at, line) in printed_smallest(&schema(place, &text), &key) {
                let masked = match place {
                    Place::Named => r#""<*>""#,
                    Place::Described | Place::Prefixed => r#""s":"<*>""#,
                };
                assert!(line.contains(masked), "{place:?} {at}: {line}");
            }
        }
    }
}

#[test]
fn a_plain_description_name_or_pattern_prints_in_its_placeholder_as_before() {
    for (place, text) in [
        (Place::Described, "The token plainvalue"),
        (Place::Named, "plainname"),
        (Place::Prefixed, "plain_"),
    ] {
        for (at, line) in printed_smallest(&schema(place, text), "unused-key-text") {
            let value: Value =
                serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
            assert_eq!(value, smallest(place, text), "{place:?} {at}");
        }
    }
}

#[test]
fn a_description_whose_cut_falls_inside_a_key_prints_no_part_of_it() {
    const LEAD: &str = "The token that the store reads for the plugin is ";
    let key = stripe_key();
    let start = LEAD.chars().count();
    assert!(start < 79 && start + key.len() > 80, "{start}");
    let input = schema(Place::Described, &format!("{LEAD}{key}"));
    for (at, line) in printed_smallest(&input, &key) {
        assert!(line.contains(r#""s":"<*>""#), "{at}: {line}");
    }
}

#[test]
fn a_key_that_ends_where_a_placeholder_stops_reading_prints_no_part_of_it() {
    // A placeholder reads 320 characters of a description or a name. With
    // the blanks before it, the key's last character is the 321st.
    let key = github_token();
    let blanks = " ".repeat(320 - (key.chars().count() - 1));
    for place in [Place::Described, Place::Named] {
        let text = format!("{blanks}{key} more words");
        for (at, line) in printed_smallest(&schema(place, &text), &key) {
            assert!(!line.contains(&key[..8]), "{place:?} {at}: {line}");
        }
    }
}

/// A type that requires the object `o`, whose free string `inner` is
/// described by `described`, and the string `title`.
fn past_cut(described: &str) -> Value {
    json!({
        "type": "object",
        "required": ["o", "title"],
        "properties": {
            "title": {"type": "string"},
            "o": {
                "type": "object",
                "required": ["inner"],
                "properties": {"inner": {"type": "string", "description": described}}
            }
        }
    })
}

#[test]
fn a_key_past_a_placeholders_cut_is_masked_and_the_refusal_still_lists_every_fault_where_it_is() {
    let token = github_token();
    let words = "w".repeat(100);
    for (described, secret) in [
        (format!("{words} {token}"), Some(&token)),
        (format!("{words} plain"), None),
    ] {
        let (scenario, data) = placeholder_board(&past_cut(&described));
        let plugins = data.workdir().join("plugins");
        let record = json!({"$type": "lr/ph/v1", "title": 5}).to_string();
        let put = ["put", "--strict", "/n/a"];
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, &put, &record);
        let shown = format!("{stdout}{stderr}");
        assert_eq!(code, 1, "{shown}");
        assert!(
            stderr.contains("fails its schema in 2 places:"),
            "{described}: {stderr}"
        );
        assert!(stderr.contains(r#"at its root: add "o""#), "{stderr}");
        assert!(stderr.contains(r#"at "/title": "#), "{stderr}");
        assert!(!stderr.contains(r#"at "*""#), "{stderr}");
        let json = ["--json", "put", "--strict", "/n/a"];
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, &json, &record);
        assert_eq!(code, 1, "{stdout}{stderr}");
        let document: Value = serde_json::from_str(stdout.trim()).unwrap();
        let faults = document["fields"]["faults"].as_array().unwrap();
        let pointers: Vec<&str> = (faults.iter())
            .map(|fault| fault["pointer"].as_str().unwrap())
            .collect();
        assert_eq!(pointers, ["", "/title"], "{stdout}");
        assert_eq!(document["fields"]["pointer"], json!(""), "{stdout}");
        if let Some(secret) = secret {
            shows_no_part(&shown, secret, "put");
            shows_no_part(&format!("{stdout}{stderr}"), secret, "put --json");
        }
    }
}
