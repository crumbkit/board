//! `pr-create`, `pr-edit`, `comment` and `issue-create`: gh runs only after
//! the boundary passes what it would send.

use super::desk::{Desk, executable, put_bytes, put_file, remove};
use super::merge::{CHANGE, HEAD, TESTED, change};
use super::*;

const PULL_URL: &str = "https://github.com/Octo/Widgets/pull/12";
const ISSUE_URL: &str = "https://github.com/Octo/Widgets/issues/7";

/// The fields of a boundary refusal, once its codes are checked.
fn refused((ran, document): (Output, Value)) -> Value {
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(document["code"], "github::boundary::refused");
    assert_eq!(document["fields"]["code"], "boundary::check::failed");
    let hint = document["recovery"]["text"].as_str().unwrap();
    assert!(hint.starts_with("Next: "), "{hint}");
    document["fields"].clone()
}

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
    let crossing = desk.record(result["crossing"].as_str().unwrap()).unwrap();
    assert_eq!(
        (&crossing["action"], &crossing["result"]),
        (&json!("github.pr-create"), &json!(PULL_URL))
    );
}

#[test]
fn pr_create_with_a_private_body_pushes_nothing_and_runs_no_gh_and_a_clean_body_is_sent() {
    let desk = Desk::new();
    desk.refuse(&["pr.*"], "github.*");
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    desk.commit("Add a lever");
    let fields = refused(desk.call(
        "pr-create",
        &["--title", "Add a lever", "--body", "For acme-123."],
    ));
    let parts: Vec<&Value> = (fields["failures"].as_array().unwrap().iter())
        .map(|failure| &failure["part"])
        .collect();
    assert_eq!(parts, [&json!("pr.body")]);
    assert_eq!(desk.remote_head("feature"), None);
    assert_eq!(desk.gh_calls(), 0);
    desk.gh_answers(&json!(format!("{PULL_URL}\n")), 0, "");
    let result = desk.output(
        "pr-create",
        &["--title", "Add a lever", "--body", "Levers lift."],
    );
    assert_eq!(result["sent"], PULL_URL);
    assert!(!desk.gh_argv().contains(&"--draft".to_owned()));
}

#[test]
fn pr_edit_sends_only_the_fields_given_and_a_private_title_is_refused() {
    let desk = Desk::new();
    desk.refuse(&["pr.title"], "github.*");
    refused(desk.call("pr-edit", &["--number", "12", "--title", "acme-123 levers"]));
    assert_eq!(desk.gh_calls(), 0);
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    let result = desk.output("pr-edit", &["--number", "12", "--title", "Levers"]);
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
        failed(desk.call("pr-edit", &["--number", "12"])),
        (1, json!("board::plugin::bad_input"))
    );
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    desk.output("pr-edit", &["--number", "12", "--body", "Levers lift."]);
    let sent: Value = serde_json::from_str(&desk.gh_file("gh-stdin.txt")).unwrap();
    assert_eq!(sent, json!({"body": "Levers lift."}));
}

#[test]
fn a_comment_is_checked_then_posted_and_a_private_one_is_not() {
    let desk = Desk::new();
    desk.refuse(&["comment.body"], "github.*");
    refused(desk.call("comment", &["--number", "7", "--body", "Ask acme-123."]));
    assert_eq!(desk.gh_calls(), 0);
    let url = format!("{ISSUE_URL}#issuecomment-1");
    desk.gh_answers(&json!({"html_url": url, "id": 1}), 0, "");
    let result = desk.output("comment", &["--number", "7", "--body", "Looks good."]);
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
fn issue_create_opens_the_issue_and_writes_its_record_and_a_private_title_is_refused() {
    let desk = Desk::new();
    desk.refuse(&["issue.*"], "github.*");
    refused(desk.call(
        "issue-create",
        &["--title", "acme-123 wobbles", "--body", "It wobbles."],
    ));
    assert_eq!(desk.gh_calls(), 0);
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
fn a_push_that_lands_before_gh_fails_is_recorded_and_gh_working_records_the_url() {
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
    let crossings = std::fs::read_dir(desk.personal.workdir().join("crossings")).unwrap();
    let results: Vec<Value> = (crossings.map(|entry| entry.unwrap().path()))
        .map(|path| serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap())
        .map(|crossing| crossing["result"].clone())
        .collect();
    assert_eq!(
        results,
        [json!(format!("{sha}:refs/heads/feature [new branch]"))]
    );
    desk.gh_answers(&json!(format!("{PULL_URL}\n")), 0, "");
    let result = desk.output("pr-create", &flags);
    let crossing = desk.record(result["crossing"].as_str().unwrap()).unwrap();
    assert_eq!(crossing["result"], PULL_URL);
}

#[test]
fn a_boundary_naming_a_missing_control_passes_on_the_controls_code_and_with_the_control_passes() {
    let desk = Desk::new();
    desk.refuse(&["comment.body"], "github.*");
    let file = desk.personal.workdir().join("controls/names.json");
    let control = std::fs::read_to_string(&file).unwrap();
    remove(&file);
    let flags = ["--number", "7", "--body", "Fine."];
    let (ran, failure) = desk.call("comment", &flags);
    assert_eq!(
        (ran.code, &failure["code"]),
        (1, &json!("github::boundary::refused"))
    );
    assert_eq!(failure["fields"]["code"], "boundary::board::refused");
    assert_eq!(failure["fields"]["cause"], "rules::rule::not_found");
    assert_eq!(desk.gh_calls(), 0);
    desk.write("controls/names.json", &control);
    let url = format!("{ISSUE_URL}#issuecomment-1");
    desk.gh_answers(&json!({"html_url": url}), 0, "");
    assert_eq!(desk.output("comment", &flags)["sent"], url);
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
fn a_crossing_that_cannot_be_completed_after_a_comment_is_posted_says_it_was_sent_and_one_that_can_is_completed()
 {
    let desk = Desk::new();
    let url = format!("{ISSUE_URL}#issuecomment-1");
    desk.gh_answers(&json!({"html_url": url, "id": 1}), 0, "");
    let crossings = desk.personal.workdir().join("crossings");
    desk.gh_also(&format!("rm -rf '{}'", crossings.display()));
    let flags = ["--number", "7", "--body", "Looks good."];
    let (ran, failure) = desk.call("comment", &flags);
    assert_eq!(ran.code, 1, "{failure}");
    assert_eq!(failure["fields"]["sent"], url);
    let message = failure["message"].as_str().unwrap();
    assert!(
        message.contains(&format!("{url} was already sent")),
        "{message}"
    );
    desk.gh_also("");
    assert_eq!(desk.output("comment", &flags)["sent"], url);
}

#[test]
fn pr_create_failing_after_the_push_says_the_pull_request_was_not_opened_and_running_it_again_opens_it()
 {
    let desk = Desk::new();
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    let sha = desk.commit("Add a lever");
    // A pre-push hook that removes the crossings, so the push goes but its
    // result cannot be recorded.
    let hook = desk.checkout().join(".git/hooks/pre-push");
    let crossings = desk.personal.workdir().join("crossings");
    put_file(
        &hook,
        &format!("#!/bin/sh\nrm -rf '{}'\n", crossings.display()),
    );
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
    assert_eq!(desk.output("pr-create", &flags)["sent"], PULL_URL);
}

#[test]
fn pr_create_files_no_request_without_ask_owner_and_one_with_it() {
    let desk = Desk::new();
    desk.refuse(&["pr.body"], "github.*");
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    desk.commit("Add a lever");
    let pending = desk.personal.workdir().join("effects/pending");
    let filed = || std::fs::read_dir(&pending).map_or(0, Iterator::count);
    let flags = ["--title", "Add a lever", "--body", "For acme-123."];
    refused(desk.call("pr-create", &flags));
    assert_eq!(filed(), 0);
    let asking = [&flags[..], &["--ask_owner", "true"]].concat();
    refused(desk.call("pr-create", &asking));
    assert_eq!(filed(), 1);
    assert_eq!(desk.gh_calls(), 0);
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

/// `--path` names a change as every changes command does, so pr-create,
/// which offers `--change` and no `--path`, reads it as `--change` and says
/// so on stderr, whether the line gives the plugin's name or `call`.
#[test]
fn pr_create_reads_path_as_change_with_a_note_and_both_given_are_refused() {
    const NOTE: &str = "note: github pr-create reads --path as --change\n";
    for line in [&["call", "github.pr-create"][..], &["github", "pr-create"]] {
        let desk = Desk::new();
        lever_change(&desk, "build", false);
        desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
        desk.commit("Add a lever");
        desk.gh_answers(&json!(format!("{PULL_URL}\n")), 0, "");
        let flags = ["--title", "Add a lever", "--body", "Levers lift."];
        let both: Vec<&str> = [&["--json"], line, &flags, &["--path", CHANGE]].concat();
        let ran = desk.run_in(&desk.checkout(), &both, &[]);
        let stderr = String::from_utf8_lossy(&ran.stderr).into_owned();
        assert_eq!(ran.code, 0, "{line:?}: {stderr}");
        assert!(stderr.starts_with(NOTE), "{line:?}: {stderr}");
        let result = json(&ran)["data"]["output"].clone();
        assert_eq!(result["change"], json!(CHANGE), "{line:?}: {result}");
        assert_eq!(desk.record(CHANGE).unwrap()["pulls"], json!([PULL]));
    }
    let desk = Desk::new();
    let flags = [
        "--title", "t", "--body", "b", "--path", CHANGE, "--change", CHANGE,
    ];
    let (ran, document) = desk.call("pr-create", &flags);
    assert_eq!(ran.code, 2, "{document}");
    assert_eq!(document["code"], "board::cli::usage");
    assert!(!String::from_utf8_lossy(&ran.stderr).contains("note:"));
    assert_eq!(desk.gh_calls(), 0);
    // Only pr-create reads `--path` as `--change`, so pr-edit refuses it.
    let (ran, document) = desk.call("pr-edit", &["--number", "12", "--path", CHANGE]);
    assert_eq!(ran.code, 2, "{document}");
    assert_eq!(document["code"], "board::cli::usage");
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

#[test]
fn pr_create_names_the_binary_files_it_left_out_of_the_diff() {
    let desk = Desk::new();
    desk.refuse(&["commit.*.diff"], "github.*");
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    put_bytes(&desk.checkout().join("font.woff2"), &super::push::font());
    desk.git(&desk.checkout(), &["add", "font.woff2"]);
    desk.git(&desk.checkout(), &["commit", "-q", "-m", "Add a font"]);
    let sha = desk.head();
    desk.gh_answers(
        &json!(format!("Creating pull request\n{PULL_URL}\n")),
        0,
        "",
    );
    let flags = ["--title", "Add a font", "--body", "Fonts."];
    let result = desk.output("pr-create", &flags);
    assert_eq!(
        result["binary_skipped"],
        json!([{"commit": sha, "path": "font.woff2"}])
    );
}

/// A desk with the checkout of octo/gadgets mounted at /repos/gadgets and
/// the change at [`CHANGE`] in build on `mount`.
fn lever_mounted(mount: &str) -> Desk {
    let desk = Desk::new();
    desk.gadgets();
    change(&desk, "build", HEAD, TESTED);
    let mut record = desk.record(CHANGE).unwrap();
    record["mount"] = json!(mount);
    desk.write(&format!("{CHANGE}.json"), &record.to_string());
    desk
}

/// The refusal of a route given a change on /repos/gadgets from the
/// checkout of octo/widgets, which runs no gh.
fn aimed_elsewhere(desk: &Desk, capability: &str, flags: &[&str]) {
    let (ran, document) = desk.call(capability, flags);
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(
        document["code"], "github::repository::differs",
        "{document}"
    );
    let fields = &document["fields"];
    assert_eq!(
        (
            &fields["change"],
            &fields["mount"],
            &fields["checkout"],
            &fields["expected"]
        ),
        (
            &json!(CHANGE),
            &json!("/repos/gadgets"),
            &json!("octo/widgets"),
            &json!("octo/gadgets")
        ),
        "{document}"
    );
    let message = document["message"].as_str().unwrap();
    assert!(
        message.contains("octo/gadgets") && message.contains("octo/widgets"),
        "{message}"
    );
    assert_eq!(desk.gh_calls(), 0);
}

#[test]
fn pr_edit_given_a_change_of_another_repository_is_refused_and_one_of_this_repository_is_sent() {
    let flags = [
        "--number",
        "12",
        "--body",
        "Levers lift.",
        "--change",
        CHANGE,
    ];
    let desk = lever_mounted("/repos/gadgets");
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    aimed_elsewhere(&desk, "pr-edit", &flags);

    let desk = lever_mounted("/repos/widgets");
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    let (ran, document) = desk.call("pr-edit", &flags);
    assert_eq!(
        (ran.code, &document["code"]),
        (0, &Value::Null),
        "{document}"
    );
    assert_eq!(document["data"]["output"]["sent"], PULL_URL);
    assert_eq!(desk.gh_argv()[3], "repos/octo/widgets/pulls/12");
}

#[test]
fn a_comment_given_a_change_of_another_repository_is_refused_and_one_of_this_repository_is_posted()
{
    let flags = ["--number", "7", "--body", "Looks good.", "--change", CHANGE];
    let url = format!("{ISSUE_URL}#issuecomment-1");
    let desk = lever_mounted("/repos/gadgets");
    desk.gh_answers(&json!({"html_url": url, "id": 1}), 0, "");
    aimed_elsewhere(&desk, "comment", &flags);

    let desk = lever_mounted("/repos/widgets");
    desk.gh_answers(&json!({"html_url": url, "id": 1}), 0, "");
    let (ran, document) = desk.call("comment", &flags);
    assert_eq!(
        (ran.code, &document["code"]),
        (0, &Value::Null),
        "{document}"
    );
    assert_eq!(document["data"]["output"]["sent"], url);
}

#[test]
fn a_change_whose_mount_cannot_be_read_warns_unchecked_and_one_whose_mount_is_read_does_not() {
    let flags = [
        "--number",
        "12",
        "--body",
        "Levers lift.",
        "--change",
        CHANGE,
    ];
    for (mount, warned) in [("/repos/missing", true), ("/repos/widgets", false)] {
        let desk = lever_mounted(mount);
        desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
        let (ran, document) = desk.call("pr-edit", &flags);
        assert_eq!(ran.code, 0, "{mount}: {document}");
        let stderr = text(&ran.stderr);
        assert_eq!(
            stderr.contains("github::repository::unchecked: "),
            warned,
            "{mount}: {stderr}"
        );
        assert_eq!(desk.gh_calls(), 1, "{mount}");
    }
}
