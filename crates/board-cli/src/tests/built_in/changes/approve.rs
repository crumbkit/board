//! The owner's answer from the questions pane passes the owner-approval
//! check, and so does the owner's Touch ID approval of `changes.approve`
//! for the current plan, which the test signer signs in place of Touch ID.

use super::*;

pub(super) const QUESTION: &str = "/projects/a/questions/q";
/// Where `plans.answer` records the answer to [`QUESTION`].
pub(super) const ANSWER: &str = "/projects/a/answers/q";

/// The owner's personal board, enabling plans and changes, with signed
/// rounds on, holding the change /changes/t in plan with its plan, which stores data so it needs
/// the owner's approval, and an open question that
/// blocks it whose option `approve` says `approve` and, when that text ends
/// with a plan revision's path, approves that revision in its typed
/// `approves`. The question is attached to the change, as the asking
/// session attaches it.
fn asked(approve: &str) -> Personal {
    let personal = asked_off(approve);
    personal.rounds_on();
    personal
}

/// [`asked`] on a board whose signed rounds are off, as a board with no
/// `/settings/signed-rounds` is.
pub(super) fn asked_off(approve: &str) -> Personal {
    let personal = Personal::enabling(&["plans", "changes"]);
    let change = json!({
        "$type": "changes/change/v1", "title": "T", "mount": "/", "phase": "plan",
        "route": "owner", "plan": "/changes/t/plans/1",
    });
    let plan = json!({
        "$type": "changes/plan/v1", "text": "/changes/t/plans/1.md", "uses": [],
        "answers": stores(),
    });
    let question = json!({
        "$type": "plans/question/v2", "question": "Approve?", "by": {"session": "local_0a1b"},
        "asked": "2026-11-20T09:00:00Z", "status": "open", "blocks": "/changes/t",
        "options": [option(approve), {"id": "b", "text": "Hold the work."}],
    });
    personal
        .write("changes/t.json", &change.to_string())
        .write("changes/t/plans/1.json", &plan.to_string())
        .write("changes/t/plans/1.md", PLAN)
        .write("projects/a/questions/q.json", &question.to_string());
    let attach = [
        "call",
        "changes.attach",
        "--path",
        "/changes/t",
        "--ref",
        QUESTION,
    ];
    let attached = personal.run(&attach);
    assert_eq!(attached.code, 0, "{}", text(&attached.stderr));
    personal
}

/// The option `approve` saying `approve`, approving the revision whose path
/// ends its text, if any.
fn option(approve: &str) -> Value {
    let last = approve.rsplit(' ').next().unwrap_or_default();
    let revision = last.trim_end_matches('.');
    if revision.contains("/plans/") {
        json!({"id": "approve", "text": approve, "approves": revision})
    } else {
        json!({"id": "approve", "text": approve})
    }
}

/// The typed answers of a plan that stores data, which needs the owner's
/// approval.
fn stores() -> Value {
    json!({"ux": "none", "data": "stored", "lifecycle": "none"})
}

/// `board --json call <capability>` with `flags` in the personal board: its
/// exit code and its one document.
pub(super) fn called(personal: &Personal, capability: &str, flags: &[&str]) -> (u8, Value) {
    let arguments: Vec<&str> = ["--json", "call", capability]
        .into_iter()
        .chain(flags.iter().copied())
        .collect();
    let ran = personal.run(&arguments);
    (ran.code, json(&ran))
}

/// Answers the question with option `approve`, with `flags` added.
pub(super) fn answered(personal: &Personal, flags: &[&str]) -> Value {
    let mut given = vec!["--path", QUESTION, "--option", "approve"];
    given.extend(flags);
    let (code, document) = called(personal, "plans.answer", &given);
    assert_eq!(code, 0, "{document}");
    document["data"]["output"].clone()
}

/// The status and detail of the change's owner-approval check.
pub(super) fn approval(personal: &Personal) -> (String, String) {
    approval_of(personal, "/changes/t")
}

/// The status and detail of the owner-approval check of the change at `change`.
fn approval_of(personal: &Personal, change: &str) -> (String, String) {
    let (code, document) = called(personal, "changes.next", &["--path", change]);
    assert_eq!(code, 0, "{document}");
    let gate = document["data"]["output"]["gate"]
        .as_array()
        .unwrap()
        .clone();
    let check = gate
        .iter()
        .find(|each| each["check"] == "owner-approval")
        .unwrap();
    let field = |name: &str| check[name].as_str().unwrap().to_owned();
    (field("status"), field("detail"))
}

#[test]
fn the_panes_signed_answer_to_an_option_naming_the_change_passes_owner_approval_and_its_twin_does_not()
 {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    let output = answered(&personal, &["--written_by", "plans/pane-answer"]);
    assert_eq!(output["attached"], json!({"change": "/changes/t"}));
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal).0, "pass");
    let twin = asked("Approve the plan.");
    answered(&twin, &["--written_by", "plans/pane-answer"]);
    twin.sign(&[ANSWER]);
    assert_eq!(approval(&twin).0, "missing");
}

/// Review sec-j's high finding, end to end: the owner signs a round of an
/// answer whose option approves a path that only starts with the change's
/// path or its revision's, such as another change's /changes/tx/plans/1 or
/// a record /changes/t/plans/1/notes beneath the revision. Neither approves
/// /changes/t's plans/1, so
/// owner-approval stays missing; the option approving plans/1 exactly
/// passes.
#[test]
fn an_option_approving_a_path_that_only_starts_with_the_revision_approves_nothing_and_the_exact_one_does()
 {
    for near in ["/changes/tx/plans/1", "/changes/t/plans/1/notes"] {
        let personal = asked(&format!("Approve /changes/t as planned in {near}."));
        // The board holds the near revision, so the round binds it.
        let plan = json!({
            "$type": "changes/plan/v1", "text": "/changes/t/plans/1.md", "uses": [],
            "answers": stores(),
        });
        personal.write(&format!("{}.json", &near[1..]), &plan.to_string());
        answered(&personal, &[]);
        personal.sign(&[ANSWER]);
        let (status, detail) = approval(&personal);
        assert_eq!(status, "missing", "{near}: {detail}");
    }
    let exact = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&exact, &[]);
    exact.sign(&[ANSWER]);
    assert_eq!(approval(&exact).0, "pass");
}

/// Records the owner's decision with `board plans decide` and `flags`,
/// attaches it to the change, and has the owner sign a round of it.
fn decided(personal: &Personal, flags: &[&str]) {
    let mut given = vec![
        "plans",
        "decide",
        "--project",
        "a",
        "--decision",
        "pat approves the plan.",
        "--why",
        "Asked whether he approves the plan, pat answered \"Approve\".",
        "--person",
        "pat",
        "--session",
        "local_0a1b",
    ];
    given.extend(flags);
    let ran = personal.run(&[["--json"].as_slice(), &given].concat());
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    let path = json(&ran)["data"]["output"]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let attach = [
        "call",
        "changes.attach",
        "--path",
        "/changes/t",
        "--ref",
        &path,
    ];
    let attached = personal.run(&attach);
    assert_eq!(attached.code, 0, "{}", text(&attached.stderr));
    personal.sign(&[&path]);
}

/// The owner's decision that `board plans decide` writes with `--decides`
/// naming the current revision and `--refs` naming the change passes
/// owner-approval; its twin that names the revision only in `--refs`
/// decides nothing and does not.
#[test]
fn a_decision_written_with_decides_naming_the_revision_passes_owner_approval_and_its_twin_does_not()
{
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    decided(
        &personal,
        &["--decides", "/changes/t/plans/1", "--refs", "/changes/t"],
    );
    assert_eq!(approval(&personal).0, "pass");
    let twin = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    decided(
        &twin,
        &["--refs", "/changes/t", "--refs", "/changes/t/plans/1"],
    );
    assert_eq!(approval(&twin).0, "missing");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "it signs the approval with a key the allowed signers file does not list"
)]
fn approve_asks_the_owner_and_owner_approval_passes_once_the_owner_signs_it() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    let refused = called(&personal, "changes.approve", &["--path", "/changes/t"]).1;
    assert_eq!(refused["code"], "changes::approve::not_chosen", "{refused}");
    assert_eq!(personal.pending(), Vec::<String>::new());
    // An answer that names neither a person nor a surface, which the
    // unsigned route does not count.
    answered(&personal, &[]);
    let (code, asked) = called(&personal, "changes.approve", &["--path", "/changes/t"]);
    assert_eq!(code, 0, "{asked}");
    let output = &asked["data"]["output"];
    assert_eq!(output["state"], "asked");
    assert_eq!(output["plan"], "/changes/t/plans/1");
    assert_eq!(output["answer"], ANSWER);
    let effect = output["effect"].as_str().unwrap().to_owned();
    assert_eq!(personal.pending(), std::slice::from_ref(&effect));
    // The Touch ID statement shows the plan's title and digest, the answer
    // and the text of the option the owner chose.
    let pending = personal
        .record(&format!("/effects/pending/{effect}"))
        .unwrap();
    let shown = &pending["record"];
    assert_eq!(
        (&shown["plan_title"], &shown["answer"], &shown["chosen"]),
        (
            &json!("Let a suite declare a timeout"),
            &json!(ANSWER),
            &json!("Approve /changes/t as planned in /changes/t/plans/1.")
        )
    );
    assert!(
        shown["plan_digest"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(approval(&personal).0, "missing");
    personal.answer(&effect, "approve");
    assert_eq!(approval(&personal), ("pass".to_owned(), String::new()));
    let again = called(&personal, "changes.approve", &["--path", "/changes/t"]).1;
    assert_eq!(again["data"]["output"]["state"], "approved");
    // The twin: the same approval signed by a key the allowed signers file
    // does not list.
    let held = personal
        .record(&format!("/effects/answered/{effect}"))
        .unwrap();
    let pending: board_model::Effect = serde_json::from_value(held).unwrap();
    let seen_at = format!("effects/seen/{effect}.json");
    let mut seen = personal.record(&format!("/effects/seen/{effect}")).unwrap();
    seen["signature"] = json!(Signer::new().sign(&pending.approval()));
    personal.write(&seen_at, &seen.to_string());
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing");
    assert!(
        detail.contains("; Board could not read that approval: "),
        "{detail}"
    );
}

/// The fixture with an answer that chose the option naming the change, and
/// the owner's signed approval of the plan as it is: owner-approval passes.
fn signed() -> Personal {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    let asked = called(&personal, "changes.approve", &["--path", "/changes/t"]).1;
    let effect = asked["data"]["output"]["effect"]
        .as_str()
        .unwrap()
        .to_owned();
    personal.answer(&effect, "approve");
    assert_eq!(approval(&personal).0, "pass");
    personal
}

/// Writes a plan record at `/changes/t/plans/<name>` whose text is `text`.
fn plan_record(personal: &Personal, name: &str, text: &str) {
    let plan = json!({
        "$type": "changes/plan/v1", "text": text, "uses": [], "answers": stores(),
    });
    personal.write(&format!("changes/t/plans/{name}.json"), &plan.to_string());
}

/// Points the change at the plan record `plan`.
fn point_at(personal: &Personal, plan: &str) {
    let mut change = personal.record("/changes/t").unwrap();
    change["plan"] = json!(plan);
    personal.write("changes/t.json", &change.to_string());
}

#[test]
fn attaching_a_record_after_the_owner_signs_keeps_the_approval() {
    let personal = signed();
    let attach = [
        "call",
        "changes.attach",
        "--path",
        "/changes/t",
        "--ref",
        "/changes/t",
    ];
    let attached = personal.run(&attach);
    assert_eq!(attached.code, 0, "{}", text(&attached.stderr));
    assert_eq!(approval(&personal).0, "pass");
}

#[test]
fn new_plan_text_put_after_the_owner_signs_makes_the_approval_missing() {
    let personal = signed();
    let edited = format!("{PLAN}\nAnd one more thing.\n");
    let put = personal.run_in(
        personal.board.workdir(),
        &["put", "/changes/t/plans/1.md"],
        &edited,
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    assert_eq!(approval(&personal).0, "missing");
}

#[test]
fn plan_text_written_on_disk_after_the_owner_signs_makes_the_approval_missing() {
    let personal = signed();
    personal.write("changes/t/plans/1.md", &format!("{PLAN}\nEdited.\n"));
    assert_eq!(approval(&personal).0, "missing");
}

#[test]
fn a_plan_record_repointed_to_other_text_after_the_owner_signs_makes_the_approval_missing() {
    let personal = signed();
    // The same words in another file: the record itself changed.
    personal.write("changes/t/plans/other.md", PLAN);
    plan_record(&personal, "1", "/changes/t/plans/other.md");
    assert_eq!(approval(&personal).0, "missing");
}

#[test]
fn a_later_revision_keeps_the_approval_until_it_changes_the_outcome_and_back_only_while_unedited() {
    let personal = signed();
    personal.write("changes/t/plans/2.md", PLAN);
    plan_record(&personal, "2", "/changes/t/plans/2.md");
    point_at(&personal, "/changes/t/plans/2");
    assert_eq!(
        approval(&personal),
        (
            "pass".to_owned(),
            "the owner approved plans/1 with Touch ID, and the current plan changes nothing that \
             needs a new approval"
                .to_owned()
        )
    );
    personal.write(
        "changes/t/plans/2.md",
        &PLAN.replace("A suite stops.", "A suite stops and retries."),
    );
    assert_eq!(approval(&personal).0, "missing");
    point_at(&personal, "/changes/t/plans/1");
    assert_eq!(approval(&personal).0, "pass");
    personal.write(
        "changes/t/plans/1.md",
        &format!("{PLAN}\nRewound and edited.\n"),
    );
    assert_eq!(approval(&personal).0, "missing");
}

/// Writes a new revision of /changes/t's plan through `changes.plan`, with
/// `text` and `paths`.
fn revise(personal: &Personal, text: &str, paths: &[&str]) {
    let input = json!({
        "path": "/changes/t", "text": text, "uses": [], "paths": paths, "answers": stores(),
    });
    let ran = personal.run_in(
        personal.board.workdir(),
        &["--json", "call", "changes.plan"],
        &input.to_string(),
    );
    assert_eq!(ran.code, 0, "{}", super::text(&ran.stderr));
}

/// A revision that adds only test, doc or CHANGELOG paths keeps the signed
/// approval; one that adds a source path, or changes the Data section,
/// lapses it.
#[test]
fn a_plan_revised_through_changes_plan_keeps_the_signed_approval_for_test_doc_and_changelog_paths_and_loses_it_for_a_source_path_or_data()
 {
    let personal = signed();
    revise(
        &personal,
        PLAN,
        &["/tests/a.rs", "/docs/a.md", "/CHANGELOG.md"],
    );
    let (status, detail) = approval(&personal);
    assert_eq!(status, "pass", "{detail}");
    assert_eq!(
        detail,
        "the owner approved plans/1 with Touch ID, and the current plan changes only its `paths` \
         since, which needs no new approval"
    );
    revise(&personal, PLAN, &["/tests/a.rs", "/src/**"]);
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing");
    assert!(
        detail.starts_with(
            "the owner approved plans/1 with Touch ID, and the current plan changes its `paths`, \
             adding /src/**, which is not a test, doc or CHANGELOG path; ask the owner again"
        ),
        "{detail}"
    );
    let data = PLAN.replace("## Data\n\nNone.", "## Data\n\nOne row per run.");
    revise(&personal, &data, &["/tests/a.rs"]);
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing");
    assert!(
        detail.starts_with(
            "the owner approved plans/1 with Touch ID, and the current plan changes its Data \
             section; ask the owner again"
        ),
        "{detail}"
    );
}

#[test]
fn a_plan_revised_through_changes_plan_after_the_panes_answer_makes_owner_approval_missing() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal), ("pass".to_owned(), String::new()));
    revise(
        &personal,
        &PLAN.replace("A suite stops.", "A suite stops and retries."),
        &["/tests/a.rs"],
    );
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing");
    assert!(
        detail.starts_with(&format!(
            "the owner approved plans/1 in {ANSWER}, and the current plan changes its Outcome \
             section;"
        )),
        "{detail}"
    );
}

#[test]
fn approve_reports_a_refusal_the_owner_gave_and_owner_approval_stays_missing() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    let asked = called(&personal, "changes.approve", &["--path", "/changes/t"]).1;
    let effect = asked["data"]["output"]["effect"]
        .as_str()
        .unwrap()
        .to_owned();
    personal.answer(&effect, "refuse");
    let (code, refused) = called(&personal, "changes.approve", &["--path", "/changes/t"]);
    assert_eq!(code, 0, "{refused}");
    assert_eq!(refused["data"]["output"]["state"], "refused");
    assert_eq!(refused["data"]["output"]["effect"], effect.as_str());
    assert_eq!(approval(&personal).0, "missing");
}

/// Decision 1314Z: `changes.ask` files one question whose approving option
/// names the change and its data understanding check, attaches it, and
/// attaches the same open question once when run again; the owner's one
/// answer passes owner-approval and data-signed.
#[test]
fn ask_files_and_attaches_one_question_whose_answer_passes_approval_and_data_sign_off() {
    let personal = asked("Approve the plan.");
    let understood = "/changes/t/understanding/data";
    let record = json!({
        "$type": "changes/understanding/v1", "change": "/changes/t", "subject": "data",
        "questions": [{"question": "Q?", "answer": "A.", "design": "A."}],
    });
    personal.write("changes/t/understanding/data.json", &record.to_string());
    let attach = [
        "call",
        "changes.attach",
        "--path",
        "/changes/t",
        "--ref",
        understood,
    ];
    assert_eq!(personal.run(&attach).code, 0);
    let input = json!({"path": "/changes/t", "project": "a", "by": {"session": "local_0a1b"}});
    let ask = |personal: &Personal| {
        let ran = personal.run_in(
            personal.board.workdir(),
            &["--json", "call", "changes.ask"],
            &input.to_string(),
        );
        let document = json(&ran);
        assert_eq!(ran.code, 0, "{document}");
        document["data"]["output"].clone()
    };
    let first = ask(&personal);
    assert_eq!(first["outcome"], "filed", "{first}");
    let approve = first["approve"].as_str().unwrap();
    assert!(approve.contains(understood), "{approve}");
    let again = ask(&personal);
    assert_eq!(again["path"], first["path"], "{again}");
    let plan = personal.record("/changes/t/plans/1").unwrap();
    let attached: Vec<&Value> = (plan["records"].as_array().unwrap().iter())
        .filter(|each| **each == first["path"])
        .collect();
    assert_eq!(attached.len(), 1, "{plan}");
    let question = first["path"].as_str().unwrap();
    let (code, document) = called(
        &personal,
        "plans.answer",
        &[
            "--path",
            question,
            "--option",
            "approve",
            "--written_by",
            "plans/pane-answer",
        ],
    );
    assert_eq!(code, 0, "{document}");
    assert_eq!(approval(&personal).0, "missing");
    let answer = document["data"]["output"]["answer"]
        .as_str()
        .unwrap()
        .to_owned();
    personal.sign(&[&answer]);
    assert_eq!(approval(&personal).0, "pass");
    let (_, next) = called(&personal, "changes.next", &["--path", "/changes/t"]);
    let gate = next["data"]["output"]["gate"].as_array().unwrap();
    let signed = gate
        .iter()
        .find(|each| each["check"] == "data-signed")
        .unwrap();
    assert_eq!(signed["status"], "pass", "{signed}");
}

/// `changes.ask` with the change /changes/t in `personal`, asked by one
/// session under the project a: its exit code and its one document.
fn asking(personal: &Personal) -> (u8, Value) {
    let input = json!({"path": "/changes/t", "project": "a", "by": {"session": "local_0a1b"}});
    let ran = personal.run_in(
        personal.board.workdir(),
        &["--json", "call", "changes.ask"],
        &input.to_string(),
    );
    (ran.code, json(&ran))
}

/// The output of [`asking`], which must succeed.
fn ask(personal: &Personal) -> Value {
    let (code, document) = asking(personal);
    assert_eq!(code, 0, "{document}");
    document["data"]["output"].clone()
}

/// Points /changes/t at plan `number`, written beside it.
fn planned(personal: &Personal, number: u32) {
    let plan = json!({
        "$type": "changes/plan/v1", "text": format!("/changes/t/plans/{number}.md"), "uses": [],
        "answers": stores(),
    });
    let change = json!({
        "$type": "changes/change/v1", "title": "T", "mount": "/", "phase": "plan",
        "route": "owner", "plan": format!("/changes/t/plans/{number}"),
    });
    personal
        .write(&format!("changes/t/plans/{number}.json"), &plan.to_string())
        .write(&format!("changes/t/plans/{number}.md"), PLAN)
        .write("changes/t.json", &change.to_string());
}

/// The section of a plan that loosens a gate.
const LOOSENING: &str = "## Gate changes\n\nThe build gate warns where it refused.\n";

/// A plan that loosens a gate tells the owner so: the question quotes its
/// Gate changes section and the approving option names it. The twin plan
/// that changes no gate asks as before.
#[test]
fn ask_tells_the_owner_that_a_plan_loosens_a_gate_and_names_its_gate_changes_section() {
    let personal = Personal::enabling(&["plans", "changes"]);
    planned(&personal, 1);
    let mut answers = stores();
    answers["gates"] = json!("loosens");
    let plan = json!({
        "$type": "changes/plan/v1", "text": "/changes/t/plans/1.md", "uses": [],
        "answers": answers,
    });
    personal
        .write("changes/t/plans/1.json", &plan.to_string())
        .write("changes/t/plans/1.md", &format!("{PLAN}\n{LOOSENING}"));
    let loosening = ask(&personal);
    let question = loosening["question"].as_str().unwrap();
    assert!(
        question.contains("It loosens a gate: The build gate warns where it refused."),
        "{question}"
    );
    let approve = loosening["approve"].as_str().unwrap();
    assert!(
        approve.contains("including the gate loosening its Gate changes section describes"),
        "{approve}"
    );
    // The twin: the same plan answering none asks with neither line.
    let unchanged = Personal::enabling(&["plans", "changes"]);
    planned(&unchanged, 1);
    let asked = ask(&unchanged);
    for field in ["question", "approve"] {
        let text = asked[field].as_str().unwrap();
        assert!(!text.contains("loosen"), "{field}: {text}");
    }
}

#[test]
fn ask_files_one_question_per_plan_so_a_revised_plan_is_asked_again() {
    let personal = Personal::enabling(&["plans", "changes"]);
    let unplanned = json!({
        "$type": "changes/change/v1", "title": "T", "mount": "/", "phase": "plan",
    });
    personal.write("changes/t.json", &unplanned.to_string());
    let refused = asking(&personal).1;
    assert_eq!(refused["code"], "changes::ask::no_plan", "{refused}");
    planned(&personal, 1);
    let first = ask(&personal);
    assert_eq!(first["outcome"], "filed", "{first}");
    for field in ["question", "approve"] {
        let text = first[field].as_str().unwrap();
        assert!(text.contains("/changes/t/plans/1"), "{field}: {text}");
    }
    let again = ask(&personal);
    assert_eq!(again["outcome"], "merged", "{again}");
    assert_eq!(again["path"], first["path"]);
    let asked = first["path"].as_str().unwrap();
    let (code, document) = called(
        &personal,
        "plans.answer",
        &["--path", asked, "--option", "revise"],
    );
    assert_eq!(code, 0, "{document}");
    planned(&personal, 2);
    let revised = ask(&personal);
    assert_eq!(revised["outcome"], "filed", "{revised}");
    assert_ne!(revised["path"], first["path"]);
    let approve = revised["approve"].as_str().unwrap();
    assert!(approve.contains("/changes/t/plans/2"), "{approve}");
}

/// The review's exploit: an agent answers its own change's approval
/// question with `--written_by plans/pane-answer`, or names a person, and
/// owner-approval stays missing; the owner's signed round of the answer
/// passes it, and an edit of the answer after the round makes it missing.
#[test]
fn a_labelled_answer_leaves_owner_approval_missing_until_the_owner_signs_a_round_of_it() {
    for label in [["--written_by", "plans/pane-answer"], ["--person", "pat"]] {
        let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
        answered(&personal, &label);
        let (status, detail) = approval(&personal);
        assert_eq!(status, "missing", "{label:?}: {detail}");
        personal.sign(&[ANSWER]);
        assert_eq!(approval(&personal).0, "pass", "{label:?}");
        let mut edited = personal.record(ANSWER).unwrap();
        edited["words"] = json!("Changed after the round.");
        personal.write("projects/a/answers/q.json", &edited.to_string());
        assert_eq!(approval(&personal).0, "missing", "{label:?}");
    }
}

/// `changes.round` refuses an empty list, more than 20 records, a path
/// that holds nothing and a record that is not an answer or a decision,
/// each before it writes an effect; a good list writes one pending effect,
/// and asking again with the same list gives the same id.
#[test]
fn round_refuses_each_bad_list_and_writes_no_effect_and_a_good_list_asks_once() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    let many: Vec<String> = (0..21)
        .map(|n| format!("/projects/a/answers/{n}"))
        .collect();
    let mut over = Vec::new();
    for each in &many {
        over.extend(["--records", each.as_str()]);
    }
    let cases: [(&[&str], &str); 4] = [
        (&[], "changes::round::empty"),
        (&over, "changes::round::too_many"),
        (
            &["--records", "/projects/a/answers/none"],
            "changes::round::unread",
        ),
        (&["--records", QUESTION], "changes::round::not_owner_record"),
    ];
    for (flags, code) in cases {
        let (exit, refused) = called(&personal, "changes.round", flags);
        assert_ne!(exit, 0, "{code}: {refused}");
        assert_eq!(refused["code"], code, "{refused}");
        assert_eq!(personal.pending(), Vec::<String>::new(), "{code}");
    }
    let (exit, first) = called(&personal, "changes.round", &["--records", ANSWER]);
    assert_eq!(exit, 0, "{first}");
    let output = &first["data"]["output"];
    assert_eq!(output["state"], "asked", "{output}");
    let item = &output["items"][0];
    assert_eq!(
        (&item["path"], &item["type"]),
        (&json!(ANSWER), &json!("plans/answer/v2"))
    );
    assert!(
        item["digest"].as_str().unwrap().starts_with("sha256:"),
        "{item}"
    );
    let effect = output["effect"].as_str().unwrap().to_owned();
    assert_eq!(personal.pending(), std::slice::from_ref(&effect));
    let again = called(&personal, "changes.round", &["--records", ANSWER]).1;
    assert_eq!(again["data"]["output"]["effect"], effect.as_str());
    assert_eq!(personal.pending(), std::slice::from_ref(&effect));
}

/// `--unsigned true` lists the attached answer no signature covers, and
/// leaves it out once the owner signs a round of it; it writes nothing.
#[test]
fn unsigned_lists_an_attached_answer_until_a_round_covers_it() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let listed = |personal: &Personal| {
        let (code, document) = called(personal, "changes.round", &["--unsigned", "true"]);
        assert_eq!(code, 0, "{document}");
        document["data"]["output"]["unsigned"][0]["changes"].clone()
    };
    assert_eq!(
        listed(&personal),
        json!([{"change": "/changes/t", "records": [ANSWER]}])
    );
    assert_eq!(personal.pending(), Vec::<String>::new());
    personal.sign(&[ANSWER]);
    assert_eq!(listed(&personal), json!([]));
}

/// Reviews sec-k and sec-l: the Touch ID statement of changes.approve shows
/// none of the typed fields of the answer it followed, so a signed approval
/// passes owner-approval for the revision it names and covers that answer
/// for no other check: data-signed stays missing until a round the owner
/// signs covers the answer, and then passes.
#[test]
fn a_signed_approve_passes_owner_approval_only_and_data_signed_waits_for_a_round() {
    let personal = asked("Approve the plan.");
    let understood = "/changes/t/understanding/data";
    let record = json!({
        "$type": "changes/understanding/v1", "change": "/changes/t", "subject": "data",
        "questions": [{"question": "Q?", "answer": "A.", "design": "A."}],
    });
    personal.write("changes/t/understanding/data.json", &record.to_string());
    let attach = [
        "call",
        "changes.attach",
        "--path",
        "/changes/t",
        "--ref",
        understood,
    ];
    assert_eq!(personal.run(&attach).code, 0);
    let input = json!({"path": "/changes/t", "project": "a", "by": {"session": "local_0a1b"}});
    let ran = personal.run_in(
        personal.board.workdir(),
        &["--json", "call", "changes.ask"],
        &input.to_string(),
    );
    let filed = json(&ran)["data"]["output"].clone();
    let question = filed["path"].as_str().unwrap();
    let (code, document) = called(
        &personal,
        "plans.answer",
        &["--path", question, "--option", "approve"],
    );
    assert_eq!(code, 0, "{document}");
    let answer = document["data"]["output"]["answer"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(data_signed(&personal), "missing");
    let asked = called(&personal, "changes.approve", &["--path", "/changes/t"]).1;
    let effect = asked["data"]["output"]["effect"]
        .as_str()
        .unwrap()
        .to_owned();
    personal.answer(&effect, "approve");
    assert_eq!(approval(&personal).0, "pass");
    assert_eq!(data_signed(&personal), "missing");
    personal.sign(&[&answer]);
    assert_eq!(data_signed(&personal), "pass");
}

/// Rewrites the approval question so it blocks `blocks` and its `approve`
/// option says `approve` and approves the revision it names, leaving the
/// owner's answer as it is.
fn rewrite_question(personal: &Personal, blocks: &str, approve: &str) {
    let mut question = personal.record(QUESTION).unwrap();
    question["blocks"] = json!(blocks);
    question["options"][0] = option(approve);
    personal.write("projects/a/questions/q.json", &question.to_string());
}

/// Review A's first replay probe: the owner signs a round of the answer
/// approving /changes/t, and an agent rewrites the answer's question to
/// block /changes/u and name its plan, then attaches both to /changes/u.
/// The round binds the question, so /changes/u's owner-approval stays
/// missing; a round the owner signs of the rewritten question passes it.
#[test]
fn a_signed_answer_does_not_approve_another_change_once_its_question_is_rewritten() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal).0, "pass");
    let change = json!({
        "$type": "changes/change/v1", "title": "U", "mount": "/", "phase": "plan",
        "route": "owner", "plan": "/changes/u/plans/1",
    });
    let plan = json!({
        "$type": "changes/plan/v1", "text": "/changes/u/plans/1.md", "uses": [],
        "answers": stores(),
    });
    personal
        .write("changes/u.json", &change.to_string())
        .write("changes/u/plans/1.json", &plan.to_string())
        .write("changes/u/plans/1.md", PLAN);
    rewrite_question(
        &personal,
        "/changes/u",
        "Approve /changes/u as planned in /changes/u/plans/1.",
    );
    for each in [QUESTION, ANSWER] {
        let attach = [
            "call",
            "changes.attach",
            "--path",
            "/changes/u",
            "--ref",
            each,
        ];
        let attached = personal.run(&attach);
        assert_eq!(attached.code, 0, "{}", text(&attached.stderr));
    }
    let (status, detail) = approval_of(&personal, "/changes/u");
    assert_eq!(status, "missing", "{detail}");
    personal.sign(&[ANSWER]);
    assert_eq!(approval_of(&personal, "/changes/u").0, "pass");
}

/// Review A's second replay probe: after the owner signs a round of the
/// answer approving plans/1, the plan is replaced by a substantively
/// different plans/2, and an agent rewrites the option to name plans/2.
/// The round binds the question, so owner-approval stays missing; a round
/// the owner signs of the rewritten question passes it.
#[test]
fn a_signed_answer_does_not_approve_a_later_plan_revision_once_its_option_is_rewritten() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal).0, "pass");
    plan_record(&personal, "2", "/changes/t/plans/2.md");
    personal.write(
        "changes/t/plans/2.md",
        &PLAN.replace("A suite stops.", "A suite stops and retries."),
    );
    point_at(&personal, "/changes/t/plans/2");
    assert_eq!(approval(&personal).0, "missing");
    rewrite_question(
        &personal,
        "/changes/t",
        "Approve /changes/t as planned in /changes/t/plans/2.",
    );
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing", "{detail}");
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal).0, "pass");
}

/// Review A's hand-written round: an agent writes a pending `changes.round`
/// effect itself, with 21 items whose first names the real answer and its
/// true digests under a false line. Once the owner approves it,
/// owner-approval stays missing; the round `changes round` asks passes it.
#[test]
fn a_hand_written_round_of_twenty_one_items_with_a_false_line_approves_nothing() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    let (_, real) = called(&personal, "changes.round", &["--records", ANSWER]);
    let mut first = real["data"]["output"]["items"][0].clone();
    let honest = first.clone();
    first["line"] = json!("Order lunch / chose: sandwiches");
    let mut items = vec![first];
    for n in 0..20 {
        let mut each = honest.clone();
        each["path"] = json!(format!("/projects/a/answers/x{n}"));
        items.push(each);
    }
    // The path `changes round` gives a list, so only the false line, and
    // then only the count, is what is wrong.
    for items in [items[..1].to_vec(), items.clone()] {
        let at = approve_written(&personal, &items);
        let (status, detail) = approval(&personal);
        assert_eq!(status, "missing", "{at}: {detail}");
    }
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal).0, "pass");
}

/// Writes a pending `changes.round` effect of `items` by hand, at the path
/// `changes round` gives that list, as an agent could, and has the owner
/// approve it; returns the path.
fn approve_written(personal: &Personal, items: &[Value]) -> String {
    let record = json!({"round": items});
    let key = board_model::Digest::of(board_model::canonical_json(&record).as_bytes()).hex();
    let at = format!("/rounds/{}", &key[..16]);
    let record = record.to_string();
    let decide = [
        "decide",
        "--capability",
        "changes.round",
        "--path",
        &at,
        "--record",
        "-",
    ];
    let before = personal.pending();
    let ran = personal.run_as(Some("changes"), personal.board.workdir(), &decide, &record);
    let written: Vec<String> = (personal.pending().into_iter())
        .filter(|each| !before.contains(each))
        .collect();
    let [effect] = written.as_slice() else {
        panic!("one pending effect: {written:?} {}", text(&ran.stderr));
    };
    personal.answer(effect, "approve");
    at
}

/// `changes round` names the question of each answer by its path as well
/// as its digest. A round whose item names another question's path, once
/// the owner approves it, leaves owner-approval missing; its twin with the
/// true path passes.
#[test]
fn a_round_naming_another_question_path_approves_nothing_and_its_twin_with_the_true_path_passes() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    let (_, real) = called(&personal, "changes.round", &["--records", ANSWER]);
    let honest = real["data"]["output"]["items"][0].clone();
    assert_eq!(honest["question_path"], QUESTION, "{honest}");
    let mut other = honest;
    other["question_path"] = json!("/projects/a/questions/other");
    let at = approve_written(&personal, &[other]);
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing", "{at}: {detail}");
    let effect = real["data"]["output"]["effect"].as_str().unwrap();
    personal.answer(effect, "approve");
    assert_eq!(approval(&personal).0, "pass");
}

/// A round the owner signed before Board wrote `question_path`, whose item
/// leaves it out, still passes owner-approval.
#[test]
fn a_round_signed_without_question_path_still_passes_owner_approval() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    let (_, real) = called(&personal, "changes.round", &["--records", ANSWER]);
    let mut old = real["data"]["output"]["items"][0].clone();
    assert!(
        old.as_object_mut()
            .unwrap()
            .remove("question_path")
            .is_some(),
        "{old}"
    );
    assert_eq!(approval(&personal).0, "missing");
    approve_written(&personal, &[old]);
    assert_eq!(approval(&personal).0, "pass");
}

/// Both reviews' high finding, end to end: after the owner signs a round of
/// the pane's answer approving plans/1, an agent rewrites the approved
/// revision's text in place. The round binds the revision and its text, so
/// owner-approval goes missing; unedited, it passes, and a round the owner
/// signs of the edited plan passes it again.
#[test]
fn a_plan_edited_in_place_after_the_owner_signs_a_round_makes_owner_approval_missing() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal).0, "pass");
    let edited = PLAN.replace("A suite stops.", "A suite deletes every store it finds.");
    let put = personal.run_in(
        personal.board.workdir(),
        &["put", "/changes/t/plans/1.md"],
        &edited,
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing", "{detail}");
    personal.sign(&[ANSWER]);
    assert_eq!(approval(&personal).0, "pass");
}

/// The same for the owner's decision whose `decides` names the revision.
#[test]
fn a_plan_edited_in_place_after_the_owner_signs_a_deciding_decision_makes_owner_approval_missing() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    decided(
        &personal,
        &["--decides", "/changes/t/plans/1", "--refs", "/changes/t"],
    );
    assert_eq!(approval(&personal).0, "pass");
    personal.write(
        "changes/t/plans/1.md",
        &format!("{PLAN}\nAnd one more thing.\n"),
    );
    assert_eq!(approval(&personal).0, "missing");
}

/// The fixture with an attached data understanding check and the approval
/// question `changes ask` files, answered `approve`, and the owner's signed
/// changes.approve of it, which passes owner-approval.
fn approved_with_data() -> Personal {
    let personal = asked("Approve the plan.");
    let record = json!({
        "$type": "changes/understanding/v1", "change": "/changes/t", "subject": "data",
        "questions": [{"question": "Q?", "answer": "A.", "design": "A."}],
    });
    personal.write("changes/t/understanding/data.json", &record.to_string());
    let attach = [
        "call",
        "changes.attach",
        "--path",
        "/changes/t",
        "--ref",
        "/changes/t/understanding/data",
    ];
    assert_eq!(personal.run(&attach).code, 0);
    let input = json!({"path": "/changes/t", "project": "a", "by": {"session": "local_0a1b"}});
    let ran = personal.run_in(
        personal.board.workdir(),
        &["--json", "call", "changes.ask"],
        &input.to_string(),
    );
    let question = json(&ran)["data"]["output"]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let answer = called(
        &personal,
        "plans.answer",
        &["--path", &question, "--option", "approve"],
    );
    assert_eq!(answer.0, 0, "{}", answer.1);
    let asked = called(&personal, "changes.approve", &["--path", "/changes/t"]).1;
    let effect = asked["data"]["output"]["effect"]
        .as_str()
        .unwrap()
        .to_owned();
    personal.answer(&effect, "approve");
    assert_eq!(approval(&personal).0, "pass");
    personal
}

/// The status of the change's data-signed check.
fn data_signed(personal: &Personal) -> Value {
    let (_, next) = called(personal, "changes.next", &["--path", "/changes/t"]);
    let gate = next["data"]["output"]["gate"].as_array().unwrap().clone();
    (gate.into_iter())
        .find(|each| each["check"] == "data-signed")
        .unwrap()["status"]
        .clone()
}

/// Review G's medium finding: the owner's signed changes.approve binds the
/// question its answer answers and the understanding check its option
/// names, so rewriting the understanding check afterwards voids the
/// approval and owner-approval goes missing; unedited it passes.
#[test]
fn a_signed_approve_stops_approving_once_the_understanding_check_is_rewritten() {
    let personal = approved_with_data();
    let mut record = personal.record("/changes/t/understanding/data").unwrap();
    record["questions"][0]["answer"] = json!("Every viewer's name.");
    personal.write("changes/t/understanding/data.json", &record.to_string());
    assert_eq!(approval(&personal).0, "missing");
    let twin = approved_with_data();
    assert_eq!(approval(&twin).0, "pass");
}

/// Review H's low finding: `changes round` refuses an answer whose shown
/// text holds a bidirectional override, with its code, and writes nothing;
/// the same answer without it asks.
#[test]
fn round_refuses_an_answer_holding_a_hidden_character_and_asks_its_twin() {
    let personal = asked("Approve /changes/t as planned in /changes/t/plans/1.");
    answered(&personal, &[]);
    let mut answer = personal.record(ANSWER).unwrap();
    let override_mark = char::from_u32(0x202E).unwrap();
    answer["words"] = json!(format!("Yes{override_mark}, approve it."));
    personal.write("projects/a/answers/q.json", &answer.to_string());
    let (exit, refused) = called(&personal, "changes.round", &["--records", ANSWER]);
    assert_ne!(exit, 0, "{refused}");
    assert_eq!(
        refused["code"], "changes::round::hidden_character",
        "{refused}"
    );
    assert_eq!(personal.pending(), Vec::<String>::new());
    answer["words"] = json!("Yes, approve it.");
    personal.write("projects/a/answers/q.json", &answer.to_string());
    let (exit, asked) = called(&personal, "changes.round", &["--records", ANSWER]);
    assert_eq!(exit, 0, "{asked}");
    assert_eq!(asked["data"]["output"]["state"], "asked");
}
