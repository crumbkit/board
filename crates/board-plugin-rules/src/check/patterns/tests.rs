//! What `check` reports for a pattern rule over the files it covers.

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use crate::check::check;
use crate::check::tests::{Call, recording};

/// A rule on `paths` whose checker reads `/patterns/lines.txt`, quoting as
/// `quote` says.
fn rule(paths: &[&str], quote: &str) -> String {
    json!({
        "$type": "rules/rule/v1",
        "requirement": "Cite code by path, never by line.",
        "purpose": "P.",
        "paths": paths,
        "checker": {"check": "pattern", "file": "/patterns/lines.txt", "quote": quote},
    })
    .to_string()
}

const CITATION: &str = r"\w+\.rs:\d+";

/// The one row of `patterns` in `output`.
fn row(output: &Value) -> &Value {
    let rows = output["patterns"].as_array().expect("check lists patterns");
    assert_eq!(rows.len(), 1, "{output}");
    &rows[0]
}

#[test]
fn a_citation_outside_a_fence_in_a_markdown_file_is_reported_with_its_file_line_and_text() {
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.md", "# A\n\nSee main.rs:273 for it.\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    let row = row(&output);
    assert_eq!(row["rule"], "/rules/lines");
    assert_eq!(row["files"], 1);
    assert_eq!(
        row["findings"],
        json!([{"file": "/docs/a.md", "line": 3, "text": "main.rs:273"}])
    );
    assert_eq!(row["omitted"], Value::Null);
    let stated: Vec<&Value> = (output["stated"].as_array().unwrap().iter())
        .map(|item| &item["rule"])
        .collect();
    assert!(stated.is_empty(), "{output}");
}

#[test]
fn a_citation_inside_a_fence_in_a_markdown_file_is_skipped_and_the_check_passes() {
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.md", "# A\n\n```text\nerror at main.rs:273\n```\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    let row = row(&output);
    assert_eq!(row["files"], 1);
    assert_eq!(row["findings"], json!([]));
}

#[test]
fn a_file_that_is_not_markdown_is_matched_on_every_line_fences_included() {
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.txt", "```\nmain.rs:273\n```\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    assert_eq!(
        row(&output)["findings"],
        json!([{"file": "/docs/a.txt", "line": 2, "text": "main.rs:273"}])
    );
}

#[test]
fn a_match_only_rule_never_prints_its_expression_and_a_pattern_rule_does() {
    let files = |quote: &str| {
        recording(&[
            ("patterns/lines.txt", CITATION),
            ("rules/lines.json", &rule(&["docs/*"], quote)),
            ("docs/a.md", "main.rs:273\n"),
        ])
    };
    let (_scenario, host) = files("match-only");
    let output = check(&host, &json!({})).unwrap();
    assert!(!output.to_string().contains(r"\\w+"), "{output}");
    assert_eq!(row(&output)["findings"][0].get("pattern"), None);
    let (_scenario, host) = files("pattern");
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(row(&output)["findings"][0]["pattern"], CITATION);
}

#[test]
fn a_pattern_rule_with_no_paths_stays_stated_and_its_twin_with_paths_is_checked() {
    let applies = json!({
        "$type": "rules/rule/v1",
        "requirement": "R.",
        "purpose": "P.",
        "applies_to": ["/docs/a.md"],
        "checker": {"check": "pattern", "file": "/patterns/lines.txt", "quote": "match-only"},
    })
    .to_string();
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/applies.json", &applies),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.md", "fine\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    let stated: Vec<&Value> = (output["stated"].as_array().unwrap().iter())
        .map(|item| &item["rule"])
        .collect();
    assert_eq!(stated, [&json!("/rules/applies")]);
    assert_eq!(row(&output)["rule"], "/rules/lines");
    assert_eq!(output["passed"], true, "{output}");
}

#[test]
fn findings_past_the_first_20_are_counted_in_omitted_across_files() {
    let many = "main.rs:1\n".repeat(15);
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.md", &many),
        ("docs/b.md", &many),
    ]);
    let output = check(&host, &json!({})).unwrap();
    let row = row(&output);
    assert_eq!(row["files"], 2);
    let findings = row["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 20);
    assert_eq!(findings[0]["file"], "/docs/a.md");
    assert_eq!(findings[19]["file"], "/docs/b.md");
    assert_eq!(findings[19]["line"], 5);
    assert_eq!(row["omitted"], 10);
}

#[test]
fn a_binary_file_is_counted_as_read_and_never_matched() {
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.bin", "main.rs:273\0\n"),
        ("docs/b.md", "main.rs:273\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    let row = row(&output);
    assert_eq!(row["files"], 2);
    assert_eq!(
        row["findings"],
        json!([{"file": "/docs/b.md", "line": 1, "text": "main.rs:273"}])
    );
}

#[test]
fn an_invalid_expression_fails_the_call_and_a_valid_one_is_answered() {
    let files = |expressions: &str| {
        recording(&[
            ("patterns/lines.txt", expressions),
            ("rules/lines.json", &rule(&["docs/*"], "match-only")),
            ("docs/a.md", "fine\n"),
        ])
    };
    let (_scenario, host) = files("[unclosed\n");
    let refused = check(&host, &json!({})).unwrap_err();
    assert_eq!(
        refused.code, "rules::pattern::invalid",
        "{}",
        refused.message
    );
    let (_scenario, host) = files("closed\n");
    assert_eq!(check(&host, &json!({})).unwrap()["passed"], true);
}

#[test]
fn a_pattern_file_board_cannot_read_fails_the_call_and_a_written_one_is_answered() {
    // A directory at the pattern file's path is there to reference but
    // holds no bytes to read.
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt/inner.txt", CITATION),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.md", "fine\n"),
    ]);
    let refused = check(&host, &json!({})).unwrap_err();
    assert_eq!(
        refused.code, "rules::checker::unreadable",
        "{}",
        refused.message
    );
    assert_eq!(refused.fields["file"], "/patterns/lines.txt");
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("docs/a.md", "fine\n"),
    ]);
    assert_eq!(check(&host, &json!({})).unwrap()["passed"], true);
}

#[test]
fn a_file_a_budget_and_a_pattern_rule_both_cover_is_read_once_beside_one_read_of_the_pattern_file()
{
    let budget = json!({
        "$type": "rules/rule/v1",
        "requirement": "R.",
        "purpose": "P.",
        "paths": ["docs/*"],
        "checker": {"check": "budget", "unit": "words", "max": 99},
    })
    .to_string();
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/budget.json", &budget),
        ("rules/lines.json", &rule(&["docs/*"], "match-only")),
        ("rules/again.json", &rule(&["docs/*"], "pattern")),
        ("docs/a.md", "one\n"),
        ("docs/b.md", "two\n"),
    ]);
    check(&host, &json!({})).unwrap();
    let reads: Vec<Call> = (host.resolved().into_iter())
        .filter(|call| matches!(call, Call::GetEach(_)))
        .collect();
    assert_eq!(
        reads,
        [
            Call::GetEach(vec!["/docs/a.md".into(), "/docs/b.md".into()]),
            Call::GetEach(vec!["/patterns/lines.txt".into()]),
        ]
    );
}

#[test]
fn a_rule_under_another_path_reads_only_the_files_there() {
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        (
            "rules/lines.json",
            &rule(&["docs/*", "other/*"], "match-only"),
        ),
        ("docs/a.md", "main.rs:1\n"),
        ("other/b.md", "main.rs:2\n"),
    ]);
    let output = check(&host, &json!({"path": "/other"})).unwrap();
    let row = row(&output);
    assert_eq!(row["files"], 1);
    assert_eq!(
        row["findings"],
        json!([{"file": "/other/b.md", "line": 1, "text": "main.rs:2"}])
    );
}

/// A `rules/rule/v2` pattern rule on `paths` that leaves out the files
/// `except` matches.
fn excepting(paths: &[&str], except: &[&str]) -> String {
    json!({
        "$type": "rules/rule/v2",
        "requirement": "Only the owner cites code by line.",
        "purpose": "P.",
        "paths": paths,
        "checker": {"check": "pattern", "file": "/patterns/lines.txt", "quote": "match-only", "except": except},
    })
    .to_string()
}

#[test]
fn except_leaves_an_owner_file_out_and_still_catches_the_same_text_elsewhere() {
    let files = |rule: &str| {
        recording(&[
            ("patterns/lines.txt", CITATION),
            ("rules/lines.json", rule),
            ("src/owner/reads.rs", "main.rs:1\n"),
            ("src/other.rs", "main.rs:2\n"),
        ])
    };
    let (_scenario, host) = files(&excepting(&["src/*"], &["src/owner/*"]));
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    assert_eq!(row(&output)["files"], 1);
    assert_eq!(
        row(&output)["findings"],
        json!([{"file": "/src/other.rs", "line": 1, "text": "main.rs:2"}])
    );
    let (_scenario, host) = files(&excepting(&["src/*"], &["src/owner/*", "src/other.rs"]));
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    assert_eq!(row(&output)["files"], 0);
}

#[test]
fn a_pattern_rule_without_except_catches_the_owner_file_too() {
    let (_scenario, host) = recording(&[
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &excepting(&["src/*"], &[])),
        ("src/owner/reads.rs", "main.rs:1\n"),
        ("src/other.rs", "main.rs:2\n"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    let files: Vec<&Value> = (row(&output)["findings"].as_array().unwrap().iter())
        .map(|found| &found["file"])
        .collect();
    assert_eq!(
        files,
        [&json!("/src/other.rs"), &json!("/src/owner/reads.rs")]
    );
}

/// The files of the pattern rule's findings when a mounted board `lib`
/// holds the rule itself, leaving out the files `except` matches, beside
/// an owner file and another that both cite code by line.
fn mounted_findings(except: &[&str]) -> Vec<Value> {
    let (scenario, host) = recording(&[("patterns/lines.txt", CITATION)]);
    // The mounted board holds the rule schema, so its own rule reads.
    let schema = ".board/types/rules/rule/v2.schema.json";
    let shipped = std::fs::read_to_string(scenario.workdir().join(schema)).unwrap();
    let library = Scenario::new();
    let commit = library.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        (schema, &shipped),
        ("patterns/lines.txt", CITATION),
        ("rules/lines.json", &excepting(&["src/*"], except)),
        ("src/owner/reads.rs", "main.rs:1\n"),
        ("src/other.rs", "main.rs:2\n"),
    ]);
    let pointer = board_scenario::seed::mount_of(&library.path(), commit);
    scenario.write("repos/lib.json", Item::File(&pointer));
    let output = check(&host, &json!({"path": "/repos/lib"})).unwrap();
    let row = row(&output);
    assert_eq!(row["rule"], "/repos/lib/rules/lines", "{output}");
    (row["findings"].as_array().unwrap().iter())
        .map(|found| found["file"].clone())
        .collect()
}

#[test]
fn a_mounted_repositorys_own_pattern_rule_leaves_out_the_files_its_except_names() {
    assert_eq!(
        mounted_findings(&["src/owner/*"]),
        [json!("/repos/lib/src/other.rs")]
    );
}

#[test]
fn a_mounted_repositorys_own_pattern_rule_without_except_catches_its_owner_file() {
    assert_eq!(
        mounted_findings(&[]),
        [
            json!("/repos/lib/src/other.rs"),
            json!("/repos/lib/src/owner/reads.rs")
        ]
    );
}
