//! The owner-approval check counts an answer or a decision only when it is
//! labelled the owner's, by its `by.person` or `written_by`. Each refusal
//! has an admitted twin.

use serde_json::json;

use super::{PATH, PERSON, UNMET, answer, approving, given};
use crate::gates::{Read, Status, gate, reads};

/// The status and detail of the fixture change's owner-approval check at
/// plan, with `records` attached.
fn approval_with(records: super::Records) -> (Status, String) {
    let observed = (approving("plan").with(json!({"route": "owner"})))
        .records(records)
        .observed();
    let found = gate(&observed);
    let check = found
        .into_iter()
        .find(|each| each.check == "owner-approval");
    let check = check.unwrap();
    (check.status, check.detail)
}

#[test]
fn an_answer_naming_a_check_after_the_change_does_not_approve_its_plan_and_the_bare_path_does() {
    let owner = json!({"by": {"person": PERSON}});
    let anchored = approval_with(answer("/changes/t#design-conformance", "approve", &owner));
    assert_eq!(anchored, (Status::Missing, UNMET.to_owned()));
    let bare = approval_with(answer(PATH, "approve", &owner));
    assert_eq!(bare, (Status::Pass, String::new()));
}

/// A change whose plan answers mockups and stored, lists [`super::MOCKUP`]
/// and `/artifacts/m2` with neighbours, and has its data understanding
/// check attached, with the question and the owner's answer choosing
/// option `approve`, which approves the plan's revision and whose `refs`
/// are `refs`, in a question blocking the change.
fn combined(refs: &[String]) -> super::Given {
    let ux = format!("{}\n{}", super::mockups_list(), super::NEIGHBOURS);
    let plan = super::planned(&ux, "One record per call.");
    let options = json!([
        {"id": "approve", "text": "Approve the plan.", "approves": "/changes/t/plans/1", "refs": refs},
        {"id": "b", "text": "Revise the plan first."},
    ]);
    let question = json!({"question": "Approve?", "options": options, "blocks": PATH});
    let body = json!({"question": "/q/1", "choice": "approve", "by": {"person": PERSON}});
    let records = vec![
        (super::UNDERSTOOD, super::understanding(&json!({}))),
        ("/q/1", ("plans/question/v2", question)),
        ("/a/1", ("plans/answer/v2", body)),
    ];
    (given("plan").answers(json!({"ux": "mockups", "data": "stored", "lifecycle": "none"})))
        .plan(Some(&plan))
        .records(records)
        .with(json!({"route": "owner"}))
}

/// Every record [`combined`]'s approving option concerns: the
/// understanding check and a version of each mockup.
fn all_refs() -> Vec<String> {
    vec![
        super::UNDERSTOOD.to_owned(),
        super::version_of(super::MOCKUP),
        super::version_of("/artifacts/m2"),
    ]
}

/// Decision 1314Z: one answer whose chosen option approves the change's
/// current plan revision and whose `refs` name its data understanding
/// check and a version of each mockup passes owner-approval, data-signed
/// and mockups together.
#[test]
fn one_answer_naming_the_change_its_understanding_check_and_each_mockup_passes_all_three() {
    let checks = combined(&all_refs()).statuses();
    for id in ["owner-approval", "data-signed", "mockups"] {
        assert_eq!(checks[id], "pass", "{id}: {checks:?}");
    }
}

/// The twin whose option's `refs` leave out the understanding check still
/// approves the plan, and data-signed stays missing and names the record.
#[test]
fn an_option_without_the_understanding_checks_path_fails_data_signed_and_names_it() {
    let change = combined(&all_refs()[1..]);
    let checks = change.statuses();
    assert_eq!(checks["owner-approval"], "pass");
    assert_eq!(checks["mockups"], "pass");
    let (status, detail) = change.check("data-signed");
    assert_eq!(status, "missing");
    assert!(
        detail.ends_with(&format!(
            "; the owner's answer /a/1 approves the plan of {PATH} but its refs do not name {}; \
             run the understanding-check skill, then have the owner answer the question `board \
             changes ask` files",
            super::UNDERSTOOD
        )),
        "{detail}"
    );
}

/// An approving answer labelled as written through the owner's pane, or
/// naming the owner in `by.person`, passes owner-approval unsigned, and
/// its twin that names only a session leaves it missing.
#[test]
fn a_labelled_answer_passes_owner_approval_and_one_naming_only_a_session_does_not() {
    let labels = [
        json!({"by": {"session": "local_1"}, "written_by": "plans/pane-answer"}),
        json!({"by": {"person": PERSON}}),
        json!({"by": {"person": PERSON}, "written_by": "claude-code/ask"}),
    ];
    let change = |label: &serde_json::Value| {
        (approving("plan").with(json!({"route": "owner"})))
            .records(answer(PATH, "approve", label))
            .labelled()
    };
    for label in labels {
        assert_eq!(
            change(&label).check("owner-approval"),
            ("pass", String::new()),
            "{label}"
        );
    }
    let session = json!({"by": {"session": "local_1"}});
    assert_eq!(
        change(&session).check("owner-approval"),
        ("missing", UNMET.to_owned())
    );
}

/// An unlabelled answer counts once a round the owner signed covers it,
/// since only the signature says the owner gave it.
#[test]
fn an_unlabelled_answer_a_round_covers_passes_owner_approval_and_uncovered_does_not() {
    let unnamed = json!({"by": {"session": "local_1"}});
    let change = || {
        (approving("plan").with(json!({"route": "owner"})))
            .records(answer(PATH, "approve", &unnamed))
    };
    assert_eq!(
        change().covered(vec!["/a/1"]).check("owner-approval").0,
        "pass"
    );
    assert_eq!(change().uncovered().check("owner-approval").0, "missing");
}

/// A decision that names the owner in `by.person` and decides the plan
/// passes owner-approval only when a round covers it.
#[test]
fn a_decision_naming_the_owner_passes_owner_approval_only_when_a_round_covers_it() {
    let body = json!({
        "refs": [PATH], "decides": "/changes/t/plans/1", "by": {"person": PERSON},
    });
    let change = || {
        (approving("plan").with(json!({"route": "owner"})))
            .records(vec![("/d", ("plans/decision/v1", body.clone()))])
    };
    assert_eq!(change().uncovered().check("owner-approval").0, "missing");
    assert_eq!(
        change().covered(vec!["/d"]).check("owner-approval").0,
        "pass"
    );
}

/// One combined answer approving the plan, whose `refs` name its
/// understanding check and a version of each mockup, passes none of the three owner checks until a round covers
/// it, and all three once it does.
#[test]
fn an_uncovered_combined_answer_passes_none_of_the_owner_checks_and_covered_passes_all() {
    let checks = combined(&all_refs()).uncovered().statuses();
    for id in ["owner-approval", "data-signed", "mockups"] {
        assert_eq!(checks[id], "missing", "{id}: {checks:?}");
    }
    let checks = combined(&all_refs()).covered(vec!["/a/1"]).statuses();
    for id in ["owner-approval", "data-signed", "mockups"] {
        assert_eq!(checks[id], "pass", "{id}: {checks:?}");
    }
}

/// Owner checks read the owner's rounds, and a check that counts nothing
/// the owner gave does not.
#[test]
fn every_owner_check_reads_the_rounds_and_a_check_of_the_agents_does_not() {
    let observed = given("plan").observed();
    assert!(reads(observed.checks()).contains(&Read::Covered));
    let checks: Vec<crate::flow::Check> = serde_json::from_value(json!([
        {"id": "head", "kind": "field", "field": "head"},
        {"id": "suite-run", "kind": "run", "scope": "full"},
    ]))
    .unwrap();
    assert!(!reads(&checks).contains(&Read::Covered));
    let waivable: Vec<crate::flow::Check> = serde_json::from_value(json!([
        {"id": "suite-run", "kind": "run", "scope": "full", "waivable": true},
    ]))
    .unwrap();
    assert!(reads(&waivable).contains(&Read::Covered));
}

#[test]
fn a_question_that_repeats_an_option_id_approves_nothing_and_its_twin_with_distinct_ids_does() {
    let approves = format!("Approve {PATH} as planned in {PATH}/plans/1.");
    let records = |second: &str| {
        let options = json!([
            {"id": "approve", "text": "Yes, order the sandwiches."},
            {"id": second, "text": approves, "approves": "/changes/t/plans/1"},
        ]);
        let question = json!({"question": "Lunch?", "options": options, "blocks": PATH});
        let body = json!({"question": "/q/1", "choice": "approve"});
        vec![
            ("/q/1", ("plans/question/v2", question)),
            ("/a/1", ("plans/answer/v2", body)),
        ]
    };
    assert_eq!(
        approval_with(records("approve")),
        (Status::Missing, UNMET.to_owned())
    );
    // With distinct ids the answer chose the lunch option, which approves
    // nothing; choosing the approving option passes.
    assert_eq!(approval_with(records("other")).0, Status::Missing);
    let mut chose = records("approve");
    chose[0].1.1["options"][0]["id"] = json!("lunch");
    assert_eq!(approval_with(chose).0, Status::Pass);
}
