//! `board rules report` through the binary: a controls board with imposed
//! rules, groups and a compliance suite, mounting a repository that holds
//! rules of its own, prints one `rules/report/v3` document that the schema
//! `board schemas show` prints admits.

use board_scenario::seed::mount_of;

use super::*;

/// A rule of `requirement` on the mounted repository's `paths`, with
/// `fields` added.
fn imposed(requirement: &str, paths: &[&str], fields: &Value) -> String {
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

/// A `rules/group/v1` record of `members`.
fn group(title: &str, members: &[&str]) -> String {
    json!({"$type": "rules/group/v1", "title": title, "purpose": "A test.", "members": members})
        .to_string()
}

/// A board that enables rules and runs, imposing a budget on the mounted
/// repository's Rust files, which it breaches, a rule it also holds with
/// another requirement, and a Go rule that reaches nothing; a group of the
/// Rust rules; and the repository mounted at /repos/app, holding its own
/// copy of the shared rule and one rule the imposed set lacks.
fn controls() -> (Fixture, Scenario, ObjectId) {
    let board = Fixture::enabling(&["rules", "runs"]);
    let words = json!({"checker": {"check": "budget", "unit": "words", "max": 2}});
    board
        .write(
            "rules/rust/short.json",
            &imposed("Keep Rust files short.", &["repos/app/src/*"], &words),
        )
        .write(
            "rules/rust/shared.json",
            &imposed("Name things well.", &["repos/app/src/*"], &json!({})),
        )
        .write(
            "rules/go/vet.json",
            &imposed("Vet Go.", &["repos/app/*.go"], &json!({})),
        )
        .write("rules/groups/rust.json", &group("Rust", &["/rules/rust/*"]));
    let own = |requirement: &str| imposed(requirement, &["src/*"], &json!({}));
    let (repository, commit) = repository(
        &["rules"],
        &[
            ("src/main.rs", "fn main() { run(); }".to_owned()),
            ("rules/rust/shared.json", own("Name things clearly.")),
            (
                "rules/extra.json",
                own("Something only this repository wants."),
            ),
        ],
    );
    mount(&board, "repos/app.json", &repository, commit);
    (board, repository, commit)
}

/// The report of /repos/app named `owner/app`, through `board call`.
fn reported(board: &Fixture) -> Value {
    board.call(
        "rules.report",
        &["--path", "/repos/app", "--repository", "owner/app"],
    )
}

/// The schema of `name` that `board plugin enable rules` wrote into the
/// board's `.board/types/`, compiled.
fn shown(board: &Fixture, name: &str) -> board_validate::Schema {
    let text = board.read(&format!(".board/types/{name}.schema.json"));
    board_validate::Schema::compile(serde_json::from_str(&text).unwrap()).unwrap()
}

#[test]
fn the_report_lists_imposed_and_own_rules_rolls_up_the_group_and_names_the_drift() {
    let (board, _repository, commit) = controls();
    let report = reported(&board);
    let rows: Vec<(&Value, &Value, &Value)> = (report["rules"].as_array().unwrap().iter())
        .map(|row| (&row["id"], &row["source"], &row["result"]))
        .collect();
    assert_eq!(
        rows,
        [
            (
                &json!("/rules/rust/shared"),
                &json!("imposed"),
                &json!("written")
            ),
            (
                &json!("/rules/rust/short"),
                &json!("imposed"),
                &json!("over")
            ),
            (
                &json!("/rules/extra"),
                &json!("repository"),
                &json!("written")
            ),
            (
                &json!("/rules/rust/shared"),
                &json!("repository"),
                &json!("written")
            ),
        ],
        "{report}"
    );
    let short = &report["rules"][1];
    assert_eq!(
        short["files"],
        json!(["/src/main.rs"]),
        "paths from the repository's root"
    );
    assert_eq!((&short["used"], &short["max"]), (&json!(5), &json!(2)));
    assert_eq!(short["groups"], json!(["/rules/groups/rust"]));
    assert_eq!(
        report["groups"],
        json!([{
            "id": "/rules/groups/rust",
            "title": "Rust",
            "state": "failing",
            "counts": {
                "within": 0, "over": 1, "behind": 0, "zero": 0, "not_zero": 0, "no_run": 0,
                "stale": 0, "missing_measure": 0, "matched": 0, "unlinked": 0, "missing": 0,
                "lacking": 0, "written": 2, "unmeasured": 0, "unreadable": 0,
            },
            "suites": {"pass": 0, "fail": 0, "no_run": 0},
        }])
    );
    assert_eq!(
        report["drift"],
        json!({
            "extra": ["/rules/extra"],
            "differs": [{"id": "/rules/rust/shared", "fields": ["requirement"]}],
            "not_reached": ["/rules/go/vet"],
        })
    );
    assert_eq!(
        report["repository"]["name"], "owner/app",
        "{}",
        report["repository"]
    );
    assert_eq!(report["repository"]["commit"], commit.to_string());
    assert_eq!(report["repository"]["uncommitted"], false);
    assert_eq!(report["source_run"], Value::Null);
    let version = report["board"]["version"].as_str().unwrap();
    assert!(
        (version.split('.')).all(|part| part.parse::<u64>().is_ok()),
        "{version}"
    );
    shown(&board, "rules/report/v3").validate(&report).unwrap();
}

#[test]
fn a_clone_with_no_origin_is_refused_with_no_repository_and_its_twin_with_an_origin_is_named() {
    let (board, repository, _commit) = controls();
    let refusal = board.refusal("rules.report", &["--path", "/repos/app"]);
    assert!(
        refusal.to_string().contains("rules::report::no_repository"),
        "{refusal}"
    );
    let config = std::fs::read_to_string(repository.workdir().join(".git/config")).unwrap();
    let origin = "[remote \"origin\"]\n\turl = git@github.com:Owner/App.git\n";
    repository.write(".git/config", Item::File(&format!("{config}{origin}")));
    let report = board.call("rules.report", &["--path", "/repos/app"]);
    assert_eq!(report["repository"]["name"], "owner/app");
}

#[test]
fn board_rules_report_prints_the_document_and_exits_0_with_a_failing_rule() {
    let (board, _repository, _commit) = controls();
    let output = board.run(&[
        "rules",
        "report",
        "--path",
        "/repos/app",
        "--repository",
        "owner/app",
    ]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["$type"], "rules/report/v3");
    assert_eq!(report["rules"][1]["result"], "over");
}

#[test]
fn a_report_in_github_actions_names_its_run_and_one_with_a_malformed_variable_says_so() {
    let (board, _repository, _commit) = controls();
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let mut variables = [
        ("GITHUB_REPOSITORY", "owner/app"),
        ("GITHUB_RUN_ID", "12345"),
        ("GITHUB_RUN_NUMBER", "7"),
        ("GITHUB_SHA", sha),
    ];
    let arguments = [
        "--json",
        "call",
        "rules.report",
        "--path",
        "/repos/app",
        "--repository",
        "owner/app",
    ];
    let output = board.run_inheriting(&arguments, "", &variables);
    let report = json(&output)["data"]["output"].clone();
    assert_eq!(
        report["source_run"],
        json!({"repository": "owner/app", "run_id": 12345, "run_number": 7, "commit": sha})
    );
    variables[2] = ("GITHUB_RUN_NUMBER", "seven");
    let output = board.run_inheriting(&arguments, "", &variables);
    let report = json(&output)["data"]["output"].clone();
    assert_eq!(report["source_run"], Value::Null);
    assert_eq!(
        report["refused"][0]["code"],
        "rules::report::ci_env_invalid"
    );
}

#[test]
fn help_for_the_report_shows_its_example_commands() {
    let board = board();
    let help = board.run(&["rules", "report", "-h"]);
    assert_eq!(help.code, 0, "{}", text(&help.stderr));
    let help = text(&help.stdout);
    for example in [
        "board --checkout rules report --path /repos/app > rules-report.json",
        "board rules report --path /repos/app --repository owner/app",
        "board rules report --path /repos/app --imposed /rules/imposed",
        "board rules report --path /",
        "board schemas show rules/report/v3",
    ] {
        assert!(help.contains(example), "{example}: {help}");
    }
}

/// The newest run of a compliance suite on a repository of four commits,
/// whose one run is on the first, in a board mounting a clone of the
/// repository at its last commit: a whole clone, or with `depth` a shallow
/// one of that depth, as `actions/checkout` makes.
#[expect(
    clippy::disallowed_methods,
    reason = "the test clones the repository with git, shallow or whole, as a CI checkout does"
)]
fn counted(depth: Option<&str>) -> Value {
    let repository = Scenario::new();
    let first = repository.commit(&[("a", "0")]);
    for at in 1..=3 {
        repository.commit(&[("a", &at.to_string())]);
    }
    let head = repository.head().unwrap().id;
    let clones = Scenario::new();
    let clone = clones.workdir().join("app");
    let source = format!("file://{}", repository.path());
    let mut arguments = vec!["clone", "-q"];
    if let Some(depth) = depth {
        arguments.extend(["--depth", depth]);
    }
    arguments.extend([source.as_str(), clone.to_str().unwrap()]);
    let made = std::process::Command::new("git")
        .args(&arguments)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let board = Fixture::enabling(&["rules", "runs"]);
    board
        .write("repos/app.json", &mount_of(clone.to_str().unwrap(), head))
        .write(
            "suites/app.json",
            &json!({
                "$type": "runs/suite/v1",
                "subjects": ["owner/app"],
                "kind": "compliance",
                "method": "Check the repository.",
            })
            .to_string(),
        )
        .write(
            "suites/app/runs/1.json",
            &json!({
                "$type": "runs/run/v1",
                "suite": "/suites/app",
                "started": "2026-11-25T10:00:00Z",
                "scope": "full",
                "dirty": false,
                "versions": {"commit": first.to_string()},
                "results": [],
            })
            .to_string(),
        );
    let report = reported(&board);
    drop(clones);
    report["suites"][0]["run"].clone()
}

#[test]
fn a_whole_clone_counts_the_commits_since_the_run_and_a_depth_1_clone_says_the_run_commit_is_missing()
 {
    let whole = counted(None);
    assert_eq!(
        (&whole["commits_since"], &whole["commits_since_code"]),
        (&json!(3), &Value::Null),
        "{whole}"
    );
    let shallow = counted(Some("1"));
    assert_eq!(
        (&shallow["commits_since"], &shallow["commits_since_code"]),
        (&Value::Null, &json!("rules::report::run_commit_missing")),
        "{shallow}"
    );
}

#[test]
fn a_mounted_repository_s_report_gives_body_targets_the_judging_suite_and_the_owing_pull_request() {
    let board = Fixture::enabling(&["rules", "runs", "boundary", "github"]);
    let body = json!({"$type": "rules/rule/v1", "requirement": "No names.", "purpose": "A test."});
    let boundary = |rule: &str, from: &str| {
        json!({
            "$type": "boundary/boundary/v1",
            "to": "github:*",
            "from": [from],
            "actions": ["github.pr-create"],
            "checks": [{"rule": rule, "parts": ["pr.*"]}],
        })
        .to_string()
    };
    let owed = json!({
        "checker": {"check": "version", "at_least": "1.0", "capture": "version = \"([0-9.]+)\""},
        "kind": "obligation",
        "owed_by": "/github/owner/app/pulls/1460",
        "judged_by": "/suites/review",
    });
    board
        .write("rules/pr/names.json", &body.to_string())
        .write("rules/pr/elsewhere.json", &body.to_string())
        .write(
            "rules/rust/pinned.json",
            &imposed("Pin a release.", &["repos/app/Cargo.toml"], &owed),
        )
        .write(
            "boundaries/app.json",
            &boundary("/rules/pr/names", "/repos/app"),
        )
        .write(
            "boundaries/other.json",
            &boundary("/rules/pr/elsewhere", "/repos/other"),
        )
        .write(
            "suites/review.json",
            &json!({"$type": "runs/suite/v1", "method": "Review the repository."}).to_string(),
        )
        .write(
            "github/owner/app/pulls/1460.json",
            &json!({
                "$type": "github/pull/v2",
                "repository": "/repositories/owner/app",
                "number": 1460,
            })
            .to_string(),
        )
        .write(
            "repositories/owner/app.json",
            &json!({"$type": "board/repo/v2", "remote": "owner/app"}).to_string(),
        );
    let (repository, commit) = repository(
        &["rules"],
        &[("Cargo.toml", "version = \"1.9.8\"\n".to_owned())],
    );
    mount(&board, "repos/app.json", &repository, commit);
    let report = reported(&board);
    let rows: Vec<(&Value, &Value, &Value)> = (report["rules"].as_array().unwrap().iter())
        .map(|row| (&row["id"], &row["result"], &row["targets"]))
        .collect();
    assert_eq!(
        rows,
        [
            (
                &json!("/rules/pr/names"),
                &json!("written"),
                &json!(["body"])
            ),
            (
                &json!("/rules/rust/pinned"),
                &json!("within"),
                &json!(["file"])
            ),
        ],
        "{report}"
    );
    let pinned = &report["rules"][1];
    assert_eq!(
        pinned["pins"],
        json!([{"file": "/Cargo.toml", "line": 1, "found": "1.9.8"}])
    );
    assert_eq!(pinned["judged_by"], "/suites/review");
    assert_eq!(
        pinned["owed_by"],
        json!({
            "ref": "/github/owner/app/pulls/1460",
            "type": "github/pull/v2",
            "number": 1460,
            "url": "https://github.com/owner/app/pull/1460",
        })
    );
    assert_eq!(
        report["drift"]["not_reached"],
        json!(["/rules/pr/elsewhere"])
    );
    assert_eq!(report["refused"], json!([]), "{report}");
    shown(&board, "rules/report/v3").validate(&report).unwrap();
}

#[test]
fn a_repository_s_own_rule_looks_up_its_judging_suite_and_owing_pull_request_below_its_mount() {
    let board = Fixture::enabling(&["rules", "runs", "github"]);
    let own = json!({
        "$type": "rules/rule/v1",
        "requirement": "Review it.",
        "purpose": "A test.",
        "paths": ["src/*"],
        "kind": "obligation",
        "owed_by": "/gh/owner/app/pulls/7",
        "judged_by": "/suites/review",
    });
    let (repository, commit) = repository(
        &["rules", "runs", "github"],
        &[
            ("src/main.rs", "fn main() {}".to_owned()),
            ("rules/own.json", own.to_string()),
            (
                "suites/review.json",
                json!({"$type": "runs/suite/v1", "method": "Review the repository."}).to_string(),
            ),
            (
                "gh/owner/app/pulls/7.json",
                json!({
                    "$type": "github/pull/v2",
                    "repository": "/repositories/owner/app",
                    "number": 7,
                })
                .to_string(),
            ),
            (
                "repositories/owner/app.json",
                json!({"$type": "board/repo/v2", "remote": "owner/app"}).to_string(),
            ),
        ],
    );
    mount(&board, "repos/app.json", &repository, commit);
    let report = reported(&board);
    let [row] = report["rules"].as_array().unwrap().as_slice() else {
        panic!("one row: {report}")
    };
    assert_eq!(
        (&row["id"], &row["source"], &row["result"], &row["targets"]),
        (
            &json!("/rules/own"),
            &json!("repository"),
            &json!("written"),
            &json!(["file"])
        )
    );
    assert_eq!(row["judged_by"], "/suites/review");
    assert_eq!(
        row["owed_by"],
        json!({
            "ref": "/gh/owner/app/pulls/7",
            "type": "github/pull/v2",
            "number": 7,
            "url": "https://github.com/owner/app/pull/7",
        })
    );
    assert_eq!(report["refused"], json!([]), "{report}");
    shown(&board, "rules/report/v3").validate(&report).unwrap();
}

/// A board that enables rules and runs, mounting at /repos/app a
/// repository that holds its own rules: a budget its Rust file is within
/// and its twin it is over, a version rule its toolchain pin is behind, a
/// rule with no checker, one Board marks degraded, and two budgets on one
/// file each, of which `forget` can take one's blob away.
fn own_rules() -> (Fixture, Scenario) {
    let board = Fixture::enabling(&["rules", "runs"]);
    let rule = |paths: &[&str], fields: &Value| imposed("Own.", paths, fields);
    let words = |max: u64| json!({"checker": {"check": "budget", "unit": "words", "max": max}});
    let behind = json!({"checker": {"check": "version", "at_least": "1.99", "capture": "channel = \"([0-9.]+)\""}});
    let (repository, commit) = repository(
        &["rules"],
        &[
            ("src/main.rs", "fn main() { run(); }".to_owned()),
            ("rust-toolchain.toml", "channel = \"1.90\"\n".to_owned()),
            ("docs/gone.md", "a gone file".to_owned()),
            ("docs/kept.md", "a kept file".to_owned()),
            ("rules/budget/within.json", rule(&["src/*"], &words(99))),
            ("rules/budget/over.json", rule(&["src/*"], &words(1))),
            (
                "rules/version/behind.json",
                rule(&["rust-toolchain.toml"], &behind),
            ),
            ("rules/written.json", rule(&["src/*"], &json!({}))),
            (
                "rules/degraded.json",
                rule(&["src/*"], &json!({"applies_to": ["/nothing/here"]})),
            ),
            ("rules/docs/gone.json", rule(&["docs/gone.md"], &words(99))),
            ("rules/docs/kept.json", rule(&["docs/kept.md"], &words(99))),
        ],
    );
    mount(&board, "repos/app.json", &repository, commit);
    (board, repository)
}

#[test]
fn a_repository_s_own_rules_are_measured_over_its_files_as_imposed_rules_are() {
    let (board, _repository) = own_rules();
    let report = reported(&board);
    let rows: Vec<(&Value, &Value, &Value)> = (report["rules"].as_array().unwrap().iter())
        .map(|row| (&row["id"], &row["source"], &row["result"]))
        .collect();
    let own = |id: &str, result: &str| (json!(id), json!("repository"), json!(result));
    let expected = [
        own("/rules/budget/over", "over"),
        own("/rules/budget/within", "within"),
        own("/rules/degraded", "unreadable"),
        own("/rules/docs/gone", "within"),
        own("/rules/docs/kept", "within"),
        own("/rules/version/behind", "behind"),
        own("/rules/written", "written"),
    ];
    let expected: Vec<(&Value, &Value, &Value)> = expected
        .iter()
        .map(|(id, source, result)| (id, source, result))
        .collect();
    assert_eq!(rows, expected, "{report}");
    let row = |id: &str| {
        (report["rules"].as_array().unwrap().iter())
            .find(|row| row["id"] == id)
            .unwrap()
    };
    let over = row("/rules/budget/over");
    assert_eq!((&over["used"], &over["max"]), (&json!(5), &json!(1)));
    assert_eq!(over["files"], json!(["/src/main.rs"]));
    assert_eq!(row("/rules/budget/within")["used"], 5);
    let behind = row("/rules/version/behind");
    assert_eq!(
        behind["behind"],
        json!([{"file": "/rust-toolchain.toml", "line": 1, "found": "1.90"}])
    );
    assert_eq!(behind["pins"], behind["behind"]);
    assert_eq!(row("/rules/degraded")["code"], "board::ref::dangling");
    assert_eq!(row("/rules/written")["code"], Value::Null);
    assert!(
        !report.to_string().contains("\"unmeasured\""),
        "the report no longer writes unmeasured: {report}"
    );
    shown(&board, "rules/report/v3").validate(&report).unwrap();
}

#[test]
fn a_repository_s_own_rule_whose_file_cannot_be_read_is_unreadable_with_one_refusal_beside_its_readable_twin()
 {
    let (board, repository) = own_rules();
    super::scope::forget(&repository, "a gone file");
    let report = reported(&board);
    let row = |id: &str| {
        (report["rules"].as_array().unwrap().iter())
            .find(|row| row["id"] == id)
            .unwrap()
    };
    let gone = row("/rules/docs/gone");
    assert_eq!(gone["result"], "unreadable", "{report}");
    assert!(gone["code"].is_string(), "{gone}");
    assert_eq!(row("/rules/docs/kept")["result"], "within", "{report}");
    let refused: Vec<&Value> = (report["refused"].as_array().unwrap().iter())
        .filter(|refusal| refusal["rules"] == json!(["/rules/docs/gone"]))
        .collect();
    assert_eq!(refused.len(), 1, "{report}");
    assert_eq!(refused[0]["severity"], "refusal");
    assert!(
        refused[0]["message"]
            .as_str()
            .unwrap()
            .contains("docs/gone.md"),
        "{report}"
    );
    shown(&board, "rules/report/v3").validate(&report).unwrap();
}

/// A run of the suite `suite` that recorded `count`.
fn counted_run(suite: &str, count: u64) -> String {
    json!({
        "$type": "runs/run/v1",
        "suite": suite,
        "by": {"program": "claude-code"},
        "started": "1970-01-01T00:00:00Z",
        "scope": "full",
        "dirty": false,
        "results": [],
        "measures": {"count": count},
    })
    .to_string()
}

/// A board mounting at /repos/app a repository whose own zero rule names
/// its own `/suites/count`, whose one run counted 0; with `shadow`, the
/// mounting board also holds a `/suites/count`, whose run counted 3.
fn own_zero(shadow: bool) -> Value {
    let board = Fixture::enabling(&["rules", "runs"]);
    let suite = json!({"$type": "runs/suite/v1", "method": "Count it."}).to_string();
    if shadow {
        board
            .write("suites/count.json", &suite)
            .write("suites/count/runs/1.json", &counted_run("/suites/count", 3));
    }
    let zero =
        json!({"checker": {"check": "zero", "suite": "/suites/count", "measures": ["count"]}});
    let (repository, commit) = repository(
        &["rules", "runs"],
        &[
            ("src/main.rs", "fn main() {}".to_owned()),
            ("rules/zero.json", imposed("Own.", &["src/*"], &zero)),
            ("suites/count.json", suite.clone()),
            ("suites/count/runs/1.json", counted_run("/suites/count", 0)),
        ],
    );
    mount(&board, "repos/app.json", &repository, commit);
    let report = reported(&board);
    shown(&board, "rules/report/v3").validate(&report).unwrap();
    report
}

#[test]
fn a_repository_s_own_zero_rule_reads_its_suite_below_the_mount_and_never_the_mounting_board_s() {
    for shadow in [false, true] {
        let report = own_zero(shadow);
        let [row] = report["rules"].as_array().unwrap().as_slice() else {
            panic!("one row: {report}")
        };
        assert_eq!(
            (&row["id"], &row["result"]),
            (&json!("/rules/zero"), &json!("zero")),
            "with the mounting board's suite {shadow}: {report}"
        );
        assert_eq!(row["zero"]["suite"], "/suites/count", "{report}");
        assert_eq!(row["zero"]["measures"], json!({"count": 0}), "{report}");
        assert_eq!(report["refused"], json!([]), "{report}");
    }
}

#[test]
fn a_repository_s_own_version_rule_with_an_invalid_capture_is_unreadable_with_one_refusal_beside_its_valid_twin()
 {
    let board = Fixture::enabling(&["rules", "runs"]);
    let capture = |capture: &str| json!({"checker": {"check": "version", "at_least": "1", "capture": capture}});
    let (repository, commit) = repository(
        &["rules"],
        &[
            ("rust-toolchain.toml", "channel = \"1.90\"\n".to_owned()),
            (
                "rules/invalid.json",
                imposed("Own.", &["rust-toolchain.toml"], &capture("no group")),
            ),
            (
                "rules/valid.json",
                imposed(
                    "Own.",
                    &["rust-toolchain.toml"],
                    &capture("channel = \"([0-9.]+)\""),
                ),
            ),
        ],
    );
    mount(&board, "repos/app.json", &repository, commit);
    let report = reported(&board);
    let results: Vec<(&Value, &Value, &Value)> = (report["rules"].as_array().unwrap().iter())
        .map(|row| (&row["id"], &row["result"], &row["code"]))
        .collect();
    assert_eq!(
        results,
        [
            (
                &json!("/rules/invalid"),
                &json!("unreadable"),
                &json!("rules::capture::invalid")
            ),
            (&json!("/rules/valid"), &json!("within"), &Value::Null),
        ],
        "{report}"
    );
    let refused: Vec<(&Value, &Value, &Value)> = (report["refused"].as_array().unwrap().iter())
        .map(|refusal| (&refusal["code"], &refusal["severity"], &refusal["rules"]))
        .collect();
    assert_eq!(
        refused,
        [(
            &json!("rules::capture::invalid"),
            &json!("refusal"),
            &json!(["/rules/invalid"])
        )],
        "{report}"
    );
    shown(&board, "rules/report/v3").validate(&report).unwrap();
}

#[test]
fn a_suite_whose_runs_latest_refuses_counts_no_run_and_makes_its_group_stale_beside_a_passing_rule()
{
    // Without the runs plugin, runs.latest refuses every suite.
    let board = Fixture::enabling(&["rules"]);
    let words = json!({"checker": {"check": "budget", "unit": "words", "max": 99}});
    let suite = json!({
        "$type": "runs/suite/v1",
        "subjects": ["owner/app"],
        "kind": "compliance",
        "method": "Review the repository.",
    });
    board
        .write(
            "rules/within.json",
            &imposed("Short.", &["repos/app/src/*"], &words),
        )
        .write("suites/a-review.json", &suite.to_string())
        .write(
            "rules/groups/mixed.json",
            &group("Mixed", &["/rules/within", "/suites/a-review"]),
        )
        .write("rules/groups/rule.json", &group("Rule", &["/rules/within"]));
    let (repository, commit) =
        repository(&["rules"], &[("src/main.rs", "fn main() {}".to_owned())]);
    mount(&board, "repos/app.json", &repository, commit);
    let report = reported(&board);
    let [suite] = report["suites"].as_array().unwrap().as_slice() else {
        panic!("one suite: {report}")
    };
    assert!(suite["code"].is_string(), "{report}");
    assert_eq!(suite["run"], Value::Null, "{report}");
    let states: Vec<(&Value, &Value, &Value)> = (report["groups"].as_array().unwrap().iter())
        .map(|group| (&group["id"], &group["state"], &group["suites"]))
        .collect();
    assert_eq!(
        states,
        [
            (
                &json!("/rules/groups/mixed"),
                &json!("stale"),
                &json!({"pass": 0, "fail": 0, "no_run": 1})
            ),
            (
                &json!("/rules/groups/rule"),
                &json!("passing"),
                &json!({"pass": 0, "fail": 0, "no_run": 0})
            ),
        ],
        "{report}"
    );
    shown(&board, "rules/report/v3").validate(&report).unwrap();
}
