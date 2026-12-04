//! A change's plan kept in a file of its repository, over a real board: the
//! plan record names the file and its blob, the plan gate and `changes pr`
//! read the file at the change's head, and `changes plan-amend` leaves it
//! to the file. Each refusal has an admitted twin that asserts the code.

use super::*;

const CHANGE: &str = "/changes/t";
/// The plan file, by logical path and by path in the mounted repository.
const FILE: &str = "/repos/x/docs/plans/t.md";
const IN_REPO: &str = "docs/plans/t.md";
/// The fixture plan with the two test sections the land check reads.
const WHOLE: &str = "# Let a suite declare a timeout\n\n## Problem\n\nSuites hang.\n\n## Outcome\n\nA suite stops.\n\n## Out of scope\n\nRetries.\n\n## UX\n\nNo UI change: suites run headless.\n\n## Data\n\nNone.\n\n## Failure paths\n\nNone: nothing can fail.\n\n## Consumers\n\nNone: nothing reads it.\n\n## Lifecycle\n\nNone: nothing changes state.\n\n## What the tests prove\n\nA suite stops.\n\n## What the tests do not prove\n\nThat suites are fast.\n";

/// The input of `changes.plan` for [`CHANGE`] from the file [`FILE`].
fn from_file() -> Value {
    json!({"path": CHANGE, "file": FILE, "uses": [], "paths": PATHS, "answers": answers()})
}

/// A board whose /repos/x holds `text` at the plan file, and /changes/t in
/// plan with that commit as its head; returns the board and the head.
fn planned(text: &str) -> (Changes, String) {
    planned_on(Changes::new(), text)
}

/// [`planned`] on `board`.
fn planned_on(board: Changes, text: &str) -> (Changes, String) {
    board.mount_repo(&[("README.md", "x\n")], "repos/x", "main");
    let head = board.commit(&[(IN_REPO, text)], None);
    board.change_at("changes/t.json", "plan", &json!({"head": head}));
    (board, head)
}

/// The blob the repository mounted at /repos/x holds at the plan file at
/// `commit`.
fn blob_at(board: &Changes, commit: &str) -> String {
    git(
        &board.repo_root("repos/x"),
        &["rev-parse", &format!("{commit}:{IN_REPO}")],
    )
}

/// The status and detail of the check `id` in the gate `next` gives.
fn check(board: &Changes, id: &str) -> (Value, String) {
    let next = board.call("next", &json!({"path": CHANGE}));
    let found = (next["gate"].as_array().unwrap().iter())
        .find(|each| each["check"] == id)
        .unwrap_or_else(|| panic!("no {id} in {next}"))
        .clone();
    let detail = found["detail"].as_str().unwrap_or_default().to_owned();
    (found["status"].clone(), detail)
}

/// Points /changes/t at `head`, keeping its plan.
fn attach_head(board: &Changes, head: &str) {
    board.call("attach", &json!({"path": CHANGE, "head": head}));
}

#[test]
fn plan_from_a_file_writes_its_path_and_blob_and_a_two_line_note() {
    let (board, head) = planned(WHOLE);
    let output = board.call_stdin("plan", &from_file());
    assert_eq!(output["warnings"], json!([]), "{output}");
    let path = output["path"].as_str().unwrap().trim_start_matches('/');
    let record = board.read(&format!("{path}.json"));
    assert_eq!(
        record["file"],
        json!({"path": FILE, "blob": blob_at(&board, &head)})
    );
    let note = board.text(&format!("{path}.md"));
    assert_eq!(note.lines().count(), 2, "{note}");
    assert!(note.contains(FILE), "{note}");
    assert_eq!(board.code(&format!("/{path}")), None);
    let again = board.call_stdin("plan", &from_file());
    assert_eq!(again["unchanged"], true, "{again}");
}

#[test]
fn plan_from_a_file_refuses_a_change_with_no_head_and_takes_one_with_a_head() {
    let (board, head) = planned(WHOLE);
    board.change_at("changes/t.json", "plan", &json!({}));
    let refused = board.refusal_stdin("plan", &from_file());
    assert_eq!(refused["code"], "changes::plan::no_head", "{refused}");
    assert_eq!(board.read("changes/t.json")["plan"], Value::Null);
    attach_head(&board, &head);
    board.call_stdin("plan", &from_file());
}

#[test]
fn plan_from_a_file_the_head_lacks_is_refused_and_one_it_holds_is_written() {
    let (board, _) = planned(WHOLE);
    let mut absent = from_file();
    absent["file"] = json!("/repos/x/docs/plans/other.md");
    let refused = board.refusal_stdin("plan", &absent);
    assert_eq!(refused["code"], "changes::plan::file_missing", "{refused}");
    let mut outside = from_file();
    outside["file"] = json!("/repos/y/docs/plans/t.md");
    let refused = board.refusal_stdin("plan", &outside);
    assert_eq!(refused["code"], "changes::plan::outside_mount", "{refused}");
    board.call_stdin("plan", &from_file());
}

#[test]
fn a_plan_takes_text_or_a_file_and_never_both_or_neither() {
    let (board, _) = planned(WHOLE);
    let mut both = from_file();
    both["text"] = json!(WHOLE);
    assert_eq!(
        board.refusal_stdin("plan", &both)["code"],
        "board::plugin::bad_input"
    );
    let mut neither = from_file();
    neither.as_object_mut().unwrap().remove("file");
    assert_eq!(
        board.refusal_stdin("plan", &neither)["code"],
        "board::plugin::bad_input"
    );
    board.call_stdin("plan", &from_file());
    both.as_object_mut().unwrap().remove("file");
    board.call_stdin("plan", &both);
}

#[test]
fn plan_sections_pass_at_the_head_holding_the_blob_and_fail_naming_both_blobs_after_an_edit() {
    let (board, head) = planned(WHOLE);
    board.call_stdin("plan", &from_file());
    let (status, _) = check(&board, "plan-sections");
    assert_eq!(status, "pass");
    let later = board.commit(
        &[(IN_REPO, &WHOLE.replace("Suites hang.", "Suites stall."))],
        None,
    );
    attach_head(&board, &later);
    let (status, detail) = check(&board, "plan-sections");
    assert_eq!(status, "missing");
    let refused = board.refusal("advance", &json!({"path": CHANGE}));
    assert_eq!(refused["code"], "changes::plan::file_differs", "{refused}");
    for blob in [blob_at(&board, &head), blob_at(&board, &later)] {
        assert!(detail.contains(&blob), "{blob}: {detail}");
    }
    board.call_stdin("plan", &from_file());
    assert_eq!(check(&board, "plan-sections").0, "pass");
}

#[test]
fn a_thin_file_fails_plan_sections_as_the_same_board_plan_does() {
    let thin = WHOLE.replace("## Consumers\n\nNone: nothing reads it.\n\n", "");
    let (board, _) = planned(&thin);
    let output = board.call_stdin("plan", &from_file());
    assert!(
        output["warnings"]
            .to_string()
            .contains("changes::plan::sections_missing"),
        "{output}"
    );
    let (status, detail) = check(&board, "plan-sections");
    assert_eq!(status, "missing");
    assert!(detail.ends_with("has no text under: Consumers"), "{detail}");
}

#[test]
fn pr_drafts_the_body_from_the_file_and_refuses_once_the_file_differs() {
    let (board, _) = planned(WHOLE);
    board.call_stdin("plan", &from_file());
    board.call("pr", &json!({"path": CHANGE}));
    let body = board.text("changes/t/pr.md");
    assert!(body.contains("A suite stops."), "{body}");
    assert!(body.contains("That suites are fast."), "{body}");
    assert!(body.contains(&format!("`{FILE}`: the plan")), "{body}");
    let later = board.commit(
        &[(
            IN_REPO,
            &WHOLE.replace("A suite stops.", "A suite stops fast."),
        )],
        None,
    );
    attach_head(&board, &later);
    let refused = board.refusal("pr", &json!({"path": CHANGE}));
    assert_eq!(refused["code"], "changes::plan::file_differs", "{refused}");
}

#[test]
fn plan_amend_refuses_a_file_plan_and_amends_a_board_plan() {
    let (board, _) = planned(WHOLE);
    board.call_stdin("plan", &from_file());
    let amend = json!({"path": CHANGE, "paths": ["/repos/x/tests/a.rs"]});
    let refused = board.refusal("plan-amend", &amend);
    assert_eq!(refused["code"], "changes::plan::in_file", "{refused}");
    assert_eq!(refused["fields"]["file"], FILE);
    board.call_stdin(
        "plan",
        &json!({"path": CHANGE, "text": WHOLE, "uses": [], "paths": PATHS, "answers": answers()}),
    );
    board.call("plan-amend", &amend);
}

/// The owner-approval check's status and detail for /changes/t, once the
/// owner has signed a decision approving the plan revision it names now.
fn approve_current(board: &Changes) {
    let plan = board.read("changes/t.json")["plan"]
        .as_str()
        .unwrap()
        .to_owned();
    board.write(
        "changes/t/approved.json",
        &typed(
            "plans/decision/v1",
            &json!({"refs": [CHANGE], "decides": plan, "by": {"person": PERSON}}),
        ),
    );
    board.call("attach", &json!({"path": CHANGE, "ref": APPROVED}));
    board.sign(&[APPROVED]);
}

/// Commits `text` as the plan file, records the commit as the head and
/// sends the plan again from the file, which writes a new revision.
fn revise(board: &Changes, text: &str) {
    let head = board.commit(&[(IN_REPO, text)], None);
    attach_head(board, &head);
    board.call_stdin("plan", &stored_from_file());
}

/// [`from_file`] for a plan that stores data, so the owner approves it.
fn stored_from_file() -> Value {
    let mut given = from_file();
    given["answers"] = json!({"ux": "none", "data": "stored", "lifecycle": "none"});
    given
}

#[test]
fn an_outcome_edit_in_the_file_lapses_the_signed_approval_and_a_test_sections_edit_keeps_it() {
    let plain = WHOLE
        .split("\n## What the tests prove")
        .next()
        .unwrap()
        .to_owned();
    let (board, _) = planned(&plain);
    board.call_stdin("plan", &stored_from_file());
    approve_current(&board);
    assert_eq!(check(&board, "owner-approval").0, "pass");
    revise(&board, WHOLE);
    let (status, detail) = check(&board, "owner-approval");
    assert_eq!(status, "pass", "{detail}");
    revise(
        &board,
        &WHOLE.replace(
            "A suite stops.\n\n## Out",
            "A suite stops and retries.\n\n## Out",
        ),
    );
    let (status, detail) = check(&board, "owner-approval");
    assert_eq!(status, "missing");
    assert!(detail.contains("changes its Outcome section"), "{detail}");
}

/// `changes ask` refuses a file plan the head does not hold with the
/// reader's code, as `changes pr` does; at a head that holds it, the
/// question tells the owner how to print the exact text being approved.
#[test]
fn ask_refuses_an_unread_file_plan_and_names_the_blob_to_read_for_a_read_one() {
    let (board, head) = planned_on(Changes::enabling(&["changes", "rules", "plans"]), WHOLE);
    board.call_stdin("plan", &stored_from_file());
    let input = json!({"path": CHANGE, "project": "board", "by": {"session": "local_0a1b"}});
    let later = board.commit(
        &[(IN_REPO, &WHOLE.replace("Suites hang.", "Suites stall."))],
        None,
    );
    attach_head(&board, &later);
    let refused = board.refusal_stdin("ask", &input);
    assert_eq!(refused["code"], "changes::plan::file_differs", "{refused}");
    attach_head(&board, &head);
    let asked = board.call_stdin("ask", &input);
    let question = asked["question"].as_str().unwrap();
    let command = format!("`git cat-file -p {}`", blob_at(&board, &head));
    assert!(question.contains(&command), "{question}");
}

/// The brief warns, with the reader's code, when the file plan it would
/// show cannot be read at the head, and gives no such warning once it can.
#[test]
fn brief_warns_of_an_unread_file_plan_and_not_of_a_read_one() {
    let (board, head) = planned(WHOLE);
    board.call_stdin("plan", &from_file());
    let codes = |board: &Changes| -> Vec<String> {
        let brief = board.call("brief", &json!({"path": CHANGE}));
        (brief["warnings"].as_array().unwrap().iter())
            .map(|each| each["code"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(
        !codes(&board)
            .iter()
            .any(|code| code.starts_with("changes::plan::"))
    );
    let later = board.commit(&[(IN_REPO, "# Other\n")], None);
    attach_head(&board, &later);
    assert!(codes(&board).contains(&"changes::plan::file_differs".to_owned()));
    attach_head(&board, &head);
    assert!(
        !codes(&board)
            .iter()
            .any(|code| code.starts_with("changes::plan::"))
    );
}
