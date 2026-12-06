//! `pr-create`, `pr-edit`, `comment` and `issue-create`: what each sends to
//! gh, and what it says when a step after the send fails.

use super::desk::{Desk, executable, put_file, remove};
use super::merge::{CHANGE, HEAD, REPO, TESTED, change};
use super::*;

const PULL_URL: &str = "https://github.com/Octo/Widgets/pull/12";
const ISSUE_URL: &str = "https://github.com/Octo/Widgets/issues/7";

/// The code of a call that failed.
fn failed((ran, document): (Output, Value)) -> (u8, Value) {
    (ran.code, document["code"].clone())
}

#[test]
fn pr_create_pushes_opens_the_pull_request_and_writes_its_record() {
    let desk = Desk::new();
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    let sha = desk.commit("Add a lever");
    desk.gh_answers(
        &json!(format!("Creating pull request\n{PULL_URL}\n")),
        0,
        "",
    );
    let flags = [
        "--title",
        "Add a lever",
        "--body",
        "Levers lift.",
        "--base",
        "main",
    ];
    let result = desk.output("pr-create", &flags);
    assert_eq!(desk.remote_head("feature"), Some(sha));
    assert_eq!(
        desk.gh_argv(),
        [
            "pr",
            "create",
            "--repo",
            "octo/widgets",
            "--head",
            "feature",
            "--title",
            "Add a lever",
            "--body-file",
            "-",
            "--base",
            "main"
        ]
    );
    assert_eq!(desk.gh_file("gh-stdin.txt"), "Levers lift.");
    assert_eq!(
        (&result["sent"], &result["number"], &result["path"]),
        (
            &json!(PULL_URL),
            &json!(12),
            &json!("/gh/octo/widgets/pulls/12")
        )
    );
    assert_eq!(
        desk.record("/gh/octo/widgets/pulls/12").unwrap(),
        json!({
            "$type": "github/pull/v2",
            "repository": "/repositories/octo/widgets",
            "number": 12,
            "title": "Add a lever",
        })
    );
    assert_eq!(
        desk.record("/repositories/octo/widgets").unwrap(),
        json!({"$type": "board/repo/v2", "remote": "octo/widgets"})
    );
    assert_eq!(result.get("crossing"), None, "{result}");
}

#[test]
fn pr_edit_sends_only_the_fields_given() {
    let desk = Desk::new();
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    let result = desk.output(
        "pr-edit",
        &["--number", "12", "--title", "Levers", "--repo", REPO],
    );
    assert_eq!(
        desk.gh_argv(),
        [
            "api",
            "--method",
            "PATCH",
            "repos/octo/widgets/pulls/12",
            "--input",
            "-"
        ]
    );
    let sent: Value = serde_json::from_str(&desk.gh_file("gh-stdin.txt")).unwrap();
    assert_eq!(sent, json!({"title": "Levers"}));
    assert_eq!(result["sent"], PULL_URL);
}

#[test]
fn pr_edit_without_a_title_or_body_is_refused_by_board_and_with_a_body_is_sent() {
    let desk = Desk::new();
    assert_eq!(
        failed(desk.call("pr-edit", &["--number", "12", "--repo", REPO])),
        (1, json!("board::plugin::bad_input"))
    );
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    desk.output(
        "pr-edit",
        &["--number", "12", "--body", "Levers lift.", "--repo", REPO],
    );
    let sent: Value = serde_json::from_str(&desk.gh_file("gh-stdin.txt")).unwrap();
    assert_eq!(sent, json!({"body": "Levers lift."}));
}

#[test]
fn a_comment_is_posted_with_its_body() {
    let desk = Desk::new();
    let url = format!("{ISSUE_URL}#issuecomment-1");
    desk.gh_answers(&json!({"html_url": url, "id": 1}), 0, "");
    let result = desk.output(
        "comment",
        &["--number", "7", "--body", "Looks good.", "--repo", REPO],
    );
    assert_eq!(
        desk.gh_argv(),
        [
            "api",
            "--method",
            "POST",
            "repos/octo/widgets/issues/7/comments",
            "--input",
            "-"
        ]
    );
    let sent: Value = serde_json::from_str(&desk.gh_file("gh-stdin.txt")).unwrap();
    assert_eq!(sent, json!({"body": "Looks good."}));
    assert_eq!(result["sent"], url);
}

#[test]
fn issue_create_opens_the_issue_and_writes_its_record() {
    let desk = Desk::new();
    desk.gh_answers(&json!({"html_url": ISSUE_URL, "number": 7}), 0, "");
    let result = desk.output(
        "issue-create",
        &["--title", "Widgets wobble", "--body", "It wobbles."],
    );
    assert_eq!(
        desk.gh_argv(),
        [
            "api",
            "--method",
            "POST",
            "repos/octo/widgets/issues",
            "--input",
            "-"
        ]
    );
    let sent: Value = serde_json::from_str(&desk.gh_file("gh-stdin.txt")).unwrap();
    assert_eq!(
        sent,
        json!({"title": "Widgets wobble", "body": "It wobbles."})
    );
    assert_eq!(
        (&result["sent"], &result["path"]),
        (&json!(ISSUE_URL), &json!("/gh/octo/widgets/issues/7"))
    );
    let record = desk.record("/gh/octo/widgets/issues/7").unwrap();
    assert_eq!(
        record,
        json!({
            "$type": "github/issue/v2",
            "repository": "/repositories/octo/widgets",
            "number": 7,
            "title": "Widgets wobble",
        })
    );
}

#[test]
fn a_failing_gh_after_a_pass_is_reported_and_no_record_is_written() {
    let desk = Desk::new();
    desk.gh_answers(&json!(""), 1, "HTTP 422: Validation Failed\n");
    let flags = ["--title", "Widgets wobble", "--body", "It wobbles."];
    let (ran, failure) = desk.call("issue-create", &flags);
    assert_eq!(
        (ran.code, &failure["code"]),
        (1, &json!("github::gh::failed"))
    );
    assert!(
        failure["message"]
            .as_str()
            .unwrap()
            .contains("Validation Failed")
    );
    assert_eq!(desk.record("/gh/octo/widgets/issues/7"), None);
    desk.gh_answers(&json!({"html_url": ISSUE_URL, "number": 7}), 0, "");
    assert_eq!(desk.output("issue-create", &flags)["sent"], ISSUE_URL);
}

#[test]
fn a_push_that_lands_before_gh_fails_stays_pushed_and_a_rerun_opens_the_pull_request() {
    let desk = Desk::new();
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    let sha = desk.commit("Add a lever");
    desk.gh_answers(&json!(""), 1, "could not create\n");
    let flags = ["--title", "Add a lever", "--body", "Levers lift."];
    let (ran, failure) = desk.call("pr-create", &flags);
    assert_eq!(
        (ran.code, &failure["code"]),
        (1, &json!("github::gh::failed"))
    );
    assert_eq!(desk.remote_head("feature"), Some(sha.clone()));
    desk.gh_answers(&json!(format!("{PULL_URL}\n")), 0, "");
    let result = desk.output("pr-create", &flags);
    assert_eq!(result["sent"], PULL_URL);
    assert_eq!(desk.remote_head("feature"), Some(sha));
}

#[test]
fn a_record_that_fails_after_the_pull_request_is_opened_says_it_was_sent_and_without_it_the_record_is_written()
 {
    let desk = Desk::new();
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    desk.commit("Add a lever");
    desk.gh_answers(&json!(format!("{PULL_URL}\n")), 0, "");
    let taken = "gh/octo/widgets/pulls/12.json";
    desk.write(taken, "{}");
    let flags = ["--title", "Add a lever", "--body", "Levers lift."];
    let (ran, failure) = desk.call("pr-create", &flags);
    assert_eq!(ran.code, 1, "{failure}");
    assert_eq!(failure["code"], "github::board::refused");
    assert_eq!(failure["fields"]["sent"], PULL_URL);
    let message = failure["message"].as_str().unwrap();
    assert!(
        message.starts_with(&format!(
            "{PULL_URL} was already sent, so do not send it again; "
        )),
        "{message}"
    );
    remove(&desk.personal.workdir().join(taken));
    assert_eq!(desk.output("pr-create", &flags)["sent"], PULL_URL);
}

#[test]
fn pr_create_failing_after_the_push_says_the_pull_request_was_not_opened_and_running_it_again_opens_it()
 {
    let desk = Desk::new();
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    let sha = desk.commit("Add a lever");
    // A pre-push hook that takes git's config lock, so the push goes but
    // the branch's upstream cannot be set.
    let hook = desk.checkout().join(".git/hooks/pre-push");
    let lock = desk.checkout().join(".git/config.lock");
    put_file(&hook, &format!("#!/bin/sh\n: > '{}'\n", lock.display()));
    executable(&hook);
    desk.gh_answers(&json!(format!("{PULL_URL}\n")), 0, "");
    let flags = ["--title", "Add a lever", "--body", "Levers lift."];
    let (ran, failure) = desk.call("pr-create", &flags);
    assert_eq!(ran.code, 1, "{failure}");
    assert_eq!(desk.remote_head("feature"), Some(sha));
    assert_eq!(desk.gh_calls(), 0);
    let message = failure["message"].as_str().unwrap();
    assert!(
        message.contains("the pull request was not opened"),
        "{message}"
    );
    assert!(
        message.contains("run pr-create again to open it"),
        "{message}"
    );
    assert!(!message.contains("do not send it again"), "{message}");
    remove(&hook);
    remove(&lock);
    assert_eq!(desk.output("pr-create", &flags)["sent"], PULL_URL);
}

/// The record pr-create writes for pull request 12.
const PULL: &str = "/gh/octo/widgets/pulls/12";

/// Writes the change at [`CHANGE`] on /repos/widgets in `phase`, listing
/// pull request 12 only when `holding`, and removes the record of pull
/// request 12, so pr-create writes it. Returns the change's record.
fn lever_change(desk: &Desk, phase: &str, holding: bool) -> Value {
    change(desk, phase, HEAD, TESTED);
    let mut record = desk.record(CHANGE).unwrap();
    if !holding {
        record.as_object_mut().unwrap().remove("pulls");
    }
    desk.write(&format!("{CHANGE}.json"), &record.to_string());
    remove(
        &desk
            .personal
            .workdir()
            .join("gh/octo/widgets/pulls/12.json"),
    );
    record
}

/// The output of pr-create, with `extra` flags, from a new branch
/// `branch`, which gh answers with pull request 12.
fn opened(desk: &Desk, branch: &str, extra: &[&str]) -> Value {
    desk.git(&desk.checkout(), &["switch", "-q", "-c", branch]);
    desk.commit("Add a lever");
    desk.gh_answers(&json!(format!("{PULL_URL}\n")), 0, "");
    let flags = [&["--title", "Add a lever", "--body", "Levers lift."], extra].concat();
    desk.output("pr-create", &flags)
}

#[test]
fn pr_create_attaches_the_pull_request_to_the_change_named_and_without_one_attaches_none() {
    let desk = Desk::new();
    lever_change(&desk, "build", false);
    let result = opened(&desk, "feature", &["--change", CHANGE]);
    assert_eq!(
        (&result["change"], result.get("change_note")),
        (&json!(CHANGE), None)
    );
    assert_eq!(desk.record(CHANGE).unwrap()["pulls"], json!([PULL]));

    let desk = Desk::new();
    let before = lever_change(&desk, "build", false);
    let result = opened(&desk, "feature", &[]);
    assert_eq!(result.get("change"), None);
    let note = result["change_note"].as_str().unwrap();
    assert!(note.contains("no change is at /changes/feature"), "{note}");
    assert!(
        note.contains(&attaching(&desk, "/changes/CHANGE")),
        "{note}"
    );
    assert!(
        note.contains("replace CHANGE with the change's name"),
        "{note}"
    );
    assert_eq!(desk.record(CHANGE).unwrap(), before);
}

/// The attach command a note gives for the change `to`: it names the
/// personal board and quotes each value.
fn attaching(desk: &Desk, to: &str) -> String {
    let board = desk.personal.workdir().canonicalize().unwrap();
    format!(
        "`board -C '{}' changes attach --path '{to}' --pull '{PULL}'`",
        board.display()
    )
}

/// [`lever_change`] in `phase`, then moved onto the mount `mount`.
fn lever_on(desk: &Desk, phase: &str, mount: &str) -> Value {
    let mut record = lever_change(desk, phase, false);
    record["mount"] = json!(mount);
    desk.write(&format!("{CHANGE}.json"), &record.to_string());
    record
}

#[test]
fn pr_create_with_change_attaches_to_a_done_change_or_one_on_another_mount_which_the_branch_does_not_find()
 {
    // The branch lookup refuses a done change in the test above.
    let desk = Desk::new();
    lever_on(&desk, "done", "/repos/widgets");
    let result = opened(&desk, "lever", &["--change", CHANGE]);
    assert_eq!(
        (&result["change"], result.get("change_note")),
        (&json!(CHANGE), None)
    );
    assert_eq!(desk.record(CHANGE).unwrap()["pulls"], json!([PULL]));

    let desk = Desk::new();
    lever_on(&desk, "build", "/repos/other");
    let result = opened(&desk, "lever", &["--change", CHANGE]);
    assert_eq!(
        (&result["change"], result.get("change_note")),
        (&json!(CHANGE), None)
    );
    assert_eq!(desk.record(CHANGE).unwrap()["pulls"], json!([PULL]));

    let desk = Desk::new();
    let before = lever_on(&desk, "build", "/repos/other");
    let result = opened(&desk, "lever", &[]);
    assert_eq!(result.get("change"), None);
    let note = result["change_note"].as_str().unwrap();
    assert!(
        note.contains(
            "the change at /changes/lever is on /repos/other, not on this checkout's mount \
             /repos/widgets"
        ),
        "{note}"
    );
    assert_eq!(desk.record(CHANGE).unwrap(), before);
}

#[test]
fn pr_create_whose_attach_is_refused_gives_the_cause_and_the_command_for_the_change_and_one_admitted_attaches()
 {
    let desk = Desk::new();
    let before = lever_change(&desk, "build", false);
    // A folder Board cannot write into, so the change cannot be rewritten.
    let changes = desk.personal.workdir().join("changes");
    let mode = |bits| std::os::unix::fs::PermissionsExt::from_mode(bits);
    std::fs::set_permissions(&changes, mode(0o555)).unwrap();
    let result = opened(&desk, "lever", &[]);
    std::fs::set_permissions(&changes, mode(0o755)).unwrap();
    assert_eq!(result.get("change"), None);
    let note = result["change_note"].as_str().unwrap();
    assert!(note.contains(&attaching(&desk, CHANGE)), "{note}");
    assert!(note.contains("(changes::board::refused)"), "{note}");
    assert_eq!(desk.record(CHANGE).unwrap(), before);

    let desk = Desk::new();
    lever_change(&desk, "build", false);
    let result = opened(&desk, "lever", &[]);
    assert_eq!(
        (&result["change"], result.get("change_note")),
        (&json!(CHANGE), None)
    );
    assert_eq!(desk.record(CHANGE).unwrap()["pulls"], json!([PULL]));
}

#[test]
fn pr_create_on_a_branch_named_after_an_open_change_attaches_once_and_after_a_done_one_attaches_none()
 {
    let desk = Desk::new();
    lever_change(&desk, "build", false);
    let result = opened(&desk, "lever", &[]);
    assert_eq!(
        (&result["change"], result.get("change_note")),
        (&json!(CHANGE), None)
    );
    assert_eq!(desk.record(CHANGE).unwrap()["pulls"], json!([PULL]));

    // A change that already lists the pull request is not written again.
    let desk = Desk::new();
    let before = lever_change(&desk, "build", true);
    let result = opened(&desk, "lever", &[]);
    assert_eq!(
        (&result["change"], result.get("change_note")),
        (&json!(CHANGE), None)
    );
    assert_eq!(desk.record(CHANGE).unwrap(), before);

    let desk = Desk::new();
    let before = lever_change(&desk, "done", false);
    let result = opened(&desk, "lever", &[]);
    assert_eq!(result.get("change"), None);
    let note = result["change_note"].as_str().unwrap();
    assert!(
        note.contains("the change at /changes/lever is done"),
        "{note}"
    );
    assert_eq!(desk.record(CHANGE).unwrap(), before);
}
