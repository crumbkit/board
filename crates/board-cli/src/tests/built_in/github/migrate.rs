//! `github.migrate` rewrites each v1 pull and issue record as v2 at the
//! same path, with the repository records they name, one commit per type,
//! and lists what it leaves.

use super::*;

/// The v1 record of `kind`, `pull` or `issue`, of `owner/repo#number`.
fn v1(kind: &str, owner: &str, repo: &str, number: u64) -> String {
    let page = if kind == "pull" { "pull" } else { "issues" };
    json!({
        "$type": format!("github/{kind}/v1"),
        "owner": owner,
        "repo": repo,
        "number": number,
        "url": format!("https://github.com/{owner}/{repo}/{page}/{number}"),
        "title": "Add a widget",
    })
    .to_string()
}

/// A board holding two v1 pull records of octo/widgets and one v1 issue
/// record of octo/gadgets, committing each write.
fn held() -> Board {
    let board = board();
    board
        .board
        .write(
            "gh/octo/widgets/pulls/1.json",
            &v1("pull", "octo", "widgets", 1),
        )
        .write(
            "gh/octo/widgets/pulls/2.json",
            &v1("pull", "octo", "widgets", 2),
        )
        .write(
            "gh/octo/gadgets/issues/3.json",
            &v1("issue", "octo", "gadgets", 3),
        );
    board.board.committing();
    board
}

#[test]
fn migrate_lists_each_rewrite_and_the_missing_repository_records_and_writes_nothing() {
    let board = held();
    let before = board.board.head();
    let output = board.board.call("github.migrate", &[]);
    assert_eq!(
        output,
        json!({
            "applied": false,
            "rewritten": [
                {
                    "path": "/gh/octo/widgets/pulls/1",
                    "from": "github/pull/v1",
                    "to": "github/pull/v2",
                    "repository": "/repositories/octo/widgets",
                },
                {
                    "path": "/gh/octo/widgets/pulls/2",
                    "from": "github/pull/v1",
                    "to": "github/pull/v2",
                    "repository": "/repositories/octo/widgets",
                },
                {
                    "path": "/gh/octo/gadgets/issues/3",
                    "from": "github/issue/v1",
                    "to": "github/issue/v2",
                    "repository": "/repositories/octo/gadgets",
                },
            ],
            "total": 3,
            "truncated": false,
            "repositories": ["/repositories/octo/widgets", "/repositories/octo/gadgets"],
            "refused": [],
            "unread": [],
            "elsewhere": [],
            "command": "board github migrate --apply",
        })
    );
    assert_eq!(board.board.head(), before);
    assert!(!board.exists("repositories"));
}

#[test]
fn apply_rewrites_each_type_in_one_bulk_commit_and_a_second_apply_writes_nothing() {
    let board = held();
    let commits = board.board.board.history().len();
    let output = board.board.call("github.migrate", &["--apply", "true"]);
    assert_eq!(
        (&output["applied"], &output["total"], &output["command"]),
        (&json!(true), &json!(3), &Value::Null)
    );
    let history = board.board.board.history();
    assert_eq!(history.len(), commits + 2, "one commit per type");
    let last = board.board.message();
    assert!(
        last.contains("Board-Bulk: migrate github/issue/v1 to github/issue/v2"),
        "{last}"
    );
    assert_eq!(
        board.read("gh/octo/widgets/pulls/1.json"),
        json!({
            "$type": "github/pull/v2",
            "repository": "/repositories/octo/widgets",
            "number": 1,
            "title": "Add a widget",
        })
    );
    assert_eq!(
        board.read("gh/octo/gadgets/issues/3.json")["$type"],
        "github/issue/v2"
    );
    for remote in ["octo/widgets", "octo/gadgets"] {
        assert_eq!(
            board.read(&format!("repositories/{remote}.json")),
            json!({"$type": "board/repo/v2", "remote": remote})
        );
    }
    let checked = board.board.json(&["check"]);
    assert_eq!(checked["summary"]["degraded"], 0, "{checked}");
    let again = board.board.call("github.migrate", &["--apply", "true"]);
    assert_eq!(
        (&again["total"], &again["repositories"]),
        (&json!(0), &json!([]))
    );
    assert_eq!(board.board.board.history().len(), commits + 2);
}

#[test]
fn a_v1_record_at_another_path_is_unread_its_type_is_left_and_the_other_type_migrates() {
    let board = held();
    board.board.write(
        "gh/octo/widgets/pulls/9.json",
        &v1("pull", "octo", "widgets", 8),
    );
    let output = board.board.call("github.migrate", &["--apply", "true"]);
    assert_eq!(output["refused"], json!(["github/pull/v1"]));
    assert_eq!(
        (&output["unread"][0]["path"], &output["unread"][0]["code"]),
        (
            &json!("/gh/octo/widgets/pulls/9"),
            &json!("github::record::path_mismatch")
        )
    );
    assert_eq!(
        board.read("gh/octo/widgets/pulls/1.json")["$type"],
        "github/pull/v1"
    );
    assert_eq!(
        board.read("gh/octo/gadgets/issues/3.json")["$type"],
        "github/issue/v2"
    );
    assert!(!board.exists("repositories/octo/widgets.json"));
    board.board.delete("gh/octo/widgets/pulls/9.json");
    let output = board.board.call("github.migrate", &["--apply", "true"]);
    assert_eq!(
        (&output["refused"], &output["total"]),
        (&json!([]), &json!(2))
    );
    assert_eq!(
        board.read("gh/octo/widgets/pulls/1.json")["$type"],
        "github/pull/v2"
    );
}

#[test]
fn a_file_at_a_repository_path_that_is_not_its_record_leaves_the_type_that_names_it() {
    let board = held();
    board.board.write(
        "repositories/octo/widgets.json",
        r#"{"$type": "board/repo/v2", "remote": "octo/gadgets"}"#,
    );
    let output = board.board.call("github.migrate", &[]);
    assert_eq!(
        (&output["refused"], &output["unread"][0]["code"]),
        (
            &json!(["github/pull/v1"]),
            &json!("board::repo::path_mismatch")
        )
    );
    assert_eq!(output["total"], 1, "{output}");
}

#[test]
fn a_v1_record_in_a_mounted_board_is_listed_with_the_command_for_that_board_and_left() {
    let board = held();
    let (mounted, commit) = repository(
        &["github"],
        &[(
            "gh/octo/elsewhere/pulls/4.json",
            v1("pull", "octo", "elsewhere", 4),
        )],
    );
    mount(&board.board, "team.json", &mounted, commit);
    let output = board.board.call("github.migrate", &["--apply", "true"]);
    let elsewhere = &output["elsewhere"];
    assert_eq!(
        (&elsewhere[0]["path"], &elsewhere[0]["records"]),
        (&json!("/team/gh/octo/elsewhere/pulls/4"), &json!(1)),
        "{output}"
    );
    let command = elsewhere[0]["command"].as_str().unwrap();
    assert!(
        command.starts_with("board -C ") && command.ends_with(" github migrate --apply"),
        "{command}"
    );
    assert_eq!(output["total"], 3);
    assert!(!board.exists("team/gh"));
}

#[test]
fn a_repository_both_types_name_is_written_once_in_the_first_type_s_commit() {
    let board = held();
    board.board.write(
        "gh/octo/widgets/issues/5.json",
        &v1("issue", "octo", "widgets", 5),
    );
    let commits = board.board.board.history().len();
    let output = board.board.call("github.migrate", &["--apply", "true"]);
    assert_eq!(
        (
            &output["total"],
            &output["refused"],
            &output["repositories"]
        ),
        (
            &json!(4),
            &json!([]),
            &json!(["/repositories/octo/widgets", "/repositories/octo/gadgets"])
        ),
        "{output}"
    );
    assert_eq!(board.board.board.history().len(), commits + 2);
    for path in [
        "gh/octo/widgets/pulls/1.json",
        "gh/octo/widgets/issues/5.json",
        "gh/octo/gadgets/issues/3.json",
    ] {
        assert!(
            board.read(path)["$type"]
                .as_str()
                .is_some_and(|found| found.ends_with("/v2")),
            "{path}"
        );
    }
    assert_eq!(
        board.read("gh/octo/widgets/issues/5.json")["repository"],
        "/repositories/octo/widgets"
    );
}

#[test]
fn a_type_none_of_whose_records_reads_is_refused() {
    let board = held();
    board.board.write(
        "gh/octo/gadgets/issues/3.json",
        &v1("issue", "octo", "gadgets", 7),
    );
    let output = board.board.call("github.migrate", &["--apply", "true"]);
    assert_eq!(
        (
            &output["refused"],
            &output["unread"][0]["path"],
            &output["total"]
        ),
        (
            &json!(["github/issue/v1"]),
            &json!("/gh/octo/gadgets/issues/3"),
            &json!(2)
        ),
        "{output}"
    );
    assert_eq!(
        board.read("gh/octo/gadgets/issues/3.json")["$type"],
        "github/issue/v1"
    );
    assert_eq!(
        board.read("gh/octo/widgets/pulls/1.json")["$type"],
        "github/pull/v2"
    );
}
