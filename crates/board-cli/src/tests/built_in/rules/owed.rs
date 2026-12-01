//! Owed markers through the binary: `rules.check`'s `owed` section, which
//! fails on a marker no obligation lists and on a file an obligation lists
//! with no marker, and `rules.owed`, which lists each obligation with its
//! markers. Marker text is built with [`OWED`], so this file holds no
//! marker of its own.

use super::*;

/// The word a marker starts with, split so this file quotes no marker.
const OWED: &str = concat!("owed", ":");

/// The board rule the markers in these tests name.
const GAP: &str = "/rules/x/gap";

/// A Rust line comment marking `rule` with a next step.
fn marked(rule: &str) -> String {
    format!("// {OWED} {rule} - do the work\nfn main() {{}}\n")
}

/// An obligation, a `rules/rule/v1` of kind `obligation`, with `fields`.
fn obligation(fields: &Value) -> String {
    record(
        json!({
            "$type": "rules/rule/v1",
            "requirement": "The work is owed.",
            "purpose": "A test.",
            "kind": "obligation",
            "summary": "The work is owed.",
        }),
        fields,
    )
}

/// A board holding `rule` at [`GAP`] and mounting at /repos/app a
/// repository of `files`. The repository lives as long as the value.
fn owing(rule: &str, files: &[(&str, &str)]) -> (Fixture, Scenario) {
    let board = board();
    board.write("rules/x/gap.json", rule);
    let (repository, _) = library(&board, "repos/app.json", files);
    (board, repository)
}

/// The `owed` section of `rules.check` at `path`.
fn owed_at(board: &Fixture, path: &str) -> (Value, Value) {
    let output = board.call("rules.check", &["--path", path]);
    (output["passed"].clone(), output["owed"].clone())
}

/// The code and file or pattern of each unmarked entry of every row.
fn unmarked(owed: &Value) -> Vec<(String, String)> {
    (owed["rules"].as_array().unwrap().iter())
        .flat_map(|row| row["unmarked"].as_array().unwrap().iter())
        .map(|item| {
            let place = item.get("file").or_else(|| item.get("pattern")).unwrap();
            (
                item["code"].as_str().unwrap().to_owned(),
                place.as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// The rule and file of each orphan marker.
fn orphans(owed: &Value) -> Vec<(String, String)> {
    (owed["orphans"].as_array().unwrap().iter())
        .map(|item| {
            assert_eq!(item["code"], "rules::owed::orphan", "{item}");
            (
                item["rule"].as_str().unwrap().to_owned(),
                item["file"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn pair(first: &str, second: &str) -> (String, String) {
    (first.to_owned(), second.to_owned())
}

#[test]
fn a_marker_naming_no_rule_fails_as_orphan() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[
            ("src/a.rs", &marked(GAP)),
            ("src/b.rs", &marked("/rules/x/none")),
        ],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(
        orphans(&owed),
        [pair("/rules/x/none", "/repos/app/src/b.rs")]
    );
    assert_eq!(owed["orphans"][0]["line"], 1);
}

#[test]
fn a_marker_naming_an_obligation_that_lists_its_file_passes() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let (board, _app) = owing(&rule, &[("src/a.rs", &marked(GAP))]);
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
    assert_eq!(owed["orphans"], json!([]));
    assert_eq!(
        owed["rules"][0]["markers"],
        json!([{"file": "/repos/app/src/a.rs", "line": 1, "next": "do the work"}])
    );
}

#[test]
fn a_marker_naming_an_obligation_that_does_not_list_its_file_fails_as_orphan() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("src/b.rs", &marked(GAP))],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(orphans(&owed), [pair(GAP, "/repos/app/src/b.rs")]);
}

#[test]
fn a_marker_naming_a_standing_rule_fails_as_orphan() {
    let standing = record(
        json!({"$type": "rules/rule/v1", "requirement": "R.", "purpose": "P."}),
        &json!({"applies_to": ["/repos/app/src/a.rs"]}),
    );
    let (board, _app) = owing(&standing, &[("src/a.rs", &marked(GAP))]);
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(orphans(&owed), [pair(GAP, "/repos/app/src/a.rs")]);
}

#[test]
fn a_marker_with_no_next_step_fails_as_orphan() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let bare = format!("// {OWED} {GAP}\n");
    let (board, _app) = owing(&rule, &[("src/a.rs", &bare)]);
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(orphans(&owed), [pair(GAP, "/repos/app/src/a.rs")]);
}

#[test]
fn a_file_applies_to_names_with_no_marker_fails_as_unmarked() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs", "/repos/app/src/b.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("src/b.rs", "fn b() {}\n")],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(
        unmarked(&owed),
        [pair("rules::owed::unmarked", "/repos/app/src/b.rs")]
    );
}

#[test]
fn the_file_with_its_marker_passes() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs", "/repos/app/src/b.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("src/b.rs", &marked(GAP))],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
    assert_eq!(unmarked(&owed), []);
}

#[test]
fn a_glob_free_paths_entry_with_no_marker_fails() {
    let rule = obligation(&json!({"paths": ["repos/app/src/a.rs", "repos/app/src/b.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("src/b.rs", "fn b() {}\n")],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(
        unmarked(&owed),
        [pair("rules::owed::unmarked", "/repos/app/src/b.rs")]
    );
}

#[test]
fn a_glob_free_paths_entry_with_its_marker_passes() {
    let rule = obligation(&json!({"paths": ["repos/app/src/a.rs", "repos/app/src/b.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("src/b.rs", &marked(GAP))],
    );
    assert_eq!(owed_at(&board, "/repos/app").0, true);
}

#[test]
fn a_glob_whose_matched_files_hold_no_marker_fails() {
    let rule = obligation(&json!({"paths": ["repos/app/src/a.rs", "repos/app/src/m*"]}));
    let (board, _app) = owing(
        &rule,
        &[
            ("src/a.rs", &marked(GAP)),
            ("src/m.rs", "fn m() {}\n"),
            ("src/m/n.rs", "fn n() {}\n"),
        ],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(
        unmarked(&owed),
        [pair("rules::owed::unmarked", "repos/app/src/m*")]
    );
}

#[test]
fn one_marked_matched_file_passes() {
    let rule = obligation(&json!({"paths": ["repos/app/src/a.rs", "repos/app/src/m*"]}));
    let (board, _app) = owing(
        &rule,
        &[
            ("src/a.rs", &marked(GAP)),
            ("src/m.rs", &marked(GAP)),
            ("src/m/n.rs", "fn n() {}\n"),
        ],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
}

#[test]
fn a_json_file_an_obligation_lists_needs_no_marker() {
    let rule = obligation(&json!({"paths": ["repos/app/src/a.rs", "repos/app/released.json"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("released.json", "{}")],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
}

#[test]
fn a_toml_file_it_lists_does() {
    let rule = obligation(&json!({"paths": ["repos/app/src/a.rs", "repos/app/Cargo.toml"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("Cargo.toml", "[package]\n")],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false);
    assert_eq!(
        unmarked(&owed),
        [pair("rules::owed::unmarked", "/repos/app/Cargo.toml")]
    );
}

#[test]
fn a_repository_with_no_marker_warns_not_adopted_and_passes() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let (board, _app) = owing(&rule, &[("src/a.rs", "fn a() {}\n")]);
    let output = board.call("rules.check", &["--path", "/repos/app"]);
    assert_eq!(output["passed"], true, "{output}");
    assert_eq!(
        unmarked(&output["owed"]),
        [pair("rules::owed::not_adopted", "/repos/app/src/a.rs")]
    );
    let warning = (output["warnings"].as_array().unwrap().iter())
        .find(|warning| warning["code"] == "rules::owed::not_adopted")
        .unwrap();
    let detail = warning["detail"].as_str().unwrap();
    assert!(
        detail.contains("/repos/app") && detail.contains(GAP),
        "{detail}"
    );
}

#[test]
fn after_one_marker_an_unmarked_file_there_fails() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs", "/repos/app/src/b.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &marked(GAP)), ("src/b.rs", "fn b() {}\n")],
    );
    let output = board.call("rules.check", &["--path", "/repos/app"]);
    assert_eq!(output["passed"], false);
    let warned = (output["warnings"].as_array().unwrap().iter())
        .any(|warning| warning["code"] == "rules::owed::not_adopted");
    assert!(!warned, "{output}");
}

/// A board holding [`GAP`] on a file of each of two mounted repositories,
/// /repos/app, which marks its file, and /repos/lib, which holds one
/// marker for [`GAP`] on a file the rule does not list and leaves the
/// listed file unmarked.
fn two_repositories() -> (Fixture, Scenario, Scenario) {
    let rule = obligation(&json!({
        "applies_to": ["/repos/app/src/a.rs", "/repos/lib/src/a.rs"],
        "paths": ["repos/lib/src/c.rs"],
    }));
    let (board, app) = owing(&rule, &[("src/a.rs", &marked(GAP))]);
    let (lib, _) = library(
        &board,
        "repos/lib.json",
        &[("src/a.rs", "fn a() {}\n"), ("src/c.rs", &marked(GAP))],
    );
    (board, app, lib)
}

#[test]
fn a_check_under_one_repository_ignores_another_s_unmarked_files() {
    let (board, _app, _lib) = two_repositories();
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
    assert_eq!(unmarked(&owed), []);
}

#[test]
fn a_check_under_the_root_reports_every_repository_s_unmarked_files() {
    let (board, _app, _lib) = two_repositories();
    let (passed, owed) = owed_at(&board, "/");
    assert_eq!(passed, false);
    assert_eq!(
        unmarked(&owed),
        [pair("rules::owed::unmarked", "/repos/lib/src/a.rs")]
    );
}

#[test]
fn a_marker_matches_a_mounted_board_s_rule_by_its_path_in_that_board() {
    let board = board();
    let own = obligation(&json!({"applies_to": ["/src/a.rs"]}));
    let (repository, commit) = repository(
        &["rules"],
        &[("rules/gap.json", own), ("src/a.rs", marked("/rules/gap"))],
    );
    mount(&board, "repos/app.json", &repository, commit);
    for path in ["/repos/app", "/"] {
        let (passed, owed) = owed_at(&board, path);
        assert_eq!(passed, true, "{path}: {owed}");
        assert_eq!(owed["rules"][0]["rule"], "/repos/app/rules/gap", "{path}");
        assert_eq!(owed["orphans"], json!([]), "{path}");
    }
}

#[test]
fn a_scope_with_no_obligation_and_no_marker_has_no_owed_section() {
    let board = board();
    let _app = library(&board, "repos/app.json", &[("src/a.rs", "fn a() {}\n")]);
    let output = board.call("rules.check", &["--path", "/repos/app"]);
    assert_eq!(output.get("owed"), None, "{output}");
}

#[test]
fn rules_owed_lists_unmarked_obligations_first_with_each_marker_s_file_and_line() {
    let board = board();
    let first =
        obligation(&json!({"applies_to": ["/repos/app/src/a.rs"], "owed_by": "/gh/o/r/pulls/7"}));
    let second = obligation(&json!({"applies_to": ["/repos/app/src/b.rs"]}));
    board
        .write("rules/x/a.json", &first)
        .write("rules/x/b.json", &second);
    let _app = library(
        &board,
        "repos/app.json",
        &[
            (
                "src/a.rs",
                &format!("fn a() {{}}\n\n// {OWED} /rules/x/a - split it\n"),
            ),
            ("src/b.rs", "fn b() {}\n"),
            ("src/c.rs", &marked("/rules/x/none")),
        ],
    );
    let output = board.call("rules.owed", &["--path", "/repos/app"]);
    let rules: Vec<&str> = (output["rules"].as_array().unwrap().iter())
        .map(|row| row["rule"].as_str().unwrap())
        .collect();
    assert_eq!(rules, ["/rules/x/b", "/rules/x/a"]);
    let marked_row = &output["rules"][1];
    assert_eq!(
        marked_row["markers"],
        json!([{"file": "/repos/app/src/a.rs", "line": 3, "next": "split it"}])
    );
    assert_eq!(marked_row["summary"], "The work is owed.");
    assert_eq!(marked_row["owed_by"], "/gh/o/r/pulls/7");
    assert!(marked_row["close"].as_str().unwrap().contains("/rules/x/a"));
    assert_eq!(
        orphans(&output),
        [pair("/rules/x/none", "/repos/app/src/c.rs")]
    );
}

#[test]
fn a_path_no_obligation_reaches_lists_none() {
    let board = board();
    board.write(
        "rules/x/gap.json",
        &obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]})),
    );
    let _app = library(&board, "repos/app.json", &[("src/a.rs", &marked(GAP))]);
    let _lib = library(&board, "repos/lib.json", &[("src/b.rs", "fn b() {}\n")]);
    let output = board.call("rules.owed", &["--path", "/repos/lib"]);
    assert_eq!(output, json!({"rules": [], "orphans": []}));
}
