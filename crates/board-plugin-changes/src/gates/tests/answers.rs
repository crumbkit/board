//! The shipped development flow's checks that read the plan's typed
//! answers: each applies when the answer equals the one it names, whatever
//! the plan's prose says.

use serde_json::json;

use super::{
    Given, HEAD, LIFECYCLE_RULE, MOCKUP, NEIGHBOURS, PLAN, RUN, UNDERSTOOD, both, gate, given,
    mockups_list, planned_ux, rechecked, run, signed, understanding,
};
use crate::flow::Actor;

fn owned(phase: &'static str, answers: serde_json::Value) -> Given {
    (given(phase).answers(answers)).with(json!({"route": "owner", "head": HEAD}))
}

#[test]
fn the_mockups_and_data_checks_apply_by_the_typed_answers_whatever_the_prose_says() {
    let none = owned(
        "plan",
        json!({"ux": "none", "data": "none", "lifecycle": "none"}),
    );
    let checks = none.statuses();
    assert!(!checks.contains_key("mockups") && !checks.contains_key("data-signed"));
    // The same text, which says No UI change and None, with the other answers.
    let both = owned(
        "plan",
        json!({"ux": "mockups", "data": "stored", "lifecycle": "none"}),
    );
    let checks = both.statuses();
    assert_eq!(checks["mockups"], "missing");
    assert_eq!(checks["data-signed"], "missing");
    // Prose that would have asked for both under the old flow asks for neither.
    let prose = super::planned("A new list view.", "A new table.");
    let checks = none.plan(Some(&prose)).statuses();
    assert!(!checks.contains_key("mockups") && !checks.contains_key("data-signed"));
}

#[test]
fn a_plan_that_answers_mockups_lists_them_even_under_no_ui_change_and_passes_once_agreed() {
    let answers = json!({"ux": "mockups", "data": "none", "lifecycle": "none"});
    let unlisted = owned("plan", answers.clone());
    assert_eq!(
        unlisted.check("mockups").1,
        "the plan answers `ux` mockups and its UX section lists none under a ### Mockups heading"
    );
    let listed = planned_ux(&format!("{}\n{NEIGHBOURS}", mockups_list()));
    let agreed = owned("plan", answers).plan(Some(&listed)).records(both());
    assert_eq!(agreed.statuses()["mockups"], "pass");
    assert!(listed.contains(MOCKUP));
}

#[test]
fn stored_data_needs_the_sign_off_at_plan_and_two_rechecks_at_land() {
    let answers = json!({"ux": "none", "data": "stored", "lifecycle": "none"});
    let signed_off = vec![
        (UNDERSTOOD, understanding(&json!({}))),
        ("/d/s", signed(&[UNDERSTOOD])),
    ];
    assert_eq!(
        owned("plan", answers.clone()).statuses()["data-signed"],
        "missing"
    );
    let plan = owned("plan", answers.clone()).records(signed_off);
    assert_eq!(plan.statuses()["data-signed"], "pass");
    let built = |rechecks: &[bool]| {
        owned("land", answers.clone()).records(vec![
            (RUN, run(&json!({}))),
            (
                UNDERSTOOD,
                understanding(&json!({"rechecks": rechecked(rechecks)})),
            ),
            ("/d/s", signed(&[UNDERSTOOD])),
        ])
    };
    assert_eq!(built(&[true]).statuses()["rechecks"], "missing");
    assert_eq!(built(&[true, true]).statuses()["rechecks"], "pass");
    let none = owned(
        "land",
        json!({"ux": "none", "data": "none", "lifecycle": "none"}),
    );
    assert!(!none.statuses().contains_key("rechecks"));
    assert!(!owned("build", answers).statuses().contains_key("rechecks"));
}

fn lifecycle(phase: &'static str, answer: &str) -> Given {
    let mut change = owned(
        phase,
        json!({"ux": "none", "data": "none", "lifecycle": answer}),
    );
    change.on_planned = vec![LIFECYCLE_RULE];
    change.held = vec![LIFECYCLE_RULE];
    change
}

#[test]
fn a_lifecycle_of_none_is_checked_against_the_planned_paths_and_a_record_must_exist() {
    let none = lifecycle("plan", "none");
    assert_eq!(
        none.check("lifecycle-declared"),
        (
            "missing",
            "the plan's paths reach /rules/x/lifecycle-paths".to_owned()
        )
    );
    assert!(!none.statuses().contains_key("lifecycle-record"));
    let remedy = none.remedy("lifecycle-declared");
    assert!(remedy.contains("answer `lifecycle` record"), "{remedy}");
    let mut record = lifecycle("plan", "record");
    assert!(!record.statuses().contains_key("lifecycle-declared"));
    assert_eq!(
        record.check("lifecycle-record"),
        ("missing", "nothing is at /changes/t/lifecycle".to_owned())
    );
    let remedy = record.remedy("lifecycle-record");
    assert!(remedy.contains("answer `lifecycle` none"), "{remedy}");
    record.existing = vec![("/changes/t/lifecycle", true)];
    assert_eq!(record.check("lifecycle-record"), ("pass", String::new()));
}

#[test]
fn the_review_and_land_gates_read_the_controlled_paths_of_each_answer_of_none() {
    let all = owned(
        "review",
        json!({"ux": "none", "data": "none", "lifecycle": "none"}),
    );
    let checks = all.statuses();
    for id in ["ui-paths", "data-paths", "lifecycle-none-paths"] {
        assert!(checks.contains_key(id), "{id}: {checks:?}");
    }
    let other = owned(
        "review",
        json!({"ux": "mockups", "data": "stored", "lifecycle": "record"}),
    );
    let checks = other.statuses();
    for id in ["ui-paths", "data-paths", "lifecycle-none-paths"] {
        assert!(!checks.contains_key(id), "{id}: {checks:?}");
    }
    let mut edited = lifecycle("land", "none");
    edited.records_held = vec!["/changes/t/lifecycle"];
    edited.controlled = vec![(LIFECYCLE_RULE, vec!["/repos/x/src/sync.rs"])];
    assert_eq!(edited.statuses()["lifecycle-none-paths-at-land"], "missing");
    let mut record = lifecycle("land", "record");
    record.records_held = vec!["/changes/t/lifecycle"];
    record.controlled = vec![(LIFECYCLE_RULE, vec!["/repos/x/src/sync.rs"])];
    assert!(!(record.statuses()).contains_key("lifecycle-none-paths-at-land"));
}

/// A plan written before plans gave typed answers, on a change that follows
/// the shipped flow: the check is missing, and it is the agent's to clear
/// by writing the plan again, whatever the check's own actor and code.
#[test]
fn a_check_that_reads_an_answer_the_plan_leaves_out_is_missing_and_says_to_write_the_plan_again() {
    let untyped = owned("plan", json!({"ux": "none", "lifecycle": "none"}));
    let (status, detail) = untyped.check("data-signed");
    assert_eq!(status, "missing");
    assert_eq!(
        detail,
        "the plan gives no typed answer for data (none or stored), which this check reads"
    );
    assert_eq!(untyped.code("data-signed"), "changes::plan::no_answers");
    assert_eq!(
        untyped.remedy("data-signed"),
        "Write the plan again with `board changes plan --path /changes/t` and `answers` on \
         stdin: `ux` is none or mockups, `data` is none or stored, and `lifecycle` is none or \
         record."
    );
    let found = gate(&untyped.observed());
    let check = found.iter().find(|each| each.check == "data-signed");
    assert_eq!(check.unwrap().actor, Actor::Agent);
    // The twin that gives the answer leaves the check out.
    let typed = owned(
        "plan",
        json!({"ux": "none", "data": "none", "lifecycle": "none"}),
    );
    assert!(!typed.statuses().contains_key("data-signed"));
}

/// A change started before plans gave typed answers keeps the flow version
/// it stored, whose checks read the prose, and its plan gives no answers.
#[test]
fn a_change_on_the_stored_prose_flow_passes_and_fails_by_its_prose_with_no_answers() {
    let in_flight = |plan: &str| {
        (given("plan").prose().plan(Some(plan)))
            .with(json!({"route": "owner"}))
            .statuses()
    };
    let checks = in_flight(PLAN);
    assert!(!checks.contains_key("mockups") && !checks.contains_key("data-signed"));
    assert_eq!(checks["plan-sections"], "pass");
    let checks = in_flight(&super::planned("A new list view.", "A new table."));
    assert_eq!(checks["mockups"], "missing");
    assert_eq!(checks["data-signed"], "missing");
    let review = given("review").prose().statuses();
    for id in ["ui-paths", "data-paths", "lifecycle-none-paths"] {
        assert_eq!(review[id], "pass", "{id}");
    }
}

/// Decision 1308Z: a plan that answers `ux` none and `data` none needs no
/// owner approval, and `next` lists the check it leaves out.
#[test]
fn owner_approval_is_left_out_for_none_and_none_and_applies_to_every_other_pair() {
    let none = owned(
        "plan",
        json!({"ux": "none", "data": "none", "lifecycle": "record"}),
    );
    assert!(!none.statuses().contains_key("owner-approval"));
    let observed = none.observed();
    let skipped = crate::gates::not_required(&observed, observed.checks());
    assert!(
        skipped.contains(&"owner-approval".to_owned()),
        "{skipped:?}"
    );
    for (ux, data) in [
        ("mockups", "none"),
        ("none", "stored"),
        ("mockups", "stored"),
    ] {
        let other = owned("plan", json!({"ux": ux, "data": data, "lifecycle": "none"}));
        assert_eq!(other.statuses()["owner-approval"], "missing", "{ux} {data}");
        let observed = other.observed();
        let skipped = crate::gates::not_required(&observed, observed.checks());
        assert!(
            !skipped.contains(&"owner-approval".to_owned()),
            "{skipped:?}"
        );
    }
}

/// A plan that leaves out `ux` or `data` keeps owner-approval, which the
/// agent clears by giving the answers; its twin that gives both is left
/// out.
#[test]
fn owner_approval_without_the_answers_it_reads_is_refused_with_no_answers() {
    for given in [
        json!({"data": "none", "lifecycle": "none"}),
        json!({"ux": "none", "lifecycle": "none"}),
        json!({"lifecycle": "none"}),
    ] {
        let untyped = owned("plan", given.clone());
        assert_eq!(untyped.statuses()["owner-approval"], "missing", "{given}");
        assert_eq!(
            untyped.code("owner-approval"),
            "changes::plan::no_answers",
            "{given}"
        );
    }
    let typed = owned(
        "plan",
        json!({"ux": "none", "data": "none", "lifecycle": "none"}),
    );
    assert!(!typed.statuses().contains_key("owner-approval"));
}

const GATE_RULE: &str = "/rules/x/gate-paths";

const GATE_CHANGES: &str = "\n## Gate changes\n\nThe build gate warns where it refused.\n";

/// A change in `phase` whose plan gives `gates`, or leaves it out, and
/// whose planned paths reach the gate-paths rule.
fn gated(phase: &'static str, gates: Option<&str>) -> Given {
    let mut answers = json!({"ux": "none", "data": "none", "lifecycle": "none"});
    if let Some(gates) = gates {
        answers["gates"] = json!(gates);
    }
    let mut change = owned(phase, answers);
    change.on_planned = vec![GATE_RULE];
    change.held = vec![GATE_RULE];
    change
}

#[test]
fn gates_declared_misses_none_or_no_answer_when_the_planned_paths_reach_gate_code() {
    let reached = ("missing", format!("the plan's paths reach {GATE_RULE}"));
    for gates in [Some("none"), None] {
        let change = gated("plan", gates);
        assert_eq!(change.check("gates-declared"), reached, "{gates:?}");
        assert_ne!(change.code("gates-declared"), "changes::plan::no_answers");
        let remedy = change.remedy("gates-declared");
        assert!(remedy.contains("answer `gates`"), "{remedy}");
    }
    // The twins: paths that reach no gate code, and a plan that says it
    // changes a gate.
    let elsewhere = owned(
        "plan",
        json!({"ux": "none", "data": "none", "lifecycle": "none"}),
    );
    assert_eq!(elsewhere.check("gates-declared").0, "pass");
    for gates in ["tightens", "loosens"] {
        let checks = gated("plan", Some(gates)).statuses();
        assert!(!checks.contains_key("gates-declared"), "{gates}");
    }
}

#[test]
fn a_plan_that_changes_a_gate_needs_a_gate_changes_section_and_one_that_changes_none_does_not() {
    for gates in ["tightens", "loosens"] {
        let unsaid = gated("plan", Some(gates));
        let (status, detail) = unsaid.check("gate-sections");
        assert_eq!(status, "missing", "{gates}");
        assert!(detail.contains("Gate changes"), "{detail}");
        let said = gated("plan", Some(gates)).plan(Some(&format!("{PLAN}{GATE_CHANGES}")));
        assert_eq!(said.check("gate-sections").0, "pass", "{gates}");
    }
    for gates in [Some("none"), None] {
        let checks = gated("plan", gates).statuses();
        assert!(!checks.contains_key("gate-sections"), "{gates:?}");
    }
}

/// An owner's decision that decides the plan's revision and names the
/// change, with `fields` over it.
fn decided(fields: &serde_json::Value) -> super::Records {
    let body = json!({"refs": [super::PATH], "decides": "/changes/t/plans/1"});
    vec![("/d/loosen", ("plans/decision/v1", super::by(body, fields)))]
}

#[test]
fn a_loosening_needs_the_owners_decision_or_answer_and_an_agents_decision_does_not_count() {
    let loosens = || gated("plan", Some("loosens")).plan(Some(&format!("{PLAN}{GATE_CHANGES}")));
    let (status, _) = loosens().check("loosening-decision");
    assert_eq!(status, "missing");
    let found = gate(&loosens().observed());
    let check = found.iter().find(|each| each.check == "loosening-decision");
    assert_eq!(check.unwrap().actor, Actor::Owner);
    let [got, wanted] = super::judged(|fields| {
        loosens().records(decided(fields)).statuses()["loosening-decision"] == "pass"
    });
    assert_eq!(got, wanted);
    let [got, wanted] = super::answered(|fields| {
        let answered = super::answer(super::PATH, "approve", fields);
        loosens().records(answered).statuses()["loosening-decision"] == "pass"
    });
    assert_eq!(got, wanted);
    // A decision about another change does not count.
    let owners = json!({"by": {"person": super::PERSON}});
    let mut other = decided(&owners);
    other[0].1.1["refs"] = json!(["/changes/other"]);
    assert_eq!(
        loosens().records(other).statuses()["loosening-decision"],
        "missing"
    );
    // A tightening, no gate change and no answer need no decision.
    for gates in [Some("tightens"), Some("none"), None] {
        let checks = gated("plan", gates).statuses();
        assert!(!checks.contains_key("loosening-decision"), "{gates:?}");
    }
}

#[test]
fn the_review_and_land_gates_miss_a_diff_that_reaches_gate_code_while_the_plan_says_none() {
    for (phase, id) in [("review", "gate-paths"), ("land", "gate-paths-at-land")] {
        for gates in [Some("none"), None] {
            let mut edited = gated(phase, gates);
            edited.controlled = vec![(GATE_RULE, vec!["/repos/x/src/gates.rs"])];
            assert_eq!(edited.statuses()[id], "missing", "{phase} {gates:?}");
            // The twin whose diff reaches no gate code passes.
            assert_eq!(gated(phase, gates).statuses()[id], "pass", "{phase}");
        }
        for gates in ["tightens", "loosens"] {
            let mut edited = gated(phase, Some(gates));
            edited.controlled = vec![(GATE_RULE, vec!["/repos/x/src/gates.rs"])];
            assert!(!edited.statuses().contains_key(id), "{phase} {gates}");
        }
    }
}
