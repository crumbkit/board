//! Each owner approval binds to one revision of the plan, and the
//! owner-approval check counts it while the current plan differs from that
//! revision only in routine parts. Each refusal has an admitted twin.

use serde_json::{Value, json};

use super::{
    Given, PATH, PERSON, PLAN, Records, STORES, UNDERSTOOD, approving, revision, understanding,
};
use crate::gates::{Approval, Status, gate};

/// The earlier revision the fixture approvals approve.
const EARLIER: &str = "/changes/t/plans/0";
/// The fixture change's current revision.
const CURRENT: &str = "/changes/t/plans/1";

fn stores() -> Value {
    serde_json::from_str(STORES).unwrap()
}

/// The owner's answer, with its question, choosing the option that
/// approves the change as planned in `revision`.
fn owners_answer(revision: &str) -> Records {
    let options = json!([
        {"id": "approve", "text": format!("Approve {PATH} as planned in {revision}."), "approves": revision},
        {"id": "revise", "text": "Revise the plan, then ask again."},
    ]);
    let question = json!({"question": "Approve?", "options": options, "blocks": PATH});
    let body = json!({"question": "/q/1", "choice": "approve", "by": {"person": PERSON}});
    vec![
        ("/q/1", ("plans/question/v2", question)),
        ("/a/1", ("plans/answer/v2", body)),
    ]
}

/// A plan record of the fixture change whose text is at `<path>.md`, with
/// `answers`, `fields` over it and `records` attached.
fn record(path: &str, answers: &Value, fields: &Value, records: &[&str]) -> Value {
    let mut body = json!({
        "text": format!("{path}.md"), "uses": [], "answers": answers, "records": records,
    });
    for (key, value) in fields.as_object().unwrap() {
        body[key] = value.clone();
    }
    body
}

/// The fixture change at plan with `records`, whose earlier revision gave
/// `earlier` and attached `under_earlier`, and whose current revision gives
/// `text` with `answers` and `fields` and holds every record.
fn revised(
    records: Records,
    under_earlier: &[&str],
    earlier: &str,
    text: &str,
    answers: &Value,
    fields: &Value,
) -> Given {
    let every: Vec<&str> = records.iter().map(|(path, _)| *path).collect();
    let revisions = vec![
        revision(
            EARLIER,
            &record(EARLIER, &stores(), &json!({}), under_earlier),
            Some(earlier),
        ),
        revision(
            CURRENT,
            &record(CURRENT, answers, fields, &every),
            Some(text),
        ),
    ];
    (approving("plan").with(json!({"route": "owner"})))
        .answers(answers.clone())
        .plan(Some(text))
        .records(records)
        .revisions(Ok(revisions))
}

/// The owner's answer attached under the earlier revision, which gave the
/// fixture plan, and a current revision giving `text`, `answers` and
/// `fields`.
fn answered_earlier(text: &str, answers: &Value, fields: &Value) -> Given {
    revised(
        owners_answer(EARLIER),
        &["/q/1", "/a/1"],
        PLAN,
        text,
        answers,
        fields,
    )
}

/// The status and detail of the owner-approval check, with `approval` read.
fn approval(given: &Given, approval: Approval) -> (Status, String) {
    let mut observed = given.observed();
    observed.approval = approval;
    let check = (gate(&observed).into_iter())
        .find(|each| each.check == "owner-approval")
        .unwrap();
    (check.status, check.detail)
}

fn owner_approval(given: &Given) -> (Status, String) {
    approval(given, Approval::None)
}

#[test]
fn a_revision_that_changes_the_outcome_makes_the_answer_lapse_and_names_the_revision() {
    let text = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let (status, detail) = owner_approval(&answered_earlier(&text, &stores(), &json!({})));
    assert_eq!(status, Status::Missing);
    assert_eq!(
        detail,
        "the owner approved plans/0 in /a/1, and the current plan changes its Outcome section; \
         ask the owner again with the question `board changes ask` files, or with `board \
         changes approve` and Touch ID"
    );
}

#[test]
fn each_substantive_section_and_answer_makes_the_answer_lapse() {
    let cases = [
        (
            "Retries.",
            "Retries and backoff.",
            "its Out of scope section",
        ),
        (
            "No UI change: suites run headless.",
            "No UI change: suites run in the background.",
            "its UX section",
        ),
        (
            "## Data\n\nNone.",
            "## Data\n\nOne row per run.",
            "its Data section",
        ),
    ];
    for (from, to, named) in cases {
        let text = PLAN.replace(from, to);
        let (status, detail) = owner_approval(&answered_earlier(&text, &stores(), &json!({})));
        assert_eq!(status, Status::Missing, "{named}");
        assert!(detail.contains(&format!("changes {named};")), "{detail}");
    }
    let answers = json!({"ux": "none", "data": "stored", "lifecycle": "record"});
    let (status, detail) = owner_approval(&answered_earlier(PLAN, &answers, &json!({})));
    assert_eq!(status, Status::Missing);
    assert!(
        detail.contains("changes its `lifecycle` answer;"),
        "{detail}"
    );
}

#[test]
fn a_section_the_revision_drops_counts_as_empty_text_and_lapses() {
    let text = PLAN.replace("## Out of scope\n\nRetries.\n\n", "");
    let (status, detail) = owner_approval(&answered_earlier(&text, &stores(), &json!({})));
    assert_eq!(status, Status::Missing);
    assert!(
        detail.contains("changes its Out of scope section;"),
        "{detail}"
    );
}

#[test]
fn routine_rewrites_keep_the_answer_and_the_detail_names_the_approved_revision() {
    let decided = format!("{PLAN}\n## Decisions\n\n- Kept the timeout per suite.\n");
    let tested = format!("{PLAN}\n## Tests\n\n- A suite stops.\n");
    let problem = PLAN.replace("Suites hang.", "Suites hang for hours.");
    let cases = [
        (
            PLAN.to_owned(),
            json!({"paths": ["/repos/x/tests/a.rs", "/repos/x/docs/a.md", "/repos/x/CHANGELOG.md"]}),
            "its `paths`",
        ),
        (
            PLAN.to_owned(),
            json!({"owed": [{"rule": "/rules/a", "why": "Later."}]}),
            "its `owed`",
        ),
        (
            PLAN.to_owned(),
            json!({"considered": [{"records": ["/r"], "why": "Unrelated."}]}),
            "its `considered`",
        ),
        (tested, json!({}), "its Tests section"),
        (problem, json!({}), "its Problem section"),
        (decided, json!({}), "its Decisions section"),
    ];
    for (text, fields, named) in cases {
        let (status, detail) = owner_approval(&answered_earlier(&text, &stores(), &fields));
        assert_eq!(status, Status::Pass, "{named}: {detail}");
        assert_eq!(
            detail,
            format!(
                "the owner approved plans/0 in /a/1, and the current plan changes only {named} \
                 since, which needs no new approval"
            )
        );
    }
}

#[test]
fn a_whitespace_reflow_of_the_outcome_keeps_the_answer_and_a_changed_data_answer_does_not() {
    let text = PLAN.replace("A suite stops.", "A suite\n   stops.");
    let (status, _) = owner_approval(&answered_earlier(&text, &stores(), &json!({})));
    assert_eq!(status, Status::Pass);
    let answers = json!({"ux": "none", "data": "none", "lifecycle": "none"});
    let changed = answered_earlier(PLAN, &answers, &json!({}));
    let mut observed = changed.observed();
    // A plan answering data none needs no approval, so the gate reads the
    // stored answer while the revision records the changed one.
    observed.answers = serde_json::from_value(stores()).unwrap();
    let check = (gate(&observed).into_iter())
        .find(|each| each.check == "owner-approval")
        .unwrap();
    assert_eq!(check.status, Status::Missing);
    assert!(
        check.detail.contains("changes its `data` answer;"),
        "{}",
        check.detail
    );
}

/// The owner's decision whose refs name the change and `refs`, and that
/// decides `decides` when given.
fn decision(refs: &[&str], decides: Option<&str>) -> Records {
    let refs: Vec<&str> = std::iter::once(PATH).chain(refs.iter().copied()).collect();
    let mut body = json!({"refs": refs, "by": {"person": PERSON}});
    if let Some(decides) = decides {
        body["decides"] = json!(decides);
    }
    vec![("/d/1", ("plans/decision/v1", body))]
}

/// The owner's decision whose refs name the change and that decides
/// `decides`.
fn deciding(decides: &str) -> Records {
    decision(&[], Some(decides))
}

/// "Explicit only": a decision whose refs name the change and the current
/// revision but that decides nothing approves nothing, and its twin that
/// decides the current revision approves it.
#[test]
fn a_decision_whose_refs_name_the_current_revision_approves_only_when_it_decides_it() {
    let content = revised(
        decision(&[CURRENT], None),
        &[],
        PLAN,
        PLAN,
        &stores(),
        &json!({}),
    );
    let (status, detail) = owner_approval(&content);
    assert_eq!(status, Status::Missing);
    assert!(
        detail.starts_with(
            "no plans/decision/v1 whose refs name /changes/t and whose decides names a revision of \
             the plan, such as /changes/t/plans/1, is attached"
        ),
        "{detail}"
    );
    let approving = revised(deciding(CURRENT), &[], PLAN, PLAN, &stores(), &json!({}));
    assert_eq!(owner_approval(&approving), (Status::Pass, String::new()));
}

/// A decision that decides another change's revision, or a section of this
/// change's plan, approves nothing.
#[test]
fn a_decision_deciding_another_change_s_revision_or_a_section_approves_nothing() {
    for decides in [
        "/changes/other/plans/1",
        "/changes/t/plans/1#data",
        "/changes/t",
    ] {
        let given = revised(deciding(decides), &[], PLAN, PLAN, &stores(), &json!({}));
        assert_eq!(owner_approval(&given).0, Status::Missing, "{decides}");
    }
}

/// The approval question `changes ask` filed for the change.
fn asked(revision: &str, blocks: &str) -> (&'static str, (&'static str, Value)) {
    let options = json!([
        {"id": "approve", "text": format!("Approve {PATH} as planned in {revision}."), "approves": revision},
        {"id": "revise", "text": "Revise the plan, then ask again."},
    ]);
    let question = json!({
        "question": format!("Do you approve the plan {revision} of {PATH} (T)?"),
        "options": options, "blocks": blocks,
    });
    ("/q/ask", ("plans/question/v2", question))
}

/// The owner's answer choosing `choice` in the approval question `asked`
/// gives, which `attached` says is attached.
fn answering(
    question: (&'static str, (&'static str, Value)),
    choice: &str,
    attached: bool,
) -> Records {
    let body = json!({"question": question.0, "choice": choice, "by": {"person": PERSON}});
    let mut records = vec![("/a/ask", ("plans/answer/v2", body))];
    if attached {
        records.push(question);
    }
    records
}

/// A decision that decides the approval question `changes ask` filed
/// approves nothing, because a decision names no option; the owner's reply
/// to that question is an answer.
#[test]
fn a_decision_deciding_the_approval_question_approves_nothing() {
    let mut records = deciding("/q/ask");
    records.push(asked(CURRENT, PATH));
    let given = revised(records, &[], PLAN, PLAN, &stores(), &json!({}));
    assert_eq!(owner_approval(&given).0, Status::Missing);
}

/// An answer approves the plan only when it chose an option of an attached
/// approval question blocking the change whose `approves` names one of its
/// revisions. A choice to revise, a question
/// that is not attached, a question blocking another change, an `approve`
/// option approving another change's revision, and a content question whose
/// chosen option's text names the change and the current revision all
/// approve nothing.
#[test]
fn only_the_approve_option_of_the_attached_approval_question_approves_the_plan() {
    let status = |records: Records| {
        let given = revised(records, &[], PLAN, PLAN, &stores(), &json!({}));
        owner_approval(&given).0
    };
    assert_eq!(
        status(answering(asked(CURRENT, PATH), "approve", true)),
        Status::Pass
    );
    assert_eq!(
        status(answering(asked(CURRENT, PATH), "revise", true)),
        Status::Missing
    );
    assert_eq!(
        status(answering(asked(CURRENT, PATH), "approve", false)),
        Status::Missing
    );
    assert_eq!(
        status(answering(asked(CURRENT, "/changes/other"), "approve", true)),
        Status::Missing
    );
    assert_eq!(
        status(answering(
            asked("/changes/other/plans/1", PATH),
            "approve",
            true
        )),
        Status::Missing
    );
    let options = json!([
        {"id": "a", "text": format!("Store runs as rows under {PATH}, as {CURRENT} says.")},
        {"id": "b", "text": "Store runs as files."},
    ]);
    let content = json!({"question": "Rows or files?", "options": options, "blocks": PATH});
    assert_eq!(
        status(answering(
            ("/q/ask", ("plans/question/v2", content)),
            "a",
            true
        )),
        Status::Missing
    );
}

#[test]
fn a_decision_approving_the_earlier_revision_lapses_on_a_data_change() {
    let text = PLAN.replace("## Data\n\nNone.", "## Data\n\nOne row per run.");
    let earlier = revised(
        deciding(EARLIER),
        &["/d/1"],
        PLAN,
        &text,
        &stores(),
        &json!({}),
    );
    let (status, detail) = owner_approval(&earlier);
    assert_eq!(status, Status::Missing);
    assert!(
        detail.starts_with(
            "the owner approved plans/0 in /d/1, and the current plan changes its Data section;"
        ),
        "{detail}"
    );
}

#[test]
fn a_decision_deciding_a_revision_s_text_file_approves_that_revision_wherever_it_is_attached() {
    let text = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let named = deciding("/changes/t/plans/0.md");
    let given = revised(named, &[], PLAN, &text, &stores(), &json!({}));
    let (status, detail) = owner_approval(&given);
    assert_eq!(status, Status::Missing);
    assert!(
        detail.starts_with("the owner approved plans/0 in /d/1,"),
        "{detail}"
    );
}

#[test]
fn an_answer_whose_option_names_a_revision_approves_that_revision() {
    let options = json!([
        {"id": "approve", "text": format!("Approve {PATH} as planned in {EARLIER}."), "approves": EARLIER},
        {"id": "revise", "text": "Revise the plan, then ask again."},
    ]);
    let question = json!({"question": "Approve?", "options": options, "blocks": PATH});
    let body = json!({"question": "/q/1", "choice": "approve", "by": {"person": PERSON}});
    let records = vec![
        ("/q/1", ("plans/question/v2", question)),
        ("/a/1", ("plans/answer/v2", body)),
    ];
    let text = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let given = revised(records.clone(), &[], PLAN, &text, &stores(), &json!({}));
    assert_eq!(owner_approval(&given).0, Status::Missing);
    let same = revised(records, &[], PLAN, PLAN, &stores(), &json!({}));
    let (status, detail) = owner_approval(&same);
    assert_eq!(status, Status::Pass);
    assert!(
        detail.starts_with("the owner approved plans/0 in /a/1,"),
        "{detail}"
    );
}

#[test]
fn an_approval_naming_a_revision_board_cannot_read_lapses_and_its_twin_passes() {
    let gone = revised(
        deciding("/changes/t/plans/gone"),
        &[],
        PLAN,
        PLAN,
        &stores(),
        &json!({}),
    );
    assert_eq!(
        owner_approval(&gone),
        (
            Status::Missing,
            "the owner approved plans/gone in /d/1, which Board can no longer read; ask the \
             owner again with the question `board changes ask` files, or with `board changes \
             approve` and Touch ID"
                .to_owned()
        )
    );
    let held = revised(deciding(EARLIER), &[], PLAN, PLAN, &stores(), &json!({}));
    assert_eq!(owner_approval(&held).0, Status::Pass);
}

#[test]
fn a_refused_listing_of_the_revisions_leaves_the_check_missing_with_the_refusal() {
    let given = (approving("plan").with(json!({"route": "owner"})))
        .records(owners_answer(CURRENT))
        .revisions(Err("changes::board::refused: query failed".to_owned()));
    assert_eq!(
        owner_approval(&given),
        (
            Status::Missing,
            "Board could not list the revisions of the plan of /changes/t, so it cannot tell \
             which one the owner approved: changes::board::refused: query failed"
                .to_owned()
        )
    );
}

#[test]
fn a_touch_id_approval_of_the_earlier_revision_survives_a_path_rewrite_and_lapses_on_ux() {
    let none = revised(
        Vec::new(),
        &[],
        PLAN,
        PLAN,
        &stores(),
        &json!({"paths": ["/repos/x/tests/a.rs"]}),
    );
    let signed = || Approval::Signed {
        revision: EARLIER.to_owned(),
    };
    assert_eq!(
        approval(&none, signed()),
        (
            Status::Pass,
            "the owner approved plans/0 with Touch ID, and the current plan changes only its \
             `paths` since, which needs no new approval"
                .to_owned()
        )
    );
    let text = PLAN.replace("suites run headless", "suites show a spinner");
    let ux = revised(Vec::new(), &[], PLAN, &text, &stores(), &json!({}));
    let (status, detail) = approval(&ux, signed());
    assert_eq!(status, Status::Missing);
    assert!(
        detail.starts_with(
            "the owner approved plans/0 with Touch ID, and the current plan changes its UX section;"
        ),
        "{detail}"
    );
    let current = revised(Vec::new(), &[], PLAN, &text, &stores(), &json!({}));
    assert_eq!(
        approval(
            &current,
            Approval::Signed {
                revision: CURRENT.to_owned(),
            }
        ),
        (Status::Pass, String::new())
    );
}

#[test]
fn an_approval_of_the_current_revision_counts_though_another_lapsed() {
    let text = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let given = answered_earlier(&text, &stores(), &json!({}));
    assert_eq!(
        approval(
            &given,
            Approval::Signed {
                revision: CURRENT.to_owned(),
            }
        ),
        (Status::Pass, String::new())
    );
}

/// "Explicit only" for answers: an answer whose chosen option names the
/// change but no revision of its plan approves nothing, and its twin naming
/// the current revision approves it.
#[test]
fn an_answer_naming_the_change_but_no_revision_does_not_approve_and_its_twin_does() {
    let options = json!([
        {"id": "a", "text": format!("Store runs as rows under {PATH}.")},
        {"id": "b", "text": "Store runs as files."},
    ]);
    let question = json!({"question": "Rows or files?", "options": options});
    let body = json!({"question": "/q/1", "choice": "a", "by": {"person": PERSON}});
    let content = vec![
        ("/q/1", ("plans/question/v2", question)),
        ("/a/1", ("plans/answer/v2", body)),
    ];
    let given = revised(content, &[], PLAN, PLAN, &stores(), &json!({}));
    assert_eq!(owner_approval(&given).0, Status::Missing);
    let approving = revised(
        owners_answer(CURRENT),
        &[],
        PLAN,
        PLAN,
        &stores(),
        &json!({}),
    );
    assert_eq!(owner_approval(&approving), (Status::Pass, String::new()));
}

/// A Data sign-off whose refs name the change, its understanding check and
/// the current revision, as on the live board, and that decides the
/// understanding check, signs off data-signed and approves no plan; the
/// same decision deciding the current revision approves it.
#[test]
fn a_data_sign_off_naming_the_current_revision_does_not_approve_the_plan() {
    let data = PLAN.replace("## Data\n\nNone.", "## Data\n\nOne row per run.");
    let sign_off = vec![
        (UNDERSTOOD, understanding(&json!({}))),
        (
            "/d/data",
            (
                "plans/decision/v1",
                json!({
                    "decision": "The data the comments store is signed off.",
                    "refs": [PATH, UNDERSTOOD, CURRENT], "by": {"person": PERSON},
                    "decides": UNDERSTOOD,
                }),
            ),
        ),
    ];
    let given = revised(sign_off, &[], &data, &data, &stores(), &json!({}));
    let statuses = given.statuses();
    assert_eq!(
        (statuses["owner-approval"], statuses["data-signed"]),
        ("missing", "pass")
    );
    let plain = revised(deciding(CURRENT), &[], &data, &data, &stores(), &json!({}));
    assert_eq!(plain.statuses()["owner-approval"], "pass");
}

/// A mockup agreement whose refs name the current revision agrees the
/// mockup and approves no plan.
#[test]
fn a_mockup_agreement_naming_the_current_revision_does_not_approve_the_plan() {
    let agreed = vec![(
        "/d/ux",
        (
            "plans/decision/v1",
            json!({
                "decision": "Agreed.", "urls": [super::MOCKUP], "refs": [PATH, CURRENT],
                "by": {"person": PERSON},
            }),
        ),
    )];
    let ux = format!("{}\n{}", super::mockups_list(), super::NEIGHBOURS);
    let text = super::planned(&ux, "None.");
    let given = revised(agreed, &[], &text, &text, &stores(), &json!({}));
    assert_eq!(given.statuses()["owner-approval"], "missing");
}

/// The owner's answer /projects/board/answers/20261129T0312Z-a922: a path
/// added since the approved revision that is not a test, doc or CHANGELOG
/// path lapses the approval, and the detail names it; a removed path does
/// not.
#[test]
fn an_added_source_path_makes_the_answer_lapse_and_a_removed_path_does_not() {
    let added = json!({"paths": ["/repos/x/tests/a.rs", "/repos/x/src/main.rs"]});
    let (status, detail) = owner_approval(&answered_earlier(PLAN, &stores(), &added));
    assert_eq!(status, Status::Missing);
    assert_eq!(
        detail,
        "the owner approved plans/0 in /a/1, and the current plan changes its `paths`, adding \
         /repos/x/src/main.rs, which is not a test, doc or CHANGELOG path; ask the owner again \
         with the question `board changes ask` files, or with `board changes approve` and \
         Touch ID"
    );
    let mut earlier = record(EARLIER, &stores(), &json!({}), &["/q/1", "/a/1"]);
    earlier["paths"] = json!(["/repos/x/src/main.rs", "/repos/x/src/lib.rs"]);
    let removed = revised(
        owners_answer(EARLIER),
        &["/q/1", "/a/1"],
        PLAN,
        PLAN,
        &stores(),
        &json!({"paths": ["/repos/x/src/main.rs"]}),
    )
    .revisions(Ok(vec![
        revision(EARLIER, &earlier, Some(PLAN)),
        revision(
            CURRENT,
            &record(
                CURRENT,
                &stores(),
                &json!({"paths": ["/repos/x/src/main.rs"]}),
                &["/q/1", "/a/1"],
            ),
            Some(PLAN),
        ),
    ]));
    assert_eq!(owner_approval(&removed).0, Status::Pass);
}

/// The owner-approval check of plan is carried into each later phase, and
/// stops the change there only when an added source path lapsed the
/// approval; an added test path, or an Outcome rewrite after plan, does
/// not stop it.
#[test]
fn a_later_phase_waits_on_the_owner_when_an_added_source_path_lapses_the_approval() {
    let in_build = |text: &str, paths: Value| {
        let mut given = answered_earlier(text, &stores(), &json!({"paths": paths}));
        given.phase = "build";
        given
    };
    let lapsed = in_build(PLAN, json!(["/repos/x/src/main.rs"]));
    let check = (gate(&lapsed.observed()).into_iter())
        .find(|each| each.check == "owner-approval")
        .expect("the carried owner-approval check");
    assert_eq!(check.status, Status::Missing);
    assert_eq!(check.actor, crate::flow::Actor::Owner);
    assert!(
        check.detail.contains("adding /repos/x/src/main.rs"),
        "{}",
        check.detail
    );
    let tested = in_build(PLAN, json!(["/repos/x/tests/a.rs"]));
    assert!(
        !tested.statuses().contains_key("owner-approval"),
        "{:?}",
        tested.statuses()
    );
    let outcome = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let rewritten = in_build(&outcome, json!([]));
    assert!(
        !rewritten.statuses().contains_key("owner-approval"),
        "{:?}",
        rewritten.statuses()
    );
    let mut none = answered_earlier(
        PLAN,
        &json!({"ux": "none", "data": "none", "lifecycle": "none"}),
        &json!({"paths": ["/repos/x/src/main.rs"]}),
    );
    none.phase = "build";
    assert!(
        !none.statuses().contains_key("owner-approval"),
        "{:?}",
        none.statuses()
    );
}

/// A later phase cannot tell whether an added path lapsed the approval
/// when Board refuses to list the plan's revisions, so the carried check
/// fails closed and quotes the refusal; listed revisions with only a test
/// path added pass it.
#[test]
fn a_later_phase_waits_when_board_cannot_list_the_revisions_and_passes_when_it_can() {
    let mut refused = answered_earlier(PLAN, &stores(), &json!({"paths": ["/repos/x/tests/a.rs"]}))
        .revisions(Err(
            "board::query::timeout the query ran longer than 5s".to_owned()
        ));
    refused.phase = "build";
    let check = (gate(&refused.observed()).into_iter())
        .find(|each| each.check == "owner-approval")
        .expect("the carried owner-approval check");
    assert_eq!(check.status, Status::Missing);
    assert!(
        check.detail.contains("board::query::timeout"),
        "{}",
        check.detail
    );
    let mut listed = answered_earlier(PLAN, &stores(), &json!({"paths": ["/repos/x/tests/a.rs"]}));
    listed.phase = "build";
    assert!(
        !listed.statuses().contains_key("owner-approval"),
        "{:?}",
        listed.statuses()
    );
}

/// The owner-approval check's status and detail at `given`; none when the
/// gate lists no owner-approval check.
fn owner_check(given: &Given) -> Option<(Status, String)> {
    (gate(&given.observed()).into_iter())
        .find(|each| each.check == "owner-approval")
        .map(|check| (check.status, check.detail))
}

/// Review B's carried-check gap: past plan, an approving answer no round
/// covers yet keeps the change's phase, but a later revision that adds a
/// path lapsing that approval brings the change back to the owner, covered
/// or not. An added test path keeps it.
#[test]
fn a_later_phase_waits_on_the_owner_when_an_added_path_lapses_an_uncovered_approval() {
    let in_build = |paths: Value| {
        let mut given = answered_earlier(PLAN, &stores(), &json!({"paths": paths}));
        given.phase = "build";
        given
    };
    let source = json!(["/repos/x/src/main.rs"]);
    for given in [in_build(source.clone()).uncovered(), in_build(source)] {
        let (status, detail) = owner_check(&given).expect("the carried check");
        assert_eq!(status, Status::Missing);
        assert!(detail.contains("adding /repos/x/src/main.rs"), "{detail}");
    }
    let tested = in_build(json!(["/repos/x/tests/a.rs"])).uncovered();
    assert_eq!(owner_check(&tested), None);
}

/// Review H's carried-check finding: past plan, a change with no approving
/// record attached at all, signed or not, waits on the owner, since there
/// is no approval to carry; with the owner's answer attached, it does not.
#[test]
fn a_later_phase_with_no_approving_record_waits_on_the_owner_and_one_with_an_answer_does_not() {
    let in_build = |records: Records| {
        let mut given = revised(records, &[], PLAN, PLAN, &stores(), &json!({}));
        given.phase = "build";
        given
    };
    let (status, detail) = owner_check(&in_build(Vec::new())).expect("the carried check");
    assert_eq!(status, Status::Missing);
    assert!(
        detail.starts_with("no plans/decision/v1 whose refs name"),
        "{detail}"
    );
    assert_eq!(owner_check(&in_build(owners_answer(CURRENT))), None);
    assert_eq!(
        owner_check(&in_build(owners_answer(CURRENT)).uncovered()),
        None
    );
}

/// A revision that adds a source path lapses the owner's approval, in plan
/// and after it, whether a round covers the approval or not; one that adds
/// only a test, doc or CHANGELOG path keeps it. A security fix does not
/// widen what an approval covers.
#[test]
fn an_added_source_path_lapses_the_approval_and_an_added_test_doc_or_changelog_path_keeps_it() {
    let source = json!({"paths": ["/repos/x/src/main.rs"]});
    let (status, detail) = owner_check(&answered_earlier(PLAN, &stores(), &source)).unwrap();
    assert_eq!(status, Status::Missing);
    assert!(
        detail.starts_with(
            "the owner approved plans/0 in /a/1, and the current plan changes its `paths`, \
             adding /repos/x/src/main.rs, which is not a test, doc or CHANGELOG path; ask the \
             owner again"
        ),
        "{detail}"
    );
    let kept = json!({"paths": [
        "/repos/x/tests/a.rs", "/repos/x/docs/a.md", "/repos/x/CHANGELOG.md",
    ]});
    let (status, detail) = owner_check(&answered_earlier(PLAN, &stores(), &kept)).unwrap();
    assert_eq!(status, Status::Pass, "{detail}");
    let built = |fields: &Value| {
        let mut given = answered_earlier(PLAN, &stores(), fields);
        given.phase = "build";
        given
    };
    for given in [built(&source), built(&source).uncovered()] {
        let (status, _) = owner_check(&given).expect("the carried check");
        assert_eq!(status, Status::Missing);
    }
    for given in [built(&kept), built(&kept).uncovered()] {
        assert_eq!(owner_check(&given), None);
    }
}

/// A reading of the board's signed rounds: `on` or off, taken in the
/// sending effect `sending` when one is named.
fn reading(on: bool, sending: Option<&str>) -> board_ops::signed_rounds::SignedRounds {
    let mut reading = board_ops::signed_rounds::SignedRounds::default();
    reading.on = on;
    reading.listed = on;
    reading.why = "the fixture's reading".to_owned();
    reading.sending = sending.map(str::to_owned);
    reading
}

/// The fixture change in land with the owner's answer approving the
/// current plan attached, covered by a signed round or `uncovered`.
fn landing(uncovered: bool) -> Given {
    let mut given = revised(
        owners_answer(CURRENT),
        &[],
        PLAN,
        PLAN,
        &stores(),
        &json!({}),
    );
    given.phase = "land";
    if uncovered { given.uncovered() } else { given }
}

/// The owner's answer approve-and-close-carried: while `github push`,
/// `pr-create` or `merge` runs and the owner's file lists any board, the
/// carried owner-approval check counts only approvals the owner signed, so
/// an attached answer no signed round covers leaves the change waiting on
/// the owner.
#[test]
fn a_carried_check_in_a_sending_effect_with_boards_listed_refuses_an_unsigned_approval() {
    for sending in ["github push", "github pr-create", "github merge"] {
        let given = landing(true).reading(reading(true, Some(sending)));
        let (status, detail) = owner_check(&given).expect("the carried check");
        assert_eq!(status, Status::Missing, "{sending}");
        assert!(
            detail.starts_with("no plans/decision/v1 whose refs name"),
            "{detail}"
        );
        assert!(
            detail.contains("signed rounds are on in this board"),
            "{detail}"
        );
    }
}

/// The admitted twins: in a sending effect with boards listed, a signed
/// carried approval passes, whether a round covers the answer or the owner
/// signed changes.approve; outside a sending effect, or in one while the
/// file lists no board, an unsigned approval still carries as before.
#[test]
fn a_carried_check_passes_a_signed_approval_in_a_sending_effect_and_an_unsigned_one_outside_it() {
    let merging = || reading(true, Some("github merge"));
    assert_eq!(owner_check(&landing(false).reading(merging())), None);
    let mut observed = landing(true).reading(merging()).observed();
    observed.approval = Approval::Signed {
        revision: CURRENT.to_owned(),
    };
    let carried = (gate(&observed).into_iter()).find(|each| each.check == "owner-approval");
    assert!(carried.is_none(), "{carried:?}");
    for unsigned in [
        landing(true),
        landing(true).reading(reading(true, None)),
        landing(true).reading(reading(false, None)),
        landing(true).reading(reading(false, Some("github merge"))),
    ] {
        assert_eq!(owner_check(&unsigned), None);
    }
}

/// A plan section saying how the change loosens a gate.
const LOOSENING: &str = "\n## Gate changes\n\nThe build gate warns where it refused.\n";

/// The owner's answer approving the earlier revision, which gave
/// `earlier_answers` and `earlier_text`, and a current revision giving
/// `answers` and `text`.
fn approved_before(
    earlier_answers: &Value,
    earlier_text: &str,
    answers: &Value,
    text: &str,
) -> Given {
    let records = owners_answer(EARLIER);
    let every: Vec<&str> = records.iter().map(|(path, _)| *path).collect();
    let revisions = vec![
        revision(
            EARLIER,
            &record(EARLIER, earlier_answers, &json!({}), &["/q/1", "/a/1"]),
            Some(earlier_text),
        ),
        revision(
            CURRENT,
            &record(CURRENT, answers, &json!({}), &every),
            Some(text),
        ),
    ];
    (approving("plan").with(json!({"route": "owner"})))
        .answers(answers.clone())
        .plan(Some(text))
        .records(records)
        .revisions(Ok(revisions))
}

/// The status and detail of the check `id`.
fn check_of(given: &Given, id: &str) -> (Status, String) {
    let check = (gate(&given.observed()).into_iter())
        .find(|each| each.check == id)
        .unwrap_or_else(|| panic!("no check {id}"));
    (check.status, check.detail)
}

/// `answers` with `gates` set to `gates`.
fn with_gates(gates: &str) -> Value {
    let mut answers = stores();
    answers["gates"] = json!(gates);
    answers
}

/// The owner's approval of a revision that changed no gate does not count
/// for a later revision that loosens one, so neither owner-approval nor
/// loosening-decision passes until the owner approves the loosening.
#[test]
fn an_approval_of_a_revision_that_loosened_no_gate_lapses_when_a_later_revision_loosens_one() {
    let loosening = format!("{PLAN}{LOOSENING}");
    let later = approved_before(&stores(), PLAN, &with_gates("loosens"), &loosening);
    for id in ["owner-approval", "loosening-decision"] {
        let (status, detail) = check_of(&later, id);
        assert_eq!(status, Status::Missing, "{id}: {detail}");
        assert!(
            detail.contains("its Gate changes section"),
            "{id}: {detail}"
        );
        assert!(detail.contains("its `gates` answer"), "{id}: {detail}");
    }
    // The twin: the owner approved the revision that loosens the gate, and
    // the current plan changes only its Problem section since.
    let problem = loosening.replace("Suites hang.", "Suites hang for hours.");
    let approved = approved_before(
        &with_gates("loosens"),
        &loosening,
        &with_gates("loosens"),
        &problem,
    );
    for id in ["owner-approval", "loosening-decision"] {
        let (status, detail) = check_of(&approved, id);
        assert_eq!(status, Status::Pass, "{id}: {detail}");
    }
}

/// An approval of a loosening covers the Gate changes section's text, so a
/// rewrite of that section lapses it, as a rewrite of the Outcome does.
#[test]
fn a_rewritten_gate_changes_section_lapses_the_approval_of_the_loosening() {
    let loosening = format!("{PLAN}{LOOSENING}");
    let wider = loosening.replace("warns where it refused.", "skips the review check.");
    let rewritten = approved_before(
        &with_gates("loosens"),
        &loosening,
        &with_gates("loosens"),
        &wider,
    );
    let (status, detail) = check_of(&rewritten, "loosening-decision");
    assert_eq!(status, Status::Missing, "{detail}");
    assert!(
        detail.contains("changes its Gate changes section;"),
        "{detail}"
    );
}

/// Leaving `gates` out answers none, so a revision that gives none where
/// the approved one left it out keeps the approval; one that gives
/// tightens lapses it.
#[test]
fn a_gates_answer_of_none_where_the_approved_revision_gave_none_keeps_the_approval() {
    let none = approved_before(&stores(), PLAN, &with_gates("none"), PLAN);
    let (status, detail) = check_of(&none, "owner-approval");
    assert_eq!(status, Status::Pass, "{detail}");
    let tightens = approved_before(&stores(), PLAN, &with_gates("tightens"), PLAN);
    let (status, detail) = check_of(&tightens, "owner-approval");
    assert_eq!(status, Status::Missing, "{detail}");
    assert!(detail.contains("changes its `gates` answer;"), "{detail}");
}

/// `given` moved to the later phase `phase`.
fn in_phase(mut given: Given, phase: &'static str) -> Given {
    given.phase = phase;
    given
}

/// Review r2's first finding: `changes plan` keeps the change's phase, so
/// a revision written in build or review that turns `gates` to loosens, or
/// rewrites the Gate changes section, lapses the owner's earlier approval
/// there too, and the carried owner-approval and loosening-decision checks
/// stop the change. A revision in build or review that changes only a
/// routine section keeps the approval, and neither check is listed.
#[test]
fn a_later_phase_waits_on_the_owner_when_a_revision_loosens_a_gate_or_rewrites_its_gate_changes() {
    let loosening = format!("{PLAN}{LOOSENING}");
    let wider = loosening.replace("warns where it refused.", "skips the review check.");
    let problem = loosening.replace("Suites hang.", "Suites hang for hours.");
    for phase in ["build", "review"] {
        let turned = in_phase(
            approved_before(&stores(), PLAN, &with_gates("loosens"), &loosening),
            phase,
        );
        for id in ["owner-approval", "loosening-decision"] {
            let (status, detail) = check_of(&turned, id);
            assert_eq!(status, Status::Missing, "{phase} {id}: {detail}");
            assert!(
                detail.contains("its `gates` answer"),
                "{phase} {id}: {detail}"
            );
            assert!(
                detail.contains("its Gate changes section"),
                "{phase} {id}: {detail}"
            );
        }
        let rewritten = in_phase(
            approved_before(
                &with_gates("loosens"),
                &loosening,
                &with_gates("loosens"),
                &wider,
            ),
            phase,
        );
        for id in ["owner-approval", "loosening-decision"] {
            let (status, detail) = check_of(&rewritten, id);
            assert_eq!(status, Status::Missing, "{phase} {id}: {detail}");
            assert!(
                detail.contains("changes its Gate changes section;"),
                "{phase} {id}: {detail}"
            );
        }
        // The twin: the current revision changes only its Problem section
        // since the approved one, which loosened the same gate.
        let routine = in_phase(
            approved_before(
                &with_gates("loosens"),
                &loosening,
                &with_gates("loosens"),
                &problem,
            ),
            phase,
        );
        let statuses = routine.statuses();
        for id in ["owner-approval", "loosening-decision"] {
            assert!(!statuses.contains_key(id), "{phase} {id}: {statuses:?}");
        }
    }
}

/// A gates answer of tightens given in build after an approval of none
/// lapses the approval there too, since the owner approves every gate
/// change; an Outcome rewrite after plan still does not stop the change.
#[test]
fn a_later_phase_waits_on_the_owner_when_a_revision_turns_gates_to_tightens() {
    let tightens = in_phase(
        approved_before(&stores(), PLAN, &with_gates("tightens"), PLAN),
        "build",
    );
    let (status, detail) = check_of(&tightens, "owner-approval");
    assert_eq!(status, Status::Missing, "{detail}");
    assert!(detail.contains("changes its `gates` answer;"), "{detail}");
    let outcome = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let rewritten = in_phase(
        approved_before(&stores(), PLAN, &stores(), &outcome),
        "build",
    );
    assert!(
        !rewritten.statuses().contains_key("owner-approval"),
        "{:?}",
        rewritten.statuses()
    );
}

/// The shipped small flow, which has no owner check.
const SMALL: &str = include_str!("../../flow/flows-md/small.json");

/// The status and detail of the `signed-approval` check in `observed`'s
/// gate, none when the gate holds none.
fn signed_approval(observed: &crate::gates::Observed) -> Option<(Status, String)> {
    (gate(observed).into_iter())
        .find(|each| each.check == "signed-approval")
        .map(|each| (each.status, each.detail))
}

/// `given` observed on the shipped small flow.
fn on_small(given: &Given) -> crate::gates::Observed {
    let mut observed = given.observed();
    observed.flow = Some(serde_json::from_str(SMALL).unwrap());
    observed
}

/// Reviewer B5's high: a change on a flow with no owner check, such as the
/// shipped small flow, a reflow to it, or a stored flow version without
/// owner-approval, merged with no owner approval at all while a board was
/// listed. In a sending effect that reads on, the gate holds a
/// `signed-approval` check whatever its flow declares, missing while no
/// signed approval of the current plan exists. The twins: with the owner's
/// Touch ID approval of the current revision, or a round covering his
/// answer, it passes; outside a sending effect, or in one with no board
/// listed, the gate holds no such check.
#[test]
fn in_a_sending_effect_with_boards_listed_a_change_on_a_flow_without_an_owner_check_needs_a_signed_approval()
 {
    let merging = || reading(true, Some("github merge"));
    for observed in [
        on_small(&landing(true).reading(merging())),
        landing(true).reading(merging()).observed(),
    ] {
        let (status, detail) = signed_approval(&observed).expect("the signed-approval check");
        assert_eq!(status, Status::Missing, "{detail}");
        assert!(
            detail.starts_with("no plans/decision/v1 whose refs name"),
            "{detail}"
        );
    }
    let mut touched = on_small(&landing(true).reading(merging()));
    touched.approval = Approval::Signed {
        revision: CURRENT.to_owned(),
    };
    assert_eq!(
        signed_approval(&touched).map(|(status, _)| status),
        Some(Status::Pass)
    );
    let covered = on_small(&landing(false).reading(merging()));
    assert_eq!(
        signed_approval(&covered).map(|(status, _)| status),
        Some(Status::Pass)
    );
    for outside in [
        on_small(&landing(true)),
        on_small(&landing(true).reading(reading(true, None))),
        on_small(&landing(true).reading(reading(false, Some("github merge")))),
    ] {
        assert_eq!(signed_approval(&outside), None);
    }
}

/// A signed approval of an earlier revision counts only while the plan
/// phase's lapse rules keep it: a later revision that rewrites the Outcome
/// lapses it, and one that only adds a test section keeps it.
#[test]
fn a_signed_approval_of_a_revision_whose_outcome_changed_since_is_refused_and_one_with_only_tests_added_passes()
 {
    let merging = || reading(true, Some("github merge"));
    let outcome = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let tests = format!("{PLAN}\n## What the tests prove\n\nThat suites stop.\n");
    let earlier = |text: &str| {
        let mut given = approved_before(&stores(), PLAN, &stores(), text).reading(merging());
        given.phase = "land";
        on_small(&given)
    };
    let (status, detail) = signed_approval(&earlier(&outcome)).unwrap();
    assert_eq!(status, Status::Missing, "{detail}");
    assert!(detail.contains("changes its Outcome section"), "{detail}");
    let (status, detail) = signed_approval(&earlier(&tests)).unwrap();
    assert_eq!(status, Status::Pass, "{detail}");
}
