//! The work `evaluate` asks of Board, and what it finds in a part.

use serde_json::json;

use super::*;
use crate::check::tests::{Call, recording};

fn control(rule: &Value) -> String {
    json!({"$type": "controls/control/v1", "requirement": "R.", "purpose": "P.", "rule": rule})
        .to_string()
}

#[test]
fn evaluate_reads_every_rule_file_once_in_one_get_each_call_and_none_without_one() {
    let names =
        control(&json!({"check": "pattern", "file": "/private/names.txt", "quote": "match-only"}));
    let again =
        control(&json!({"check": "pattern", "file": "/private/names.txt", "quote": "pattern"}));
    let short = control(&json!({"check": "budget", "unit": "words", "max": 3}));
    let (_scenario, host) = recording(&[
        ("controls/names.json", &names),
        ("controls/again.json", &again),
        ("controls/short.json", &short),
        ("private/names.txt", "acme\n"),
    ]);
    let parts = json!({"a": "acme", "b": "fine"});
    let given = json!({"rules": ["/controls/short"], "parts": parts});
    evaluate(&host, &given).unwrap();
    assert_eq!(host.resolved(), []);
    let given = json!({"rules": ["/controls/names", "/controls/again"], "parts": parts});
    let output = evaluate(&host, &given).unwrap();
    assert_eq!(
        host.resolved(),
        [Call::GetEach(vec!["/private/names.txt".to_owned()])]
    );
    assert_eq!(output["passed"], false);
}

#[test]
fn evaluate_reads_every_line_of_a_part_fenced_code_included() {
    let names =
        control(&json!({"check": "pattern", "file": "/private/names.txt", "quote": "match-only"}));
    let (_scenario, host) = recording(&[
        ("controls/names.json", &names),
        ("private/names.txt", "acme\n"),
    ]);
    let parts = json!({"pr.body": "intro\n```\nacme\n```\n", "other": "intro\n"});
    let given = json!({"rules": ["/controls/names"], "parts": parts});
    let output = evaluate(&host, &given).unwrap();
    let found: Vec<(&Value, &Value, &Value)> = (output["results"].as_array().unwrap().iter())
        .map(|result| (&result["part"], &result["status"], &result["findings"]))
        .collect();
    assert_eq!(
        found,
        [
            (&json!("other"), &json!("passed"), &json!([])),
            (
                &json!("pr.body"),
                &json!("failed"),
                &json!([{"text": "acme", "line": 3, "pattern": null, "rewrite": null}])
            ),
        ]
    );
}

#[test]
fn evaluate_states_a_zero_rule_for_each_part_and_calls_no_plugin() {
    let rule = json!({
        "$type": "rules/rule/v1",
        "requirement": "Delete the old path once nothing uses it.",
        "purpose": "P.",
        "checker": {"check": "zero", "suite": "/suites/old-path-users", "measures": ["remaining"]},
    })
    .to_string();
    let (_scenario, host) = recording(&[("rules/old-path.json", &rule)]);
    let given = json!({"rules": ["/rules/old-path"], "parts": {"pr.body": "remaining 3"}});
    let output = evaluate(&host, &given).unwrap();
    assert_eq!(output["passed"], true);
    assert_eq!(
        (
            &output["results"][0]["checker"],
            &output["results"][0]["status"]
        ),
        (&json!("zero"), &json!("stated"))
    );
    assert_eq!(host.resolved(), []);
}

/// A `rules/rule/v2` record holding `checker`.
fn v2(checker: &Value) -> String {
    json!({"$type": "rules/rule/v2", "requirement": "R.", "purpose": "P.", "checker": checker})
        .to_string()
}

#[test]
fn evaluate_fails_a_part_that_lacks_a_contains_expression_and_passes_one_that_has_them_all() {
    let rule = v2(&json!({"check": "contains", "file": "/patterns/sections.txt", "each": true}));
    let (_scenario, host) = recording(&[
        ("rules/sections.json", &rule),
        ("patterns/sections.txt", "^## Summary$\n^## Tests$\n"),
    ]);
    let parts = json!({"full": "## Summary\n\n## Tests\n", "short": "## Summary\n"});
    let given = json!({"rules": ["/rules/sections"], "parts": parts});
    let output = evaluate(&host, &given).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    let found: Vec<(&Value, &Value, &Value, &Value)> =
        (output["results"].as_array().unwrap().iter())
            .map(|result| {
                (
                    &result["part"],
                    &result["checker"],
                    &result["status"],
                    &result["findings"],
                )
            })
            .collect();
    assert_eq!(
        found,
        [
            (
                &json!("full"),
                &json!("contains"),
                &json!("passed"),
                &json!([])
            ),
            (
                &json!("short"),
                &json!("contains"),
                &json!("failed"),
                &json!([{
                    "text": "no line matches line 2 of /patterns/sections.txt",
                    "line": null,
                    "pattern": null,
                    "rewrite": null,
                }])
            ),
        ]
    );
}

#[test]
fn evaluate_counts_a_lines_budget_in_lines_and_its_words_twin_in_words() {
    for (unit, used, status) in [("lines", 3, "failed"), ("words", 2, "passed")] {
        let rule = v2(&json!({"check": "budget", "unit": unit, "max": 2}));
        let (_scenario, host) = recording(&[("rules/short.json", &rule)]);
        let given = json!({"rules": ["/rules/short"], "parts": {"body": "one\n\ntwo\n"}});
        let output = evaluate(&host, &given).unwrap();
        let result = &output["results"][0];
        assert_eq!(
            (&result["used"], &result["status"]),
            (&json!(used), &json!(status)),
            "{unit}"
        );
        if status == "failed" {
            assert_eq!(
                result["findings"][0]["text"],
                "3 lines, more than the 2 allowed"
            );
        }
    }
}
