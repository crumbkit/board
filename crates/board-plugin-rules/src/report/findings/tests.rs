//! What `rules/report/v3` adds to a row: a pattern rule's findings, a tree
//! rule's findings and an exists rule's missing repositories.

use board_ops::Plugin;
use board_scenario::Scenario;
use serde_json::{Value, json};

use crate::Rules;
use crate::check::tests::{Recording, enabling};
use crate::report::report;

/// A board that enables rules and the plugins whose schemas a report reads,
/// holding `files`.
fn board(files: &[(&str, &str)]) -> (Scenario, Recording) {
    let plugins = ["rules", "runs", "boundary", "github", "plans", "review"];
    enabling(&plugins, files)
}

/// A `rules/rule/v2` record on `paths` whose checker is `checker`.
fn rule(paths: &[&str], checker: &Value) -> String {
    json!({
        "$type": "rules/rule/v2",
        "requirement": "R.",
        "purpose": "P.",
        "paths": paths,
        "checker": checker,
    })
    .to_string()
}

/// The report of `/`, named `owner/app`.
fn report_of(host: &Recording) -> Value {
    report(host, &json!({"repository": "owner/app"})).unwrap()
}

/// The row of `id`.
fn row<'a>(report: &'a Value, id: &str) -> &'a Value {
    (report["rules"].as_array().unwrap().iter())
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}: {report}"))
}

/// The schema the plugin ships for `name`, compiled.
fn shipped(name: &str) -> board_validate::Schema {
    let (_, schema) = (Rules.schemas().into_iter())
        .find(|(record_type, _)| record_type.as_str() == name)
        .unwrap_or_else(|| panic!("the plugin ships no {name}"));
    board_validate::Schema::compile(schema).unwrap()
}

const CITATION: &str = r"\w+\.rs:\d+";

fn pattern() -> Value {
    json!({"check": "pattern", "file": "/patterns/lines.txt", "quote": "pattern"})
}

fn tree() -> Value {
    json!({"check": "tree", "unit": "words", "levels": [3, 6], "links": true})
}

/// A board with a pattern rule, a tree rule and an exists rule that each
/// find something, and a twin of each that finds nothing.
fn findings() -> (Scenario, Recording) {
    let clean = rule(&["src/*"], &pattern());
    let cited = rule(&["docs/*"], &pattern());
    let tree_over = rule(&["DOCS.md", "docs/*"], &tree());
    let tree_within = rule(
        &["DOCS.md"],
        &json!({"check": "tree", "unit": "words", "levels": [3]}),
    );
    let missing = rule(&["docs/architecture.md"], &json!({"check": "exists"}));
    let found = rule(&["DOCS.md"], &json!({"check": "exists"}));
    let files = [
        ("patterns/lines.txt", CITATION),
        ("DOCS.md", "[A](docs/a.md) [Gone](docs/gone.md)"),
        ("docs/a.md", "See main.rs:12 for some more words here."),
        ("docs/b/c.md", "Deep."),
        ("src/main.rs", "fn main() {}"),
        ("rules/pattern/cited.json", &cited),
        ("rules/pattern/clean.json", &clean),
        ("rules/tree/over.json", &tree_over),
        ("rules/tree/within.json", &tree_within),
        ("rules/exists/missing.json", &missing),
        ("rules/exists/found.json", &found),
    ];
    board(&files)
}

#[test]
fn report_prints_rules_report_v3_which_its_schema_admits_and_still_ships_v2() {
    let (_scenario, host) = findings();
    let report = report_of(&host);
    assert_eq!(report["$type"], "rules/report/v3");
    shipped("rules/report/v3").validate(&report).unwrap();
    shipped("rules/report/v2");
    shipped("rules/report/v1");
}

#[test]
fn a_pattern_rule_with_a_match_is_matched_with_its_findings_and_its_twin_is_within() {
    let (_scenario, host) = findings();
    let report = report_of(&host);
    let cited = row(&report, "/rules/pattern/cited");
    assert_eq!(cited["result"], "matched", "{cited}");
    assert_eq!(
        cited["findings"],
        json!([{"file": "/docs/a.md", "line": 1, "text": "main.rs:12"}])
    );
    assert_eq!(cited["omitted"]["findings"], 0);
    let clean = row(&report, "/rules/pattern/clean");
    assert_eq!(
        (&clean["result"], &clean["findings"]),
        (&json!("within"), &json!([]))
    );
}

#[test]
fn a_tree_rule_with_findings_is_over_with_each_finding_and_its_twin_is_within() {
    let (_scenario, host) = findings();
    let report = report_of(&host);
    let over = row(&report, "/rules/tree/over");
    assert_eq!(over["result"], "over", "{over}");
    assert_eq!(
        over["over_level"],
        json!([{"file": "/docs/a.md", "level": 2, "used": 7, "max": 6}])
    );
    assert_eq!(
        over["too_deep"],
        json!([{"file": "/docs/b/c.md", "level": 3}])
    );
    assert_eq!(over["unreached"], json!(["/docs/b/c.md"]));
    assert_eq!(
        over["broken_links"],
        json!([{"file": "/DOCS.md", "line": 1, "target": "docs/gone.md"}])
    );
    let within = row(&report, "/rules/tree/within");
    assert_eq!(within["result"], "within", "{within}");
    assert_eq!(
        (&within["over_level"], &within["broken_links"]),
        (&json!([]), &json!([]))
    );
}

#[test]
fn an_exists_rule_with_no_file_in_the_repository_is_missing_and_its_twin_is_within() {
    let (_scenario, host) = findings();
    let report = report_of(&host);
    let missing = row(&report, "/rules/exists/missing");
    assert_eq!(missing["result"], "missing", "{missing}");
    assert_eq!(missing["missing"], json!(["owner/app"]));
    let found = row(&report, "/rules/exists/found");
    assert_eq!(
        (&found["result"], &found["missing"]),
        (&json!("within"), &json!([]))
    );
    assert!(
        !(report["drift"]["not_reached"].as_array().unwrap())
            .contains(&json!("/rules/exists/missing")),
        "{report}"
    );
}

#[test]
fn a_pattern_rule_whose_expression_is_invalid_is_one_unreadable_row_and_the_report_answers() {
    let broken = rule(
        &["docs/*"],
        &json!({"check": "pattern", "file": "/patterns/bad.txt", "quote": "pattern"}),
    );
    let fine = rule(&["docs/*"], &pattern());
    let (_scenario, host) = board(&[
        ("patterns/bad.txt", "(unclosed"),
        ("patterns/lines.txt", CITATION),
        ("docs/a.md", "fine"),
        ("rules/broken.json", &broken),
        ("rules/fine.json", &fine),
    ]);
    let report = report_of(&host);
    let broken = row(&report, "/rules/broken");
    assert_eq!(
        (&broken["result"], &broken["code"]),
        (&json!("unreadable"), &json!("rules::pattern::invalid")),
        "{broken}"
    );
    assert_eq!(row(&report, "/rules/fine")["result"], "within");
}

fn contains(each: bool) -> Value {
    json!({"check": "contains", "file": "/patterns/gate.txt", "each": each})
}

/// A board with a contains rule that lacks an expression in one file, its
/// twin that finds it in every file, one whose paths reach no file, a
/// pattern rule that leaves its owner file out, and a lines budget per
/// directory.
fn checks() -> (Scenario, Recording) {
    let lacking = rule(&["conf/*"], &contains(true));
    let within = rule(&["conf/a.toml"], &contains(true));
    let missing = rule(&["clippy.toml"], &contains(false));
    let excepted = rule(
        &["src/*"],
        &json!({"check": "pattern", "file": "/patterns/lines.txt", "quote": "pattern", "except": ["src/owner.rs"]}),
    );
    let folders = rule(
        &["src/*"],
        &json!({"check": "budget", "unit": "lines", "max": 2, "per": "directory"}),
    );
    board(&[
        ("patterns/gate.txt", "^\\[lints\\]$\n"),
        ("patterns/lines.txt", CITATION),
        ("conf/a.toml", "[lints]\n"),
        ("conf/b.toml", "nothing\n"),
        ("src/owner.rs", "main.rs:1\n"),
        ("src/deep/one.rs", "a\nb\n"),
        ("src/deep/two.rs", "c\n"),
        ("rules/contains/lacking.json", &lacking),
        ("rules/contains/within.json", &within),
        ("rules/contains/missing.json", &missing),
        ("rules/excepted.json", &excepted),
        ("rules/folders.json", &folders),
    ])
}

#[test]
fn a_report_with_the_four_new_checks_is_admitted_by_the_shipped_v3_schema() {
    let (_scenario, host) = checks();
    let report = report_of(&host);
    shipped("rules/report/v3").validate(&report).unwrap();
    assert_eq!(report["groups"], json!([]));
}

#[test]
fn a_contains_rule_that_a_file_lacks_is_lacking_with_the_file_and_its_twin_is_within() {
    let (_scenario, host) = checks();
    let report = report_of(&host);
    let lacking = row(&report, "/rules/contains/lacking");
    assert_eq!(lacking["result"], "lacking", "{lacking}");
    assert_eq!(
        lacking["lacking"],
        json!([{"line": 1, "files": ["/conf/b.toml"], "omitted": 0}])
    );
    let within = row(&report, "/rules/contains/within");
    assert_eq!(
        (&within["result"], &within["lacking"]),
        (&json!("within"), &json!([]))
    );
}

#[test]
fn a_contains_rule_whose_paths_reach_no_file_is_missing_in_the_report() {
    let (_scenario, host) = checks();
    let report = report_of(&host);
    let missing = row(&report, "/rules/contains/missing");
    assert_eq!(missing["result"], "missing", "{missing}");
    assert_eq!(missing["missing"], json!(["owner/app"]));
}

#[test]
fn a_pattern_rule_with_except_is_within_when_only_its_owner_file_matches() {
    let (_scenario, host) = checks();
    let report = report_of(&host);
    let excepted = row(&report, "/rules/excepted");
    assert_eq!(excepted["result"], "within", "{excepted}");
    assert_eq!(excepted["checker"]["except"], json!(["src/owner.rs"]));
}

#[test]
fn a_per_directory_lines_budget_is_over_with_each_directory_over_it() {
    let (_scenario, host) = checks();
    let report = report_of(&host);
    let folders = row(&report, "/rules/folders");
    assert_eq!(folders["result"], "over", "{folders}");
    assert_eq!((&folders["used"], &folders["max"]), (&json!(3), &json!(2)));
    assert_eq!(folders["over"], json!([{"file": "/src/deep", "used": 3}]));
}
