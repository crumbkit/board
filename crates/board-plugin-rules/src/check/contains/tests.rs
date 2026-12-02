//! What `check` reports for a contains rule over the files it covers.

use serde_json::{Value, json};

use crate::check::check;
use crate::check::tests::recording;

/// A `rules/rule/v2` contains rule on `paths` whose pattern file is
/// `/patterns/gate.txt`, with `each` set when given.
fn rule(paths: &[&str], each: Option<bool>) -> String {
    let mut checker = json!({"check": "contains", "file": "/patterns/gate.txt"});
    if let Some(each) = each {
        checker["each"] = json!(each);
    }
    json!({
        "$type": "rules/rule/v2",
        "requirement": "The gate exists.",
        "purpose": "P.",
        "paths": paths,
        "checker": checker,
    })
    .to_string()
}

/// Two expressions, on lines 1 and 3 of the pattern file.
const GATES: &str = "^disallowed-methods\n\n^\\[lints\\]\n";

/// The one row of `contains` in `output`.
fn row(output: &Value) -> &Value {
    let rows = output["contains"].as_array().expect("check lists contains");
    assert_eq!(rows.len(), 1, "{output}");
    &rows[0]
}

#[test]
fn a_contains_rule_passes_when_some_file_matches_each_expression() {
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt", GATES),
        ("rules/gate.json", &rule(&["conf/*"], None)),
        ("conf/a.toml", "disallowed-methods = []\n"),
        ("conf/b.toml", "[lints]\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    let row = row(&output);
    assert_eq!(row["rule"], "/rules/gate");
    assert_eq!(row["each"], false);
    assert_eq!(row["files"], 2);
    assert_eq!(row["lacking"], json!([]));
    assert_eq!(row["missing"], false);
    let stated: Vec<&Value> = (output["stated"].as_array().unwrap().iter())
        .map(|item| &item["rule"])
        .collect();
    assert!(stated.is_empty(), "{output}");
}

#[test]
fn a_contains_rule_lacks_an_expression_no_file_matches_and_names_its_line() {
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt", GATES),
        ("rules/gate.json", &rule(&["conf/*"], Some(false))),
        ("conf/a.toml", "disallowed-methods = []\n"),
        ("conf/b.toml", "lints = 1\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    let row = row(&output);
    assert_eq!(
        row["lacking"],
        json!([{"line": 3, "files": [], "omitted": null}])
    );
    assert!(!output.to_string().contains("lints\\\\]"), "{output}");
}

#[test]
fn an_each_rule_passes_when_every_file_matches_every_expression() {
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt", GATES),
        ("rules/gate.json", &rule(&["conf/*"], Some(true))),
        ("conf/a.toml", "disallowed-methods = []\n[lints]\n"),
        ("conf/b.toml", "[lints]\ndisallowed-methods = []\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    assert_eq!(row(&output)["each"], true);
    assert_eq!(row(&output)["lacking"], json!([]));
}

#[test]
fn an_each_rule_lists_each_file_that_lacks_an_expression() {
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt", GATES),
        ("rules/gate.json", &rule(&["conf/*"], Some(true))),
        ("conf/a.toml", "disallowed-methods = []\n[lints]\n"),
        ("conf/b.toml", "[lints]\n"),
        ("conf/c.toml", "nothing\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    assert_eq!(
        row(&output)["lacking"],
        json!([
            {"line": 1, "files": ["/conf/b.toml", "/conf/c.toml"], "omitted": null},
            {"line": 3, "files": ["/conf/c.toml"], "omitted": null},
        ])
    );
}

#[test]
fn an_each_rule_lists_at_most_20_files_for_an_expression_and_counts_the_rest() {
    let mut files: Vec<(String, String)> = (0..25)
        .map(|n| (format!("conf/{n:02}.toml"), "[lints]\n".to_owned()))
        .collect();
    files.push(("patterns/gate.txt".to_owned(), GATES.to_owned()));
    files.push(("rules/gate.json".to_owned(), rule(&["conf/*"], Some(true))));
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let (_scenario, host) = recording(&files);
    let output = check(&host, &json!({})).unwrap();
    let lacking = &row(&output)["lacking"];
    assert_eq!(lacking.as_array().unwrap().len(), 1, "{output}");
    assert_eq!(lacking[0]["files"].as_array().unwrap().len(), 20);
    assert_eq!(lacking[0]["files"][0], "/conf/00.toml");
    assert_eq!(lacking[0]["omitted"], 5);
}

#[test]
fn a_contains_rule_whose_paths_reach_no_file_reads_missing_and_its_twin_with_a_file_passes() {
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt", "^gate$\n"),
        ("rules/gate.json", &rule(&["clippy.toml"], None)),
        ("other.toml", "gate\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    assert_eq!(row(&output)["missing"], true);
    assert_eq!(row(&output)["files"], 0);
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt", "^gate$\n"),
        ("rules/gate.json", &rule(&["clippy.toml"], None)),
        ("clippy.toml", "gate\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    assert_eq!(row(&output)["missing"], false);
}

#[test]
fn an_invalid_expression_in_a_contains_rule_fails_the_call_and_a_valid_one_is_answered() {
    let files = |expressions: &str| {
        recording(&[
            ("patterns/gate.txt", expressions),
            ("rules/gate.json", &rule(&["conf/*"], None)),
            ("conf/a.toml", "closed\n"),
        ])
    };
    let (_scenario, host) = files("fine\n[unclosed\n");
    let refused = check(&host, &json!({})).unwrap_err();
    assert_eq!(
        refused.code, "rules::pattern::invalid",
        "{}",
        refused.message
    );
    assert_eq!(refused.fields["line"], 2);
    let (_scenario, host) = files("closed\n");
    assert_eq!(check(&host, &json!({})).unwrap()["passed"], true);
}

#[test]
fn a_contains_pattern_file_board_cannot_read_fails_the_call_and_a_written_one_is_answered() {
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt/inner.txt", "gate\n"),
        ("rules/gate.json", &rule(&["conf/*"], None)),
        ("conf/a.toml", "gate\n"),
    ]);
    let refused = check(&host, &json!({})).unwrap_err();
    assert_eq!(
        refused.code, "rules::checker::unreadable",
        "{}",
        refused.message
    );
    let (_scenario, host) = recording(&[
        ("patterns/gate.txt", "gate\n"),
        ("rules/gate.json", &rule(&["conf/*"], None)),
        ("conf/a.toml", "gate\n"),
    ]);
    assert_eq!(check(&host, &json!({})).unwrap()["passed"], true);
}
