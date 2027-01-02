//! `board conflicts list` and `board conflicts clear`: listing and removing
//! `board/conflict/v1` receipts under `/conflicts/`.

use super::*;

fn conflict_json(path: &str, kind: &str, kept: &str, seed: u8) -> String {
    let id = |byte: u8| ObjectId::Sha1([byte; 20]).to_string();
    json!({
        "$type": "board/conflict/v1",
        "path": path,
        "kind": kind,
        "kept": kept,
        "base": id(seed),
        "local": {
            "blob": id(seed.wrapping_add(1)),
            "commit": id(seed.wrapping_add(2)),
            "author": "Ana <ana@example.com>",
        },
        "remote": {
            "blob": id(seed.wrapping_add(3)),
            "commit": id(seed.wrapping_add(4)),
            "author": "Ben <ben@example.com>",
        },
    })
    .to_string()
}

fn seeded_conflicts() -> Scenario {
    let scenario = Scenario::board();
    scenario.identified();
    let c1 = conflict_json("repos/notes-personal.json", "both_changed", "remote", 1);
    let c2 = conflict_json("repos/notes-personal.json", "both_changed", "remote", 10);
    let c3 = conflict_json("tasks/a.json", "edit_delete", "local", 20);
    let non_conflict = r#"{"$type": "other/note/v1", "path": "tasks/a.json"}"#;
    scenario.commit(&[
        (".board/board.json", CONFIG),
        ("conflicts/aaa111.json", &c1),
        ("conflicts/bbb222.json", &c2),
        ("conflicts/ccc333.json", &c3),
        ("conflicts/malformed.json", "not json {"),
        ("conflicts/other.json", non_conflict),
    ]);
    scenario
        .write("conflicts/aaa111.json", Item::File(&c1))
        .write("conflicts/bbb222.json", Item::File(&c2))
        .write("conflicts/ccc333.json", Item::File(&c3))
        .write("conflicts/malformed.json", Item::File("not json {"))
        .write("conflicts/other.json", Item::File(non_conflict));
    scenario
}

#[test]
fn conflicts_list_reports_empty_when_no_conflicts_directory_exists() {
    let scenario = board();
    let plain = board_in(scenario.workdir(), &["conflicts", "list"]);
    assert_eq!(plain.code, 0, "{}", text(&plain.stderr));
    assert_eq!(text(&plain.stdout), "0 conflicts across 0 paths\n");
    assert!(
        text(&plain.stderr).contains("no conflict record is listed"),
        "{}",
        text(&plain.stderr)
    );
    let as_json = board_in(scenario.workdir(), &["conflicts", "list", "--json"]);
    assert_eq!(as_json.code, 0, "{}", text(&as_json.stderr));
    let doc = json(&as_json);
    assert_eq!(doc["schema"], "board/conflicts-list-report/v2");
    assert_eq!(doc["data"], json!([]));
    assert_eq!(doc["total"], 0);
    assert_eq!(doc["summary"], json!({"conflicts": 0, "paths": {}}));
}

#[test]
fn conflicts_list_shows_target_kind_kept_record_summary_and_filters_by_path() {
    let scenario = seeded_conflicts();
    let plain = board_in(scenario.workdir(), &["conflicts", "list"]);
    assert_eq!(plain.code, 0, "{}", text(&plain.stderr));
    let stdout = text(&plain.stdout);
    assert!(
        stdout.contains("repos/notes-personal.json both_changed kept=remote /conflicts/aaa111\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("repos/notes-personal.json both_changed kept=remote /conflicts/bbb222\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("tasks/a.json edit_delete kept=local /conflicts/ccc333\n"),
        "{stdout}"
    );
    assert!(stdout.contains("3 conflicts across 2 paths"), "{stdout}");
    assert!(!stdout.contains("malformed"), "{stdout}");
    assert!(!stdout.contains("other"), "{stdout}");

    let as_json = board_in(scenario.workdir(), &["conflicts", "list", "--json"]);
    assert_eq!(as_json.code, 0, "{}", text(&as_json.stderr));
    let doc = json(&as_json);
    assert_eq!(doc["total"], 3);
    assert_eq!(
        doc["summary"],
        json!({
            "conflicts": 3,
            "paths": {
                "repos/notes-personal.json": 2,
                "tasks/a.json": 1,
            }
        })
    );

    // Filter by logical path without .json or repo-relative path with .json.
    for filter in ["/repos/notes-personal", "repos/notes-personal.json"] {
        let filtered = board_in(
            scenario.workdir(),
            &["conflicts", "list", "--path", filter, "--json"],
        );
        assert_eq!(filtered.code, 0, "{}", text(&filtered.stderr));
        let doc = json(&filtered);
        assert_eq!(doc["total"], 2, "{filter}: {doc}");
    }

    // Pagination respects --limit.
    let limited = board_in(scenario.workdir(), &["conflicts", "list", "--limit", "1"]);
    assert_eq!(limited.code, 0, "{}", text(&limited.stderr));
    assert!(
        text(&limited.stderr).contains("1 of 3 conflict records"),
        "{}",
        text(&limited.stderr)
    );
}

#[test]
fn conflicts_clear_by_record_path_removes_only_named_records_and_refuses_non_conflict_with_twin() {
    let scenario = seeded_conflicts();
    // Refusal: non-conflict record at /conflicts/other.
    let bad = board_in(
        scenario.workdir(),
        &["--json", "conflicts", "clear", "/conflicts/other"],
    );
    assert_eq!(bad.code, 1);
    assert_eq!(json(&bad)["code"], "board::ref::wrong_type");
    // Refusal: missing record path.
    let missing = board_in(
        scenario.workdir(),
        &["--json", "conflicts", "clear", "/conflicts/missing"],
    );
    assert_eq!(missing.code, 1);
    assert_eq!(json(&missing)["code"], "board::path::not_found");
    // Admitted twin: valid conflict record path removes it in one commit.
    let cleared = board_in(
        scenario.workdir(),
        &["--json", "conflicts", "clear", "/conflicts/ccc333"],
    );
    assert_eq!(cleared.code, 0, "{}", text(&cleared.stderr));
    let doc = json(&cleared);
    assert_eq!(doc["schema"], "board/conflicts-clear-report/v2");
    assert_eq!(doc["data"]["count"], 1);
    assert_eq!(doc["data"]["cleared"][0]["record"], "/conflicts/ccc333");
    assert!(doc["data"]["commit"].is_string());
    assert!(!scenario.workdir().join("conflicts/ccc333.json").exists());
    assert!(scenario.workdir().join("conflicts/aaa111.json").exists());
    assert!(scenario.workdir().join("conflicts/malformed.json").exists());
}

#[test]
fn conflicts_clear_by_target_path_removes_matching_receipts_in_one_commit() {
    let scenario = seeded_conflicts();
    let before = scenario.head().unwrap().id;
    let cleared = board_in(
        scenario.workdir(),
        &[
            "--json",
            "conflicts",
            "clear",
            "--path",
            "/repos/notes-personal",
        ],
    );
    assert_eq!(cleared.code, 0, "{}", text(&cleared.stderr));
    let doc = json(&cleared);
    assert_eq!(doc["data"]["count"], 2);
    let commit = doc["data"]["commit"].as_str().unwrap();
    assert_ne!(commit, before.to_string());
    assert_eq!(scenario.head().unwrap().parents, [before]);
    assert!(!scenario.workdir().join("conflicts/aaa111.json").exists());
    assert!(!scenario.workdir().join("conflicts/bbb222.json").exists());
    assert!(scenario.workdir().join("conflicts/ccc333.json").exists());
    // Remaining list shows only tasks/a.json.
    let listed = board_in(scenario.workdir(), &["conflicts", "list", "--json"]);
    assert_eq!(json(&listed)["total"], 1);
}

#[test]
fn conflicts_clear_all_sweeps_all_conflict_receipts_leaves_non_conflicts_and_is_idempotent() {
    let scenario = seeded_conflicts();
    let cleared = board_in(
        scenario.workdir(),
        &[
            "--json",
            "conflicts",
            "clear",
            "--all",
            "-m",
            "Clear stale conflicts",
        ],
    );
    assert_eq!(cleared.code, 0, "{}", text(&cleared.stderr));
    let doc = json(&cleared);
    assert_eq!(doc["data"]["count"], 3);
    assert!(doc["data"]["commit"].is_string());
    assert!(!scenario.workdir().join("conflicts/aaa111.json").exists());
    assert!(!scenario.workdir().join("conflicts/bbb222.json").exists());
    assert!(!scenario.workdir().join("conflicts/ccc333.json").exists());
    // Malformed and non-conflict files are untouched.
    assert!(scenario.workdir().join("conflicts/malformed.json").exists());
    assert!(scenario.workdir().join("conflicts/other.json").exists());

    // Running --all again does nothing and makes no commit.
    let head = scenario.head().unwrap().id;
    let again = board_in(
        scenario.workdir(),
        &["--json", "conflicts", "clear", "--all"],
    );
    assert_eq!(again.code, 0, "{}", text(&again.stderr));
    assert_eq!(json(&again)["data"]["count"], 0);
    assert_eq!(json(&again)["data"]["commit"], Value::Null);
    assert_eq!(scenario.head().unwrap().id, head);
}

#[test]
fn conflicts_clear_refuses_missing_or_conflicting_selection_flags() {
    let scenario = seeded_conflicts();
    let none = board_in(scenario.workdir(), &["conflicts", "clear"]);
    assert_eq!(none.code, 2);
    let both = board_in(
        scenario.workdir(),
        &["conflicts", "clear", "--all", "--path", "tasks/a.json"],
    );
    assert_eq!(both.code, 2);
}

#[test]
fn sync_conflict_is_listed_and_cleared_end_to_end() {
    let (_remote, a, b) = super::sync::clones();
    let put = |clone: &Scenario, body: &str| {
        let out = board_with(
            clone.workdir(),
            None,
            &["put", "/projects/p"],
            body.as_bytes(),
        );
        assert_eq!(out.code, 0, "{}", text(&out.stderr));
    };
    put(&a, r#"{"$type": "lr/project/v1", "owner": "a"}"#);
    put(&b, r#"{"$type": "lr/project/v1", "owner": "b"}"#);
    assert_eq!(board_in(a.workdir(), &["sync"]).code, 0);
    let synced = board_in(b.workdir(), &["sync", "--json"]);
    assert_eq!(synced.code, 0, "{}", text(&synced.stderr));
    assert_eq!(
        json(&synced)["data"]["conflicts"].as_array().unwrap().len(),
        1
    );

    let listed = board_in(b.workdir(), &["conflicts", "list", "--json"]);
    assert_eq!(listed.code, 0, "{}", text(&listed.stderr));
    let doc = json(&listed);
    assert_eq!(doc["total"], 1);
    assert_eq!(doc["data"][0]["path"], "projects/p.json");
    assert_eq!(doc["data"][0]["kind"], "both_changed");
    assert_eq!(doc["data"][0]["kept"], "remote");

    let cleared = board_in(
        b.workdir(),
        &["conflicts", "clear", "--path", "/projects/p", "--json"],
    );
    assert_eq!(cleared.code, 0, "{}", text(&cleared.stderr));
    assert_eq!(json(&cleared)["data"]["count"], 1);

    let after = board_in(b.workdir(), &["conflicts", "list", "--json"]);
    assert_eq!(after.code, 0, "{}", text(&after.stderr));
    assert_eq!(json(&after)["total"], 0);
}
