//! Owner checks read what an answer or a decision means only from typed
//! fields: an option's `approves`, `clears` and `refs`, and a decision's
//! `decides`. Text that names a path or an element approves, signs off and
//! clears nothing, so the spellings the security reviews probed (a revision
//! path with a suffix, a path holding a space, an element that is a common
//! word or named after the line's cut) mean nothing. Each covered record
//! counts only while its round's bound names the record its field names.
//! Each refusal has an admitted twin (tests 11 and 12 of the plan).

use serde_json::{Value, json};

use super::{Given, HEAD, MOCKUP, NEIGHBOURS, PATH, PERSON, Records, approving, given, planned};

/// A question of `version` (`v1` or `v2`) blocking the change, whose
/// `approve` option says `text` and carries `typed`, and its answer, which
/// chose `approve`.
fn asked(version: &str, text: &str, typed: &Value) -> Records {
    let mut option = json!({"id": "approve", "text": text});
    for (key, value) in typed.as_object().unwrap() {
        option[key] = value.clone();
    }
    let options = json!([option, {"id": "revise", "text": "Revise the plan, then ask again."}]);
    let question = json!({"question": "Approve?", "options": options, "blocks": PATH});
    let answer =
        json!({"question": "/q/1", "choice": "approve", "words": "Yes.", "by": {"person": PERSON}});
    let (question_type, answer_type) = if version == "v2" {
        ("plans/question/v2", "plans/answer/v2")
    } else {
        ("plans/question/v1", "plans/answer/v1")
    };
    vec![
        ("/q/1", (question_type, question)),
        ("/a/1", (answer_type, answer)),
    ]
}

/// The owner-approval check of a change at plan with `records`.
fn approval(change: Given) -> (&'static str, String) {
    change
        .with(json!({"route": "owner"}))
        .check("owner-approval")
}

/// Test 11, sec-j's high finding: an option whose text names the plan
/// revision with a suffix, `?v=1` or `.v1`, approved the revision while the
/// round bound nothing of it. Now no text approves: the plain spelling in
/// a v1 option approves nothing either, and only a v2 option whose
/// `approves` names the revision, which the covering round binds, does.
#[test]
fn an_option_whose_text_names_the_revision_approves_nothing_and_its_approves_field_does() {
    for text in [
        "Approve /changes/t as planned in /changes/t/plans/1?v=1.",
        "Approve /changes/t as planned in /changes/t/plans/1.v1.",
        "Approve /changes/t as planned in /changes/t/plans/1.",
    ] {
        for version in ["v1", "v2"] {
            let change = approving("plan").records(asked(version, text, &json!({})));
            assert_eq!(approval(change).0, "missing", "{version}: {text}");
        }
    }
    let typed = json!({"approves": "/changes/t/plans/1"});
    let text = "Approve the plan.";
    let change = approving("plan").records(asked("v2", text, &typed));
    assert_eq!(approval(change), ("pass", String::new()));
    // The same option in a v1 question carries no typed field Board reads.
    let change = approving("plan").records(asked("v1", text, &typed));
    assert_eq!(approval(change).0, "missing");
}

/// An `approves` that names a revision with a suffix, or a revision of
/// another change, approves nothing; the exact revision does.
#[test]
fn an_approves_that_is_not_exactly_a_revision_of_this_changes_plan_approves_nothing() {
    for approves in [
        "/changes/t/plans/1?v=1",
        "/changes/t/plans/1.v1",
        "/changes/t/plans/1/x",
        "/changes/other/plans/1",
        "/changes/t",
    ] {
        let typed = json!({"approves": approves});
        let change = approving("plan").records(asked("v2", "Approve.", &typed));
        assert_eq!(approval(change).0, "missing", "{approves}");
    }
    let typed = json!({"approves": "/changes/t/plans/1"});
    let change = approving("plan").records(asked("v2", "Approve.", &typed));
    assert_eq!(approval(change).0, "pass");
}

/// `revision::approved` also needs the covering round's bound to name the
/// revision `approves` names, so a round that bound something else, as a
/// round over an answer in another board does, approves nothing.
#[test]
fn a_covered_approval_whose_round_did_not_bind_the_revision_approves_nothing() {
    let typed = json!({"approves": "/changes/t/plans/1"});
    let records = asked("v2", "Approve.", &typed);
    let unbound = approving("plan")
        .records(records.clone())
        .bound(vec![("/a/1", vec!["/changes/t/plans/2"])]);
    assert_eq!(approval(unbound).0, "missing");
    let bound = approving("plan")
        .records(records)
        .bound(vec![("/a/1", vec!["/changes/t/plans/1"])]);
    assert_eq!(approval(bound).0, "pass");
}

/// Test 12: a covered decision with no `decides` approves nothing, though
/// its refs and words name the revision; one whose `decides` names it does.
#[test]
fn a_decision_approves_only_the_revision_its_decides_names() {
    let decision = |fields: Value| {
        let mut body = json!({
            "decision": "Approve /changes/t/plans/1.",
            "refs": ["/changes/t", "/changes/t/plans/1"],
            "by": {"person": PERSON},
        });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        vec![("/d/1", ("plans/decision/v1", body))]
    };
    let undecided = approving("plan").records(decision(json!({})));
    assert_eq!(approval(undecided).0, "missing");
    let suffixed = approving("plan").records(decision(json!({"decides": "/changes/t/plans/1.v1"})));
    assert_eq!(approval(suffixed).0, "missing");
    let decided = approving("plan").records(decision(json!({"decides": "/changes/t/plans/1"})));
    assert_eq!(approval(decided).0, "pass");
}

/// A change at plan whose plan stores data, with its understanding check at
/// `path` attached and `records`.
fn storing(path: &'static str, records: Records) -> Given {
    let mut all = vec![(path, super::understanding(&json!({})))];
    all.extend(records);
    let plan = planned("No UI change: it is headless.", "One record per call.");
    (given("plan").answers(json!({"ux": "none", "data": "stored", "lifecycle": "none"})))
        .plan(Some(&plan))
        .records(all)
        .with(json!({"route": "owner"}))
}

/// Test 11, the sec-i and sec-j mediums on whitespace: an option whose text
/// names an understanding check held at a path with a space signed it off,
/// though the round bound none of it. Now text signs off nothing, and a v2
/// option whose `refs` names that path does, as a whole path.
#[test]
fn an_understanding_check_at_a_path_with_a_space_is_signed_off_only_through_refs() {
    let path = "/changes/t/understanding/data sheet";
    let text = format!("Approve {PATH} as planned in {PATH}/plans/1, with the data in {path}");
    let approves = json!({"approves": "/changes/t/plans/1"});
    for version in ["v1", "v2"] {
        let change = storing(path, asked(version, &text, &approves));
        assert_eq!(change.check("data-signed").0, "missing", "{version}");
    }
    let typed = json!({"approves": "/changes/t/plans/1", "refs": [path]});
    let change = storing(path, asked("v2", "Approve.", &typed));
    assert_eq!(change.check("data-signed").0, "pass");
    let unbound = storing(path, asked("v2", "Approve.", &typed))
        .bound(vec![("/a/1", vec!["/changes/t/plans/1"])]);
    assert_eq!(unbound.check("data-signed").0, "missing");
}

/// A data sign-off decision counts only through `decides`: one whose refs
/// name the understanding check signs off nothing.
#[test]
fn a_data_decision_signs_off_only_the_record_its_decides_names() {
    let decision = |fields: Value| {
        let mut body = json!({"decision": "Signed off.", "by": {"person": PERSON}});
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        vec![("/d/data", ("plans/decision/v1", body))]
    };
    let refs = storing(
        super::UNDERSTOOD,
        decision(json!({"refs": [super::UNDERSTOOD]})),
    );
    assert_eq!(refs.check("data-signed").0, "missing");
    let decides = storing(
        super::UNDERSTOOD,
        decision(json!({"decides": super::UNDERSTOOD})),
    );
    assert_eq!(decides.check("data-signed").0, "pass");
}

const VERSION: &str = "1793473476-1c42";
const CONFORMANCE: &str = "/changes/t/conformance/1";

/// A change at review whose plan names [`MOCKUP`] at [`VERSION`], with a
/// conformance record at the head listing `differences` and `records`.
fn reviewing(differences: &Value, records: Records) -> Given {
    let plan = planned(
        &format!("### Mockups\n\n- The list view: {MOCKUP}, version {VERSION}\n\n{NEIGHBOURS}"),
        "None.",
    );
    let conformance = json!({
        "mockup": MOCKUP, "version": VERSION, "head": HEAD, "at": "2026-11-30T10:00:00Z",
        "page": "http://localhost:3000/flows", "verdict": "differs", "differences": differences,
    });
    let mut all = vec![(CONFORMANCE, ("changes/conformance/v1", conformance))];
    all.extend(records);
    (given("review").answers(json!({"ux": "mockups", "data": "none", "lifecycle": "none"})))
        .plan(Some(&plan))
        .with(json!({"head": HEAD}))
        .records(all)
}

/// A difference with `element` that names the builder's question `/q/1`,
/// with `fields` over it.
fn difference(element: &str, fields: &Value) -> Value {
    let mut body =
        json!({"element": element, "kind": "missing", "expected": "x", "question": "/q/1"});
    for (key, value) in fields.as_object().unwrap() {
        body[key] = value.clone();
    }
    body
}

/// The builder's question of `version`, asked in `question` words, whose
/// `accept` option says "Accept the graph as built." and carries `typed`,
/// and the owner's answer choosing it.
fn accepting(version: &str, question: &str, typed: &Value) -> Records {
    let mut records = asked(version, "Accept the graph as built.", typed);
    records[0].1.1["question"] = json!(question);
    records[0].1.1["options"][0]["id"] = json!("accept");
    records[1].1.1["choice"] = json!("accept");
    records
}

/// Test 11, sec-j's and sec-i's mediums on element naming: an accept
/// answer cleared every difference whose element is a word of its text,
/// such as `the`, `built` or `as`, or that its question named after the
/// line's 160-character cut. Now neither clears; a v2 option whose
/// `clears` names the difference by its conformance record and id does.
#[test]
fn an_acceptance_clears_only_the_differences_its_clears_field_names_by_id() {
    let tail = format!("Skip the graph? {} Also: login-form.", "x".repeat(300));
    let differences = json!([
        difference("graph", &json!({"id": "graph"})),
        difference("the", &json!({"id": "the"})),
        difference("built", &json!({"id": "built"})),
        difference("login-form", &json!({"id": "login-form"})),
    ]);
    for version in ["v1", "v2"] {
        let change = reviewing(&differences, accepting(version, &tail, &json!({})));
        assert_eq!(change.check("design-conformance").0, "missing", "{version}");
    }
    let one = |id: &str| json!({"conformance": CONFORMANCE, "difference": id});
    let graph = json!({"clears": [one("graph")]});
    let change = reviewing(&differences, accepting("v2", &tail, &graph));
    let (status, detail) = change.check("design-conformance");
    assert_eq!(status, "missing");
    assert!(!detail.contains("graph is missing"), "{detail}");
    for element in [
        "the is missing",
        "built is missing",
        "login-form is missing",
    ] {
        assert!(detail.contains(element), "{element}: {detail}");
    }
    let all = json!({"clears": [one("graph"), one("the"), one("built"), one("login-form")]});
    let change = reviewing(&differences, accepting("v2", &tail, &all));
    assert_eq!(change.check("design-conformance").0, "pass");
}

/// A difference with no `id` cannot be cleared, and a `clears` that names
/// the id in another conformance record clears nothing; the twin naming
/// this record and id clears it.
#[test]
fn a_difference_without_an_id_or_named_in_another_record_stays_blocking() {
    let clears = |conformance: &str| json!({"clears": [{"conformance": conformance, "difference": "graph"}]});
    let unnamed = json!([difference("graph", &json!({}))]);
    let change = reviewing(
        &unnamed,
        accepting("v2", "Skip the graph?", &clears(CONFORMANCE)),
    );
    assert_eq!(change.check("design-conformance").0, "missing");
    let named = json!([difference("graph", &json!({"id": "graph"}))]);
    let other = "/changes/t/conformance/0";
    let change = reviewing(&named, accepting("v2", "Skip the graph?", &clears(other)));
    assert_eq!(change.check("design-conformance").0, "missing");
    let change = reviewing(
        &named,
        accepting("v2", "Skip the graph?", &clears(CONFORMANCE)),
    );
    assert_eq!(change.check("design-conformance").0, "pass");
    let unbound = reviewing(
        &named,
        accepting("v2", "Skip the graph?", &clears(CONFORMANCE)),
    )
    .bound(vec![("/a/1", Vec::new())]);
    assert_eq!(unbound.check("design-conformance").0, "missing");
}

/// A mockup is agreed only through a mockup version an option's `refs`
/// names, or a decision's `decides` names, and the version is the one in
/// that path: an option whose text names the mockup and a version agrees
/// nothing.
#[test]
fn a_mockup_is_agreed_only_through_a_version_record_a_typed_field_names() {
    let plan = planned(
        &format!("### Mockups\n\n- The list view: {MOCKUP}, version v2\n\n{NEIGHBOURS}"),
        "None.",
    );
    let at_plan = |records: Records| {
        (given("plan").answers(json!({"ux": "mockups", "data": "none", "lifecycle": "none"})))
            .plan(Some(&plan))
            .with(json!({"route": "owner"}))
            .records(records)
            .check("mockups")
            .0
    };
    let text = format!("Agree {MOCKUP} version v2.");
    assert_eq!(at_plan(asked("v2", &text, &json!({}))), "missing");
    let refs = |version: &str| json!({"refs": [format!("/artifacts/m1/versions/{version}")]});
    assert_eq!(at_plan(asked("v2", "Agree.", &refs("v1"))), "missing");
    assert_eq!(at_plan(asked("v2", "Agree.", &refs("v2"))), "pass");
    let decision = |decides: &str| {
        let body = json!({"decision": "Agreed.", "decides": decides, "urls": [MOCKUP], "by": {"person": PERSON}});
        vec![("/d/ux", ("plans/decision/v1", body))]
    };
    assert_eq!(at_plan(decision("/artifacts/m9/versions/v2")), "missing");
    assert_eq!(at_plan(decision("/artifacts/m1/versions/v2")), "pass");
}
