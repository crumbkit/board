//! The rules a mounted repository holds itself, which `rules.for-path`,
//! `rules.for-paths` and `rules.check` read beside the board's: by the
//! deepest mount that holds them, with their patterns run from that
//! mount's root, and hidden by the board's copy at
//! `/rules/<mount name>/<rest>`.

use super::*;

/// A `rules/rule/v1` record with `requirement` on `paths`, and `fields`.
fn rule(requirement: &str, paths: &[&str], fields: &Value) -> String {
    record(
        json!({
            "$type": "rules/rule/v1",
            "requirement": requirement,
            "purpose": "A test.",
            "paths": paths,
        }),
        fields,
    )
}

/// A board that enables rules, holding a board rule on the repository's
/// Rust files at /rules/rust/short and the board's copy of the
/// repository's `one-resolver` rule at /rules/app/one-resolver, mounting at
/// /repos/app a repository that holds three rules of its own: a budget on
/// its Rust files, a rule on its docs, and its own copy of `one-resolver`.
fn mounted() -> (Fixture, Scenario) {
    let board = board();
    let words = json!({"checker": {"check": "budget", "unit": "words", "max": 10}});
    board
        .write(
            "rules/rust/short.json",
            &rule("Keep Rust short.", &["repos/app/src/*"], &json!({})),
        )
        .write(
            "rules/app/one-resolver.json",
            &rule(
                "One resolver, as the board says.",
                &["repos/app/src/*"],
                &json!({}),
            ),
        );
    let (repository, commit) = repository(
        &["rules"],
        &[
            ("src/main.rs", "fn main() { run(); }".to_owned()),
            ("docs/a.md", "Docs.".to_owned()),
            (
                "rules/small.json",
                rule("Keep files small.", &["src/*"], &words),
            ),
            (
                "rules/docs.json",
                rule("Write docs plainly.", &["docs/*"], &json!({})),
            ),
            (
                "rules/one-resolver.json",
                rule(
                    "One resolver, as the repository says.",
                    &["src/*"],
                    &json!({}),
                ),
            ),
        ],
    );
    mount(&board, "repos/app.json", &repository, commit);
    (board, repository)
}

/// The rules of an output's `list`, by `rule`, with the `shadows` of each.
fn shadowing(list: &Value) -> Vec<(String, Value)> {
    (list.as_array().unwrap().iter())
        .map(|row| {
            (
                row["rule"].as_str().unwrap().to_owned(),
                row["shadows"].clone(),
            )
        })
        .collect()
}

#[test]
fn for_path_lists_a_mounted_repository_s_own_rule_on_its_file_and_not_on_a_file_elsewhere() {
    let (board, _repository) = mounted();
    board.write("docs/b.md", "Board docs.");
    assert_eq!(
        applying(&board, "/repos/app/src/main.rs"),
        [
            "/repos/app/rules/small",
            "/rules/app/one-resolver",
            "/rules/rust/short"
        ]
    );
    assert_eq!(
        applying(&board, "/repos/app/docs/a.md"),
        ["/repos/app/rules/docs"]
    );
    assert_eq!(applying(&board, "/docs/b.md"), Vec::<String>::new());
    assert_eq!(
        applying(&board, "/repos/app/src/new.rs"),
        [
            "/repos/app/rules/small",
            "/rules/app/one-resolver",
            "/rules/rust/short"
        ],
        "a file not written yet is matched where it will be"
    );
}

#[test]
fn a_board_rule_hides_the_repository_s_copy_and_names_it_in_shadows() {
    let (board, _repository) = mounted();
    let hidden = json!("/repos/app/rules/one-resolver");
    let output = board.call("rules.for-path", &["--path", "/repos/app/src/main.rs"]);
    assert_eq!(
        shadowing(&output["rules"]),
        [
            ("/repos/app/rules/small".to_owned(), Value::Null),
            ("/rules/app/one-resolver".to_owned(), hidden.clone()),
            ("/rules/rust/short".to_owned(), Value::Null),
        ],
        "{output}"
    );
    assert_eq!(
        output["rules"][1]["requirement"],
        "One resolver, as the board says."
    );
    let output = board.call("rules.for-paths", &["--paths", "/repos/app/src/**"]);
    assert_eq!(
        shadowing(&output["rules"]),
        [
            ("/repos/app/rules/small".to_owned(), Value::Null),
            ("/rules/app/one-resolver".to_owned(), hidden.clone()),
            ("/rules/rust/short".to_owned(), Value::Null),
        ],
        "{output}"
    );
    let output = board.call("rules.check", &["--path", "/repos/app"]);
    let stated = shadowing(&output["stated"]);
    assert!(
        stated.contains(&("/rules/app/one-resolver".to_owned(), hidden)),
        "{output}"
    );
    assert!(
        !stated
            .iter()
            .any(|(rule, _)| rule == "/repos/app/rules/one-resolver"),
        "{output}"
    );
}

#[test]
fn for_paths_reaches_a_repository_s_own_rule_through_a_file_or_a_pattern_under_its_mount() {
    let (board, _repository) = mounted();
    let rules = |paths: &[&str]| -> Vec<String> {
        let flags: Vec<&str> = paths.iter().flat_map(|path| ["--paths", path]).collect();
        let output = board.call("rules.for-paths", &flags);
        (output["rules"].as_array().unwrap().iter())
            .map(|row| row["rule"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(rules(&["/repos/app/docs/a.md"]), ["/repos/app/rules/docs"]);
    assert_eq!(
        rules(&["/repos/app/docs/new/**"]),
        ["/repos/app/rules/docs"]
    );
    assert_eq!(
        rules(&["/repos/**"]),
        [
            "/repos/app/rules/docs",
            "/repos/app/rules/small",
            "/rules/app/one-resolver",
            "/rules/rust/short"
        ],
        "a pattern whose prefix holds the mount reaches the mount's rules"
    );
    assert_eq!(rules(&["/docs/**"]), Vec::<String>::new());
}

#[test]
fn check_at_a_mount_measures_its_own_budget_and_check_at_the_root_lists_only_the_board_s_rules() {
    let (board, _repository) = mounted();
    let output = board.call("rules.check", &["--path", "/repos/app"]);
    let measured: Vec<Value> = (output["measured"].as_array().unwrap().iter())
        .map(|row| json!([row["rule"], row["files"], row["used"]]))
        .collect();
    assert_eq!(
        measured,
        [json!([
            "/repos/app/rules/small",
            ["/repos/app/src/main.rs"],
            5
        ])],
        "{output}"
    );
    let stated: Vec<&str> = (output["stated"].as_array().unwrap().iter())
        .map(|row| row["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        stated,
        [
            "/repos/app/rules/docs",
            "/rules/app/one-resolver",
            "/rules/rust/short"
        ]
    );
    let root = board.call("rules.check", &[]);
    let rows: Vec<&str> = (["measured", "stated"].iter())
        .flat_map(|list| root[list].as_array().unwrap())
        .map(|row| row["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        rows,
        ["/rules/app/one-resolver", "/rules/rust/short"],
        "{root}"
    );
    let above = board.call("rules.check", &["--path", "/repos"]);
    let rows: Vec<&str> = (["measured", "stated"].iter())
        .flat_map(|list| above[list].as_array().unwrap())
        .map(|row| row["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        rows,
        ["/rules/app/one-resolver", "/rules/rust/short"],
        "no mount holds /repos, so it reads no repository's rules: {above}"
    );
}

#[test]
fn a_degraded_own_rule_fails_check_at_its_mount_and_for_path_leaves_it_out() {
    let board = board();
    // A repository that does not ship the rules schema, so Board cannot type its rule.
    let (repository, commit) = repository(
        &[],
        &[
            ("src/main.rs", "fn main() {}".to_owned()),
            (
                "rules/small.json",
                rule("Keep files small.", &["src/*"], &json!({})),
            ),
        ],
    );
    mount(&board, "repos/app.json", &repository, commit);
    assert_eq!(
        applying(&board, "/repos/app/src/main.rs"),
        Vec::<String>::new()
    );
    let refused = board.refusal("rules.check", &["--path", "/repos/app"]);
    assert_eq!(refused["code"], "rules::rule::degraded", "{refused}");
    let rules = refused["fields"]["rules"].to_string();
    assert!(rules.contains("/repos/app/rules/small"), "{refused}");
    assert_eq!(board.call("rules.check", &[])["passed"], true);
}

#[test]
fn a_rule_a_nested_mount_holds_belongs_to_that_mount_and_runs_from_its_root() {
    let board = board();
    let (library, at) = repository(
        &["rules"],
        &[
            ("src/lib.rs", "pub fn f() {}".to_owned()),
            (
                "rules/lib.json",
                rule("Keep the library small.", &["src/*"], &json!({})),
            ),
        ],
    );
    let (app, commit) = repository(
        &["rules"],
        &[
            ("src/main.rs", "fn main() {}".to_owned()),
            (
                "repos/lib.json",
                board_scenario::seed::mount_of(&library.path(), at),
            ),
        ],
    );
    mount(&board, "repos/app.json", &app, commit);
    assert_eq!(
        applying(&board, "/repos/app/src/main.rs"),
        Vec::<String>::new(),
        "the library's rule on src/* does not reach the app's src"
    );
    assert_eq!(
        applying(&board, "/repos/app/repos/lib/src/lib.rs"),
        ["/repos/app/repos/lib/rules/lib"]
    );
    let output = board.call("rules.check", &["--path", "/repos/app"]);
    let stated: Vec<&str> = (output["stated"].as_array().unwrap().iter())
        .map(|row| row["rule"].as_str().unwrap())
        .collect();
    assert_eq!(stated, ["/repos/app/repos/lib/rules/lib"], "{output}");
}

#[test]
fn a_mount_board_cannot_read_is_named_with_board_s_code_and_its_readable_twin_is_not() {
    let (board, _repository) = mounted();
    let readable = board.read("repos/app.json");
    let mut pointer: Value = serde_json::from_str(&readable).unwrap();
    pointer["commit"] = json!("9".repeat(40));
    board.write("repos/app.json", &pointer.to_string());
    let missing = "board::mount::commit_missing";
    // A path through the mount reaches Board's refusal, so the call fails.
    for (target, flags) in [
        ("rules.for-path", ["--path", "/repos/app/src/main.rs"]),
        ("rules.check", ["--path", "/repos/app/src"]),
    ] {
        let refused = board.refusal(target, &flags);
        assert_eq!(refused["fields"]["code"], missing, "{target}: {refused}");
    }
    // A pattern reaches no file through the mount, so the answer names it.
    let output = board.call("rules.for-paths", &["--paths", "/repos/app/src/**"]);
    assert_eq!(output["warnings"][0]["code"], missing, "{output}");
    assert!(
        (output["warnings"][0]["detail"].as_str().unwrap()).contains("/repos/app"),
        "{output}"
    );
    let rules: Vec<&str> = (output["rules"].as_array().unwrap().iter())
        .map(|row| row["rule"].as_str().unwrap())
        .collect();
    assert_eq!(rules, ["/rules/app/one-resolver", "/rules/rust/short"]);
    board.write("repos/app.json", &readable);
    let output = board.call("rules.for-paths", &["--paths", "/repos/app/src/**"]);
    assert_eq!(output.get("warnings"), None, "{output}");
}
