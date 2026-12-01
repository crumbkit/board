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

/// A Rust line comment marking `rule` with a next step, and the adoption
/// line, which a repository that holds markers carries.
fn marked(rule: &str) -> String {
    format!("// {OWED} {rule} - do the work\n{ADOPTED}fn main() {{}}\n")
}

/// The adoption line as a Rust line comment.
const ADOPTED: &str = concat!("// owed", ": adopted\n");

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
    let bare = format!("// {OWED} {GAP}\n{ADOPTED}");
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
    let why = output["owed"]["rules"][0]["unmarked"][0]["why"]
        .as_str()
        .unwrap();
    assert!(
        why.contains("/repos/app") && why.contains("warns") && !why.contains("not checked"),
        "{why}"
    );
    let warned = (output["warnings"].as_array().unwrap().iter())
        .any(|warning| warning["code"] == "rules::owed::not_adopted");
    assert!(
        !warned,
        "the session-start mod prints every warning, so this stays in the owed rows: {output}"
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

/// A board mounting at /repos/team a board that holds `rules` and mounts at
/// /repos/lib a repository of `files`. The repositories live as long as
/// the values.
fn nested(rules: &[(&str, String)], files: &[(&str, &str)]) -> (Fixture, Scenario, Scenario) {
    let board = board();
    let library = Scenario::new();
    let at = library.commit(files);
    let mut tree = rules.to_vec();
    tree.push((
        "repos/lib.json",
        board_scenario::seed::mount_of(&library.path(), at),
    ));
    let (inner, commit) = repository(&["rules"], &tree);
    mount(&board, "repos/team.json", &inner, commit);
    (board, inner, library)
}

#[test]
fn a_marker_in_a_repository_a_mounted_board_mounts_matches_that_board_s_rule() {
    let own = obligation(&json!({"applies_to": ["/repos/lib/src/a.rs"]}));
    let (board, _team, _lib) = nested(&[("rules/x/gap.json", own)], &[("src/a.rs", &marked(GAP))]);
    for path in ["/repos/team/repos/lib", "/repos/team", "/"] {
        let (passed, owed) = owed_at(&board, path);
        assert_eq!(passed, true, "{path}: {owed}");
        assert_eq!(
            owed["rules"][0]["rule"], "/repos/team/rules/x/gap",
            "{path}"
        );
        assert_eq!(
            owed["rules"][0]["markers"][0]["file"], "/repos/team/repos/lib/src/a.rs",
            "{path}"
        );
        assert_eq!(owed["orphans"], json!([]), "{path}");
    }
}

#[test]
fn a_marker_there_naming_a_rule_the_mounted_board_does_not_hold_fails_as_orphan() {
    let own = obligation(&json!({"applies_to": ["/repos/lib/src/a.rs"]}));
    let (board, _team, _lib) = nested(
        &[("rules/x/gap.json", own)],
        &[
            ("src/a.rs", &marked(GAP)),
            ("src/b.rs", &marked("/rules/x/none")),
        ],
    );
    for path in ["/repos/team/repos/lib", "/repos/team", "/"] {
        let (passed, owed) = owed_at(&board, path);
        assert_eq!(passed, false, "{path}: {owed}");
        assert_eq!(
            orphans(&owed),
            [pair("/rules/x/none", "/repos/team/repos/lib/src/b.rs")],
            "{path}"
        );
    }
}

#[test]
fn another_board_that_mounts_the_repository_and_holds_none_of_its_rules_finds_no_orphan() {
    let board = board();
    let _app = library(&board, "repos/app.json", &[("src/a.rs", &marked(GAP))]);
    for path in ["/repos/app", "/"] {
        let output = board.call("rules.check", &["--path", path]);
        assert_eq!(output["passed"], true, "{path}: {output}");
        assert_eq!(output.get("owed"), None, "{path}: {output}");
    }
    assert_eq!(
        board.call("rules.owed", &[]),
        json!({"rules": [], "orphans": []})
    );
}

#[test]
fn a_marker_naming_a_deleted_rule_in_a_folder_the_board_still_holds_fails_as_orphan() {
    let board = board();
    let standing = record(
        json!({"$type": "rules/rule/v1", "requirement": "R.", "purpose": "P."}),
        &json!({}),
    );
    board.write("rules/x/other.json", &standing);
    let _app = library(&board, "repos/app.json", &[("src/a.rs", &marked(GAP))]);
    for path in ["/repos/app", "/"] {
        let (passed, owed) = owed_at(&board, path);
        assert_eq!(passed, false, "{path}: {owed}");
        assert_eq!(orphans(&owed), [pair(GAP, "/repos/app/src/a.rs")], "{path}");
    }
}

/// A board holding [`GAP`] on /repos/app/src/a.rs, which mounts at
/// /repos/app a repository that marks that file, and at /repos/team a board
/// that holds `rules` and mounts a later commit of it at
/// /repos/team/repos/app. Board lists a commit's files once, at its shortest
/// path, so the two mounts name different commits, as two boards' pointers
/// usually do.
fn reached_twice(rules: &[(&str, String)]) -> (Fixture, Scenario, Scenario) {
    let board = board();
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    board.write("rules/x/gap.json", &rule);
    let (app, _) = library(&board, "repos/app.json", &[("src/a.rs", &marked(GAP))]);
    let at = app.commit(&[("src/a.rs", &marked(GAP)), ("src/z.rs", "fn z() {}\n")]);
    let mut tree = rules.to_vec();
    tree.push((
        "repos/app.json",
        board_scenario::seed::mount_of(&app.path(), at),
    ));
    let (inner, commit) = repository(&["rules"], &tree);
    mount(&board, "repos/team.json", &inner, commit);
    (board, app, inner)
}

#[test]
fn a_repository_reached_through_a_mounted_board_that_holds_none_of_its_rules_gives_no_orphan() {
    let (board, _app, _team) = reached_twice(&[]);
    let (passed, owed) = owed_at(&board, "/");
    assert_eq!(passed, true, "{owed}");
    assert_eq!(owed["orphans"], json!([]));
    assert_eq!(
        owed["rules"][0]["markers"],
        json!([{"file": "/repos/app/src/a.rs", "line": 1, "next": "do the work"}])
    );
}

#[test]
fn a_repository_reached_through_a_mounted_board_that_holds_the_rule_s_folder_gives_an_orphan() {
    let standing = record(
        json!({"$type": "rules/rule/v1", "requirement": "R.", "purpose": "P."}),
        &json!({}),
    );
    let (board, _app, _team) = reached_twice(&[("rules/x/other.json", standing)]);
    let (passed, owed) = owed_at(&board, "/");
    assert_eq!(passed, false, "{owed}");
    assert_eq!(
        orphans(&owed),
        [pair(GAP, "/repos/team/repos/app/src/a.rs")]
    );
}

#[test]
fn rules_owed_lists_an_obligation_whose_files_have_no_comment_syntax_and_says_why() {
    let rule = obligation(&json!({"paths": ["repos/app/released.json"]}));
    let (board, _app) = owing(
        &rule,
        &[("released.json", "{}"), ("src/a.rs", "fn a() {}\n")],
    );
    let output = board.call("rules.owed", &["--path", "/repos/app"]);
    let row = &output["rules"][0];
    assert_eq!(row["rule"], GAP, "{output}");
    assert_eq!(row["markers"], json!([]));
    assert_eq!(row["unmarked"], json!([]));
    let note = row["note"].as_str().unwrap();
    assert!(note.contains("comment syntax"), "{note}");
    assert_eq!(owed_at(&board, "/repos/app").0, true);
}

/// A board holding [`GAP`] on `listed` and /rules/x/other on
/// /repos/app/src/c.rs, mounting at /repos/app a repository of src/c.rs,
/// marked for /rules/x/other, and `files`.
fn listing(listed: &Value, files: &[(&str, &str)]) -> (Fixture, Scenario) {
    let board = board();
    board.write("rules/x/gap.json", &obligation(listed)).write(
        "rules/x/other.json",
        &obligation(&json!({"paths": ["repos/app/src/c.rs"]})),
    );
    let marked_c = marked("/rules/x/other");
    let mut tree = vec![("src/c.rs", marked_c.as_str())];
    tree.extend(files);
    let (app, _) = library(&board, "repos/app.json", &tree);
    (board, app)
}

#[test]
fn an_obligation_whose_listed_files_were_all_deleted_fails() {
    let listed = json!({"paths": ["repos/app/src/a.rs", "repos/app/src/m*"]});
    let (board, _app) = listing(&listed, &[]);
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false, "{owed}");
    assert_eq!(
        unmarked(&owed),
        [
            pair("rules::owed::deleted", "/repos/app/src/a.rs"),
            pair("rules::owed::deleted", "repos/app/src/m*"),
        ]
    );
    let output = board.call("rules.owed", &["--path", "/repos/app"]);
    let row = (output["rules"].as_array().unwrap().iter())
        .find(|row| row["rule"] == GAP)
        .unwrap();
    let note = row["note"].as_str().unwrap();
    assert!(note.contains("deleted"), "{note}");
}

#[test]
fn an_obligation_with_one_listed_file_left_and_marked_passes() {
    let listed = json!({"paths": ["repos/app/src/a.rs", "repos/app/src/b.rs"]});
    let marked_a = marked(GAP);
    let (board, _app) = listing(&listed, &[("src/a.rs", &marked_a)]);
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
    assert_eq!(unmarked(&owed), []);
}

#[test]
fn removing_the_last_marker_while_the_obligation_remains_fails() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", "fn a() {}\n"), ("lint.toml", ADOPTED)],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false, "{owed}");
    assert_eq!(
        unmarked(&owed),
        [pair("rules::owed::unmarked", "/repos/app/src/a.rs")]
    );
}

#[test]
fn removing_the_last_marker_and_deleting_the_obligation_passes() {
    let board = board();
    let _app = library(
        &board,
        "repos/app.json",
        &[("src/a.rs", "fn a() {}\n"), ("lint.toml", ADOPTED)],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
}

/// The code, rule and file of each entry in `orphans` whose code is
/// `rules::owed::undeclared`.
fn undeclared(owed: &Value) -> Vec<(String, String)> {
    (owed["orphans"].as_array().unwrap().iter())
        .filter(|item| item["code"] == "rules::owed::undeclared")
        .map(|item| {
            (
                item["rule"].as_str().unwrap().to_owned(),
                item["file"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_repository_whose_markers_lack_the_adoption_line_fails_as_undeclared() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let undeclared_marker = format!("// {OWED} {GAP} - do the work\n");
    let (board, _app) = owing(&rule, &[("src/a.rs", &undeclared_marker)]);
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false, "{owed}");
    assert_eq!(undeclared(&owed), [pair(GAP, "/repos/app/src/a.rs")]);
    let why = owed["orphans"][0]["why"].as_str().unwrap();
    assert!(
        why.contains("adopted") && why.contains("/repos/app"),
        "{why}"
    );
}

#[test]
fn a_repository_whose_markers_carry_the_adoption_line_passes() {
    let rule = obligation(&json!({"applies_to": ["/repos/app/src/a.rs"]}));
    let undeclared_marker = format!("// {OWED} {GAP} - do the work\n");
    let (board, _app) = owing(
        &rule,
        &[("src/a.rs", &undeclared_marker), ("lint.toml", ADOPTED)],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
    assert_eq!(owed["orphans"], json!([]));
}

#[test]
fn an_obligation_listing_a_json_file_and_a_deleted_code_file_fails_as_deleted() {
    let rule = obligation(&json!({"paths": ["repos/app/released.json", "repos/app/src/gone.rs"]}));
    let (board, _app) = owing(&rule, &[("released.json", "{}"), ("lint.toml", ADOPTED)]);
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, false, "{owed}");
    assert_eq!(
        unmarked(&owed),
        [pair("rules::owed::deleted", "/repos/app/src/gone.rs")]
    );
    let note = owed["rules"][0]["note"].as_str().unwrap();
    assert!(
        !note.contains("comment syntax, such as JSON, so none needs"),
        "{note}"
    );
}

#[test]
fn an_obligation_listing_a_json_file_and_a_marked_code_file_passes() {
    let rule = obligation(&json!({"paths": ["repos/app/released.json", "repos/app/src/gone.rs"]}));
    let (board, _app) = owing(
        &rule,
        &[("released.json", "{}"), ("src/gone.rs", &marked(GAP))],
    );
    let (passed, owed) = owed_at(&board, "/repos/app");
    assert_eq!(passed, true, "{owed}");
    assert_eq!(unmarked(&owed), []);
}
