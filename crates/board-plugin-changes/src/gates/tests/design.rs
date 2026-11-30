//! The design-conformance checks of the shipped development flow: the plan
//! names the version of each agreed mockup, and the review holds a record
//! that the built page matches that version. Each refusal has an admitted
//! twin.

use serde_json::{Value, json};

use super::{Given, HEAD, MOCKUP, NEIGHBOURS, PERSON, agreed, answered, given, planned_ux};

const VERSION: &str = "1793473476-1c42";
const NOTHING_WRONG: &str = "match";

fn answers() -> Value {
    json!({"ux": "mockups", "data": "none", "lifecycle": "none"})
}

/// A plan whose one mockup is listed as `item`.
fn plan_listing(item: &str) -> String {
    planned_ux(&format!("### Mockups\n\n- {item}\n\n{NEIGHBOURS}"))
}

fn named_version() -> String {
    plan_listing(&format!("The list view: {MOCKUP}, version {VERSION}"))
}

fn at_plan(plan: &str) -> Given {
    (given("plan").answers(answers()).plan(Some(plan)))
        .with(json!({"route": "owner", "head": HEAD}))
        .records(agreed(&[MOCKUP]))
}

/// A conformance record of the fixture mockup's version at the head, with
/// `fields` over it.
fn conformance(fields: &Value) -> (&'static str, Value) {
    let mut body = json!({
        "mockup": MOCKUP, "version": VERSION, "head": HEAD,
        "page": "http://localhost:3000/flows", "verdict": NOTHING_WRONG, "differences": [],
    });
    for (key, value) in fields.as_object().unwrap() {
        body[key] = value.clone();
    }
    ("changes/conformance/v1", body)
}

/// The question the builder files about the unbuilt difference, whose
/// `accept` option clears it by its id in `/c/1` and whose `fix` option
/// asks for it built.
fn builders_question() -> (&'static str, (&'static str, Value)) {
    builders_question_with(
        &json!([{"conformance": "/c/1", "difference": "graph"}]),
        &json!({}),
    )
}

/// The builder's question at `/q/1` with `fields` over it, whose `accept`
/// option clears `clears`.
fn builders_question_with(clears: &Value, fields: &Value) -> (&'static str, (&'static str, Value)) {
    let options = json!([
        {"id": "accept", "text": "Accept the graph as built.", "clears": clears},
        {"id": "fix", "text": "Build the graph first."},
    ]);
    let mut question =
        json!({"question": "Skip the graph?", "blocks": "/changes/t", "options": options});
    for (key, value) in fields.as_object().unwrap() {
        question[key] = value.clone();
    }
    ("/q/1", ("plans/question/v2", question))
}

/// The change at review with `records` and the builder's question attached.
fn at_review(mut records: Vec<(&'static str, (&'static str, Value))>) -> Given {
    if !records.iter().any(|(path, _)| *path == "/q/1") {
        records.push(builders_question());
    }
    (given("review")
        .answers(answers())
        .plan(Some(&named_version())))
    .with(json!({"head": HEAD}))
    .records(records)
}

#[test]
fn a_mockup_that_names_no_version_is_missing_and_one_that_names_its_version_passes() {
    let bare = at_plan(&plan_listing(&format!("The list view: {MOCKUP}")));
    assert_eq!(
        bare.check("mockup-versions"),
        (
            "missing",
            format!(
                "this item of the Mockups list names no version of its artifact: The list view: \
                 {MOCKUP}; add `version <id>` to it, or name a /artifacts/<id>/versions/<id> path"
            )
        )
    );
    assert_eq!(bare.code("mockup-versions"), "changes::ux::no_version");
    assert_eq!(
        at_plan(&named_version()).statuses()["mockup-versions"],
        "pass"
    );
    let path = at_plan(&plan_listing("`/artifacts/m1/versions/v7`"))
        .records(agreed(&["/artifacts/m1/versions/v7"]));
    assert_eq!(path.statuses()["mockup-versions"], "pass");
}

#[test]
fn words_after_version_that_hold_no_digit_name_no_version() {
    for item in [
        format!("Mobile version: {MOCKUP}"),
        format!("The version picker: {MOCKUP}"),
    ] {
        let found = at_plan(&plan_listing(&item));
        assert_eq!(
            found.code("mockup-versions"),
            "changes::ux::no_version",
            "{item}"
        );
    }
    let named = at_plan(&plan_listing(&format!(
        "The version picker: {MOCKUP}, version v2"
    )));
    assert_eq!(named.statuses()["mockup-versions"], "pass");
}

#[test]
fn a_decision_deciding_the_listed_version_agrees_it_and_one_deciding_another_artifact_does_not() {
    let item = "`/artifacts/m1/versions/v7`";
    let listed = at_plan(&plan_listing(item)).records(agreed(&["/artifacts/m1/versions/v7"]));
    assert_eq!(listed.statuses()["mockups"], "pass");
    let other = at_plan(&plan_listing(item)).records(agreed(&["/artifacts/m2/versions/v7"]));
    assert_eq!(other.statuses()["mockups"], "missing");
}

#[test]
fn a_change_with_no_ui_has_neither_design_check() {
    let none = given("plan").answers(json!({"ux": "none", "data": "none", "lifecycle": "none"}));
    assert!(!none.statuses().contains_key("mockup-versions"));
    let review =
        given("review").answers(json!({"ux": "none", "data": "none", "lifecycle": "none"}));
    assert!(!review.statuses().contains_key("design-conformance"));
}

#[test]
fn the_review_needs_a_record_that_the_build_matches_the_named_version() {
    let none = at_review(Vec::new());
    assert_eq!(
        none.check("design-conformance"),
        (
            "missing",
            format!(
                "no changes/conformance/v1 record says the built page matches {MOCKUP} version \
                 {VERSION} at {HEAD}"
            )
        )
    );
    let matching = at_review(vec![("/c/1", conformance(&json!({})))]);
    assert_eq!(matching.statuses()["design-conformance"], "pass");
}

#[test]
fn a_difference_fails_the_review_and_the_detail_lists_each_element() {
    let differences = json!([
        {"element": "flow graph", "kind": "missing", "expected": "a node per phase"},
        {"element": "status badge", "kind": "different", "expected": "green", "built": "grey"},
    ]);
    let differs = at_review(vec![(
        "/c/1",
        conformance(&json!({"verdict": "differs", "differences": differences})),
    )]);
    assert_eq!(
        differs.check("design-conformance"),
        (
            "missing",
            format!(
                "the built page differs from {MOCKUP} version {VERSION}: flow graph is missing, \
                 expected a node per phase; status badge is different, expected green, built grey"
            )
        )
    );
    assert_eq!(
        differs.code("design-conformance"),
        "changes::ux::not_conformed"
    );
}

#[test]
fn a_match_that_lists_a_difference_does_not_pass() {
    let listed = json!([{"element": "title", "kind": "missing", "expected": "Flows"}]);
    let found = at_review(vec![("/c/1", conformance(&json!({"differences": listed})))]);
    assert_eq!(
        found.code("design-conformance"),
        "changes::ux::not_conformed"
    );
    let clean = at_review(vec![("/c/1", conformance(&json!({"differences": []})))]);
    assert_eq!(clean.statuses()["design-conformance"], "pass");
}

#[test]
fn a_record_of_another_version_or_another_head_does_not_count() {
    for other in [
        json!({"version": "other"}),
        json!({"mockup": "https://claude.ai/artifact/m9"}),
        json!({"head": "b".repeat(40)}),
    ] {
        let found = at_review(vec![("/c/1", conformance(&other))]);
        assert_eq!(
            found.code("design-conformance"),
            "changes::ux::not_conformed",
            "{other}"
        );
    }
    let same = at_review(vec![("/c/1", conformance(&json!({})))]);
    assert_eq!(same.statuses()["design-conformance"], "pass");
}

#[test]
fn timestamps_with_a_fraction_order_by_their_instant() {
    let listed = json!([{"element": "title", "kind": "missing", "expected": "Flows"}]);
    let differs =
        json!({"verdict": "differs", "differences": listed, "at": "2026-11-19T10:00:00Z"});
    let later = json!({"at": "2026-11-19T10:00:00.5Z"});
    let found = at_review(vec![
        ("/c/1", conformance(&differs)),
        ("/c/2", conformance(&later)),
    ]);
    assert_eq!(found.statuses()["design-conformance"], "pass");
    let earlier = json!({"at": "2026-11-19T09:59:59.9Z"});
    let found = at_review(vec![
        ("/c/1", conformance(&differs)),
        ("/c/2", conformance(&earlier)),
    ]);
    assert_eq!(
        found.code("design-conformance"),
        "changes::ux::not_conformed"
    );
}

#[test]
fn a_later_matching_record_passes_where_an_earlier_one_differed() {
    let listed = json!([{"element": "title", "kind": "missing", "expected": "Flows"}]);
    let found = at_review(vec![
        (
            "/c/1",
            conformance(&json!({"verdict": "differs", "differences": listed})),
        ),
        ("/c/2", conformance(&json!({}))),
    ]);
    assert_eq!(found.statuses()["design-conformance"], "pass");
}

const PLAN_UNVERSIONED: &str = "The list view: https://claude.ai/artifact/m1";

#[test]
fn a_plan_edited_to_drop_the_version_fails_the_review_and_a_versioned_one_passes() {
    let edited = (given("review")
        .answers(answers())
        .plan(Some(&plan_listing(PLAN_UNVERSIONED))))
    .with(json!({"head": HEAD}))
    .records(vec![("/c/1", conformance(&json!({})))]);
    assert_eq!(
        edited.code("design-conformance"),
        "changes::ux::not_conformed"
    );
    assert!(
        edited
            .check("design-conformance")
            .1
            .contains("names no version")
    );
    let kept = at_review(vec![("/c/1", conformance(&json!({})))]);
    assert_eq!(kept.statuses()["design-conformance"], "pass");
}

#[test]
fn the_newest_record_at_the_head_decides() {
    let listed = json!([{"element": "title", "kind": "missing", "expected": "Flows"}]);
    let differs =
        json!({"verdict": "differs", "differences": listed, "at": "2026-11-19T10:00:00Z"});
    let earlier = json!({"at": "2026-11-19T09:00:00Z"});
    let later = json!({"at": "2026-11-19T11:00:00Z"});
    let recovered = at_review(vec![
        ("/c/1", conformance(&earlier)),
        ("/c/2", conformance(&differs)),
        ("/c/3", conformance(&later)),
    ]);
    assert_eq!(recovered.statuses()["design-conformance"], "pass");
    let regressed = at_review(vec![
        ("/c/1", conformance(&earlier)),
        ("/c/2", conformance(&differs)),
    ]);
    assert_eq!(
        regressed.code("design-conformance"),
        "changes::ux::not_conformed"
    );
}

fn answer(by: &Value) -> (&'static str, (&'static str, Value)) {
    (
        "/q/1/answer",
        (
            "plans/answer/v2",
            json!({"question": "/q/1", "choice": "accept", "words": "Skip it.", "by": by}),
        ),
    )
}

fn unbuilt() -> Value {
    let listed = json!([
        {"id": "graph", "element": "graph", "kind": "missing", "expected": "a node per phase", "question": "/q/1"},
    ]);
    json!({"verdict": "differs", "differences": listed})
}

#[test]
fn the_owners_answer_to_the_builders_question_clears_that_difference() {
    let open = at_review(vec![("/c/1", conformance(&unbuilt()))]);
    assert_eq!(
        open.code("design-conformance"),
        "changes::ux::not_conformed"
    );
    let answered = at_review(vec![
        ("/c/1", conformance(&unbuilt())),
        answer(&json!({"person": PERSON})),
    ]);
    assert_eq!(answered.statuses()["design-conformance"], "pass");
    let uncovered = at_review(vec![
        ("/c/1", conformance(&unbuilt())),
        answer(&json!({"person": PERSON})),
    ])
    .uncovered();
    assert_eq!(
        uncovered.code("design-conformance"),
        "changes::ux::not_conformed"
    );
}

/// The table of who wrote an answer, run through the answer that clears
/// a difference: once a round the owner signed covers it, any label
/// clears it.
#[test]
fn an_answer_from_any_surface_of_the_owners_clears_the_difference_it_answers() {
    let [got, wanted] = answered(|fields| {
        let mut body = json!({"question": "/q/1", "choice": "accept", "words": "Skip it."});
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        let records = vec![
            ("/c/1", conformance(&unbuilt())),
            ("/q/1/answer", ("plans/answer/v2", body)),
        ];
        at_review(records).statuses()["design-conformance"] == "pass"
    });
    assert_eq!(got, wanted);
}

#[test]
fn an_answer_to_another_question_clears_nothing() {
    let other = (
        "/q/2/answer",
        (
            "plans/answer/v2",
            json!({"question": "/q/2", "choice": "accept", "words": "Fine.", "by": {"person": PERSON}}),
        ),
    );
    let found = at_review(vec![("/c/1", conformance(&unbuilt())), other]);
    assert_eq!(
        found.code("design-conformance"),
        "changes::ux::not_conformed"
    );
    let own = (
        "/q/1/answer",
        (
            "plans/answer/v2",
            json!({"question": "/q/1", "choice": "accept", "words": "Fine.", "by": {"person": PERSON}}),
        ),
    );
    let cleared = at_review(vec![("/c/1", conformance(&unbuilt())), own]);
    assert_eq!(cleared.statuses()["design-conformance"], "pass");
}

#[test]
fn a_waiver_the_owner_signed_passes_the_conformance_check() {
    let unwaived = at_review(vec![("/c/1", conformance(&unbuilt()))]);
    assert_eq!(unwaived.statuses()["design-conformance"], "missing");
    let decision = (
        "/d/waive",
        (
            "plans/decision/v1",
            json!({"decision": "Waived.", "refs": ["/changes/t#design-conformance"], "by": {"person": PERSON}}),
        ),
    );
    let waived = at_review(vec![("/c/1", conformance(&unbuilt())), decision]);
    assert_eq!(waived.statuses()["design-conformance"], "pass");
}

/// An attached question whose option `agree` says `text` and whose option
/// `change` names nothing, and an attached answer that chose `choice`, by
/// `by`.
fn asked(text: &str, choice: &str, by: &Value) -> super::Records {
    agreeing_refs(text, &[], choice, by)
}

/// [`asked`], with the option `agree` concerning the records `refs`.
fn agreeing_refs(text: &str, refs: &[&str], choice: &str, by: &Value) -> super::Records {
    let options = json!([
        {"id": "agree", "text": text, "refs": refs}, {"id": "change", "text": "Change it."},
    ]);
    let answer = json!({"question": "/q/m", "choice": choice, "words": "Yes.", "by": by});
    vec![
        (
            "/q/m",
            (
                "plans/question/v2",
                json!({"question": "Agree?", "options": options}),
            ),
        ),
        ("/a/m", ("plans/answer/v2", answer)),
    ]
}

/// The listed version of the fixture mockup, as an option's `refs` names
/// it.
fn listed_version() -> String {
    format!("/artifacts/m1/versions/{VERSION}")
}

/// Review sec-j's low finding: an answer agrees a mockup only through its
/// chosen option's `refs`, which name a version record of it; the same
/// option naming the mockup and its version only in words agrees nothing.
#[test]
fn the_owners_answer_whose_chosen_option_refs_name_the_mockup_version_agrees_it() {
    let owner = json!({"person": PERSON});
    let agreeing = |records| at_plan(&named_version()).records(records).check("mockups");
    let text = format!("Agree the screenshots at {MOCKUP} version {VERSION} as the mockup");
    let version = listed_version();
    assert_eq!(
        agreeing(agreeing_refs(&text, &[&version], "agree", &owner)),
        ("pass", String::new())
    );
    let unagreed = (
        "missing",
        format!(
            "these mockups have neither an attached plans/decision/v1 the owner signed whose \
             decides names a version of them, nor an attached answer from the owner whose chosen \
             option's refs name one: {MOCKUP}"
        ),
    );
    assert_eq!(
        agreeing(asked(&text, "agree", &owner)),
        unagreed,
        "words only"
    );
    let uncovered = at_plan(&named_version())
        .records(agreeing_refs(&text, &[&version], "agree", &owner))
        .uncovered();
    assert_eq!(uncovered.check("mockups"), unagreed, "no round covers it");
    let alone = agreeing_refs(&text, &[&version], "agree", &owner).split_off(1);
    assert_eq!(agreeing(alone), unagreed, "the question is not attached");
    assert_eq!(
        agreeing(agreeing_refs(&text, &[&version], "change", &owner)),
        unagreed,
        "the other option"
    );
    for choice in ["none", "zzz"] {
        assert_eq!(
            agreeing(agreeing_refs(&text, &[&version], choice, &owner)),
            unagreed,
            "the choice {choice} names no option"
        );
    }
    for other in [
        format!("/artifacts/m9/versions/{VERSION}"),
        format!("/artifacts/m10/versions/{VERSION}"),
        format!("/artifacts/m/versions/{VERSION}"),
    ] {
        assert_eq!(
            agreeing(agreeing_refs(&text, &[&other], "agree", &owner)),
            unagreed,
            "{other}"
        );
    }
}

#[test]
fn an_answer_whose_refs_name_the_listed_version_agrees_it_and_one_naming_another_does_not() {
    let owner = json!({"person": PERSON});
    let item = "`/artifacts/m1/versions/v7`";
    let found = |refs: &str| {
        at_plan(&plan_listing(item))
            .records(agreeing_refs("Agree it.", &[refs], "agree", &owner))
            .statuses()["mockups"]
    };
    assert_eq!(found("/artifacts/m1/versions/v7"), "pass");
    assert_eq!(found("/artifacts/m2/versions/v7"), "missing");
}

#[test]
fn the_owners_answer_naming_the_check_after_the_change_waives_conformance_and_the_bare_path_does_not()
 {
    let owner = json!({"person": PERSON});
    let waiving = |text: &str| {
        let mut records = vec![("/c/1", conformance(&unbuilt()))];
        records.extend(asked(text, "agree", &owner));
        at_review(records).check("design-conformance")
    };
    assert_eq!(
        waiving("Waive /changes/t#design-conformance"),
        ("pass", "the owner waived it in /a/m".to_owned())
    );
    let bare = waiving("Waive the design-conformance comparison for /changes/t");
    assert_eq!(bare.0, "missing");
    assert!(
        bare.1.ends_with(
            "; the owner's answer /a/m names /changes/t but not /changes/t#design-conformance, \
             so it does not waive this check"
        ),
        "{}",
        bare.1
    );
    let other = waiving("Waive /changes/t#suite-run");
    assert_eq!(other.0, "missing");
    assert!(!other.1.contains("/a/m"), "{}", other.1);
}

/// The gates read only the chosen option's typed fields, never its words:
/// an option whose `refs` name the mockup's version agrees it whatever it
/// says, and approves no plan without `approves`, though its words name the
/// change and a plan revision.
#[test]
fn a_chosen_option_counts_for_every_record_its_refs_name_whatever_it_says() {
    let owner = json!({"person": PERSON});
    let version = listed_version();
    let revision = format!("Agree {MOCKUP} as the mockup for /changes/t/plans/1 of /changes/t");
    let given =
        at_plan(&named_version()).records(agreeing_refs(&revision, &[&version], "agree", &owner));
    let statuses = given.statuses();
    assert_eq!(
        (statuses["mockups"], statuses["owner-approval"]),
        ("pass", "missing"),
    );
    let revise = format!("Revise {MOCKUP}: make the header blue");
    let given =
        at_plan(&named_version()).records(agreeing_refs(&revise, &[&version], "agree", &owner));
    assert_eq!(
        given.statuses()["mockups"],
        "pass",
        "an option that rejects the mockup in words but names its version in refs agrees it"
    );
}

/// The plan names version 2e27 of the fixture mockup.
fn plan_naming(version: &str) -> String {
    plan_listing(&format!("The install sheet: {MOCKUP} version {version}"))
}

#[test]
fn an_answer_agreeing_another_version_of_the_mockup_does_not_count_and_the_same_version_does() {
    let owner = json!({"person": PERSON});
    let agreeing = |agreed: &str| {
        let version = format!("/artifacts/m1/versions/{agreed}");
        at_plan(&plan_naming("1795531196-2e27"))
            .records(agreeing_refs("Agree it.", &[&version], "agree", &owner))
            .check("mockups")
    };
    assert_eq!(
        agreeing("1795519815-da06"),
        (
            "missing",
            format!(
                "the owner agreed {MOCKUP} version 1795519815-da06 in /a/m, and the plan names \
                 version 1795531196-2e27; ask the owner to agree version 1795531196-2e27"
            )
        )
    );
    assert_eq!(agreeing("1795531196-2e27"), ("pass", String::new()));
}

/// A decision agrees the version its `decides` names; one deciding another
/// version does not count, and one naming the mockup and a version only in
/// its `urls` and words agrees nothing.
#[test]
fn a_decision_deciding_another_version_does_not_count_and_one_naming_it_in_words_agrees_nothing() {
    let decided = |body: Value| {
        at_plan(&plan_naming("1795531196-2e27"))
            .records(vec![("/d/ux", ("plans/decision/v1", body))])
            .check("mockups")
    };
    let deciding = |version: &str| {
        json!({
            "decision": "Sign off the install sheet as shown.",
            "decides": format!("/artifacts/m1/versions/{version}"), "by": {"person": PERSON},
        })
    };
    let other = decided(deciding("1795519815-da06"));
    assert_eq!(other.0, "missing");
    assert!(
        other.1.contains("version 1795519815-da06 in /d/ux"),
        "{}",
        other.1
    );
    assert_eq!(
        decided(deciding("1795531196-2e27")),
        ("pass", String::new())
    );
    let worded = json!({
        "decision": format!("Sign off {MOCKUP} version 1795531196-2e27 as shown."),
        "urls": [MOCKUP], "refs": [], "by": {"person": PERSON},
    });
    assert_eq!(decided(worded).0, "missing");
}

/// An option agreeing two mockups names a version of each, and agrees the
/// plan's version when it names that one among them.
#[test]
fn an_option_naming_several_versions_agrees_the_one_the_plan_names() {
    let owner = json!({"person": PERSON});
    let refs = [
        "/artifacts/m1/versions/1795531196-2e27",
        "/artifacts/m2/versions/v9",
    ];
    let given = at_plan(&plan_naming("1795531196-2e27")).records(agreeing_refs(
        "Agree both.",
        &refs,
        "agree",
        &owner,
    ));
    assert_eq!(given.check("mockups"), ("pass", String::new()));
}

/// An option naming versions of two mockups agrees each mockup only in the
/// version its own record names, so the version of the other mockup does
/// not agree this one.
#[test]
fn an_option_naming_two_mockups_agrees_each_only_in_its_own_version() {
    let owner = json!({"person": PERSON});
    let refs = ["/artifacts/m1/versions/8", "/artifacts/m2/versions/2"];
    let given =
        at_plan(&plan_naming("2")).records(agreeing_refs("Agree both.", &refs, "agree", &owner));
    let (status, detail) = given.check("mockups");
    assert_eq!(status, "missing");
    assert!(
        detail.contains(&format!("{MOCKUP} version 8 in /a/m")),
        "{detail}"
    );
}

const ACCEPTED: &str = "/projects/x/answers/a1";
/// Another answer of the owner's under the change's project.
const ALSO: &str = "/projects/x/answers/a2";

/// The question the fixture answers name, which blocks the fixture change.
const QUESTION: &str = "/projects/x/questions/a1";

impl Given {
    /// Board holds `records` and the fixture question, which blocks
    /// `/changes/t`, at the paths differences and answers name.
    fn accepted_held(self, mut records: super::Records) -> Self {
        records.push(asking(QUESTION, "/changes/t"));
        self.accepted(records)
    }
}

/// A question at `path` whose `blocks` names `change`.
fn asking(path: &'static str, change: &str) -> (&'static str, (&'static str, Value)) {
    let clears = json!([
        {"conformance": "/c/1", "difference": "row-owner"},
        {"conformance": "/c/1", "difference": "nav-links"},
    ]);
    let options = json!([{"id": "accept", "text": "Accept", "clears": clears}]);
    let question = json!({
        "question": "Accept the row owner and the nav links as built?", "blocks": change,
        "options": options,
    });
    (path, ("plans/question/v2", question))
}

/// The owner's answer at `path`, by `by`.
fn accepting(path: &'static str, by: &Value) -> (&'static str, (&'static str, Value)) {
    (
        path,
        (
            "plans/answer/v2",
            json!({"question": QUESTION, "choice": "accept", "by": by}),
        ),
    )
}

/// A record that differs in two elements, the first accepted in `first`
/// and the second in `second`, each left out when none.
fn accepted_in(first: Option<&str>, second: Option<&str>) -> Value {
    let mut listed = json!([
        {"id": "row-owner", "element": "row owner", "kind": "different", "expected": "a display name"},
        {"id": "nav-links", "element": "nav links", "kind": "missing", "expected": "three links"},
    ]);
    for (at, accepted) in [first, second].into_iter().enumerate() {
        if let Some(path) = accepted {
            listed[at]["accepted"] = json!(path);
        }
    }
    json!({"verdict": "differs", "differences": listed})
}

fn owner() -> Value {
    json!({"person": PERSON})
}

#[test]
fn a_record_whose_every_difference_the_owner_accepted_passes_and_one_left_unaccepted_fails() {
    let held = vec![accepting(ACCEPTED, &owner())];
    let both = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )])
    .accepted_held(held.clone());
    assert_eq!(both.check("design-conformance"), ("pass", String::new()));
    let one = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), None)),
    )])
    .accepted_held(held);
    assert_eq!(
        one.check("design-conformance"),
        (
            "missing",
            format!(
                "the built page differs from {MOCKUP} version {VERSION}: nav links is missing, \
                 expected three links"
            )
        )
    );
    assert_eq!(one.code("design-conformance"), "changes::ux::not_conformed");
}

#[test]
fn an_answer_under_the_change_counts_as_one_under_its_project_does() {
    let own = "/changes/t/answers/a1";
    let found = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(own), Some(ACCEPTED))),
    )])
    .accepted_held(vec![
        accepting(own, &owner()),
        accepting(ACCEPTED, &owner()),
    ]);
    assert_eq!(found.statuses()["design-conformance"], "pass");
}

/// Each way an `accepted` can fail, with its code in the detail, beside
/// the admitted owner's answer under the change's project.
#[test]
fn an_acceptance_that_is_not_the_owners_answer_here_fails_with_its_code() {
    let elsewhere = "/projects/y/answers/a1";
    let decision = (
        ACCEPTED,
        (
            "plans/decision/v1",
            json!({"decision": "Accept.", "by": owner()}),
        ),
    );
    let cases = [
        (ACCEPTED, Vec::new(), "changes::ux::acceptance_dangling"),
        (
            ACCEPTED,
            vec![decision],
            "changes::ux::acceptance_not_answer",
        ),
        (
            elsewhere,
            vec![accepting(elsewhere, &owner())],
            "changes::ux::acceptance_elsewhere",
        ),
    ];
    for (path, mut held, code) in cases {
        held.push(accepting(ALSO, &owner()));
        let found = at_review(vec![(
            "/c/1",
            conformance(&accepted_in(Some(path), Some(ALSO))),
        )])
        .accepted_held(held);
        let (status, detail) = found.check("design-conformance");
        assert_eq!(status, "missing", "{code}");
        assert!(
            detail.contains(&format!("row owner names {path} as accepted ({code})")),
            "{detail}"
        );
        assert!(!detail.contains("nav links"), "{detail}");
        assert_eq!(
            found.code("design-conformance"),
            "changes::ux::not_conformed"
        );
    }
    let admitted = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )])
    .accepted_held(vec![accepting(ACCEPTED, &owner())]);
    assert_eq!(admitted.statuses()["design-conformance"], "pass");
}

#[test]
fn an_acceptance_board_does_not_read_names_boards_code() {
    let given = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )]);
    let mut observed = given.observed();
    (observed.accepted.unreadable).push((
        ACCEPTED.to_owned(),
        "board::record::unknown_type".to_owned(),
    ));
    let found = (crate::gates::gate(&observed).into_iter())
        .find(|each| each.check == "design-conformance")
        .unwrap();
    assert!(
        found.detail.contains(
            "row owner names /projects/x/answers/a1 as accepted \
             (changes::ux::acceptance_dangling): Board does not read the record there \
             (board::record::unknown_type)"
        ),
        "{}",
        found.detail
    );
    let read = given.accepted_held(vec![accepting(ACCEPTED, &owner())]);
    assert_eq!(read.statuses()["design-conformance"], "pass");
}

/// An answer to a question that blocks another change, or to no question
/// Board reads as one, accepts nothing; the same answer to a question that
/// blocks this change does.
#[test]
fn an_answer_to_a_question_about_another_change_accepts_nothing() {
    let found = |question: Option<(&'static str, (&'static str, Value))>| {
        let mut records = vec![accepting(ACCEPTED, &owner())];
        records.extend(question);
        at_review(vec![(
            "/c/1",
            conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
        )])
        .accepted(records)
        .check("design-conformance")
    };
    let note = (
        QUESTION,
        ("plans/decision/v1", json!({"decision": "Accept."})),
    );
    for question in [Some(asking(QUESTION, "/changes/other")), None, Some(note)] {
        let (status, detail) = found(question.clone());
        assert_eq!(status, "missing", "{question:?}");
        assert!(
            detail.contains(&format!(
                "row owner names {ACCEPTED} as accepted (changes::ux::acceptance_unrelated)"
            )),
            "{detail}"
        );
    }
    assert_eq!(
        found(Some(asking(QUESTION, "/changes/t"))),
        ("pass", String::new())
    );
}

/// The acceptance counts the owner's answer as the question route does: one
/// written through a surface of the owner's, with only `written_by`, counts.
#[test]
fn an_answer_written_through_the_owners_surface_accepts_as_it_answers() {
    let surface = json!({"question": QUESTION, "choice": "accept", "written_by": "board-app"});
    let found = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )])
    .accepted_held(vec![(ACCEPTED, ("plans/answer/v2", surface))]);
    assert_eq!(found.statuses()["design-conformance"], "pass");
}

/// A sibling change whose name starts with this change's name is another
/// change, and an answer under it is elsewhere.
#[test]
fn an_answer_under_a_sibling_change_with_a_longer_name_is_elsewhere() {
    let found = |path: &'static str| {
        at_review(vec![(
            "/c/1",
            conformance(&accepted_in(Some(path), Some(path))),
        )])
        .accepted_held(vec![accepting(path, &owner())])
        .check("design-conformance")
    };
    let (status, detail) = found("/changes/t-other/answers/a1");
    assert_eq!(status, "missing");
    assert!(
        detail.contains("(changes::ux::acceptance_elsewhere)"),
        "{detail}"
    );
    assert_eq!(found("/changes/t/answers/a1"), ("pass", String::new()));
}

/// A change whose mount is the board itself has no project, so only an
/// answer under the change's own folder counts.
#[test]
fn a_change_on_the_board_itself_counts_only_answers_under_the_change() {
    let found = |path: &'static str| {
        (given("review")
            .answers(answers())
            .plan(Some(&named_version())))
        .with(json!({"head": HEAD, "mount": "/"}))
        .records(vec![(
            "/c/1",
            conformance(&accepted_in(Some(path), Some(path))),
        )])
        .accepted_held(vec![accepting(path, &owner())])
        .check("design-conformance")
    };
    for path in ["/projects/answers/a1", "/projects//answers/a1"] {
        let (status, detail) = found(path);
        assert_eq!(status, "missing", "{path}");
        assert!(
            detail.contains("(changes::ux::acceptance_elsewhere)"),
            "{detail}"
        );
    }
    assert_eq!(found("/changes/t/answers/a1"), ("pass", String::new()));
}

/// When Board holds the answer's question but cannot read it, the detail
/// names Board's code, and the same question read passes.
#[test]
fn a_question_board_does_not_read_names_boards_code() {
    let given = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )])
    .accepted(vec![accepting(ACCEPTED, &owner())]);
    let mut observed = given.observed();
    (observed.accepted.unreadable).push((
        QUESTION.to_owned(),
        "board::record::unknown_type".to_owned(),
    ));
    let found = (crate::gates::gate(&observed).into_iter())
        .find(|each| each.check == "design-conformance")
        .unwrap();
    assert!(
        found.detail.contains(
            "(changes::ux::acceptance_unrelated): the answer's question \
             /projects/x/questions/a1 is not a plans/question/v1 whose blocks names /changes/t; \
             Board does not read the record there (board::record::unknown_type)"
        ),
        "{}",
        found.detail
    );
    let read = given.accepted_held(vec![accepting(ACCEPTED, &owner())]);
    assert_eq!(read.statuses()["design-conformance"], "pass");
}

/// A waiver decision the owner's words name, an answer that clears a
/// difference, and an acceptance, each labelled as the owner's: no round
/// the owner signed covers them, so they count for nothing, and covered
/// each passes.
#[test]
fn an_uncovered_waiver_clearance_or_acceptance_counts_for_nothing_and_a_covered_one_passes() {
    let waiver = (
        "/d/waive",
        (
            "plans/decision/v1",
            json!({"decision": "Waived.", "refs": ["/changes/t#design-conformance"], "by": owner()}),
        ),
    );
    let decided = || at_review(vec![("/c/1", conformance(&unbuilt())), waiver.clone()]);
    assert_eq!(
        decided().uncovered().statuses()["design-conformance"],
        "missing"
    );
    assert_eq!(
        decided().covered(vec!["/d/waive"]).statuses()["design-conformance"],
        "pass"
    );
    let cleared = || at_review(vec![("/c/1", conformance(&unbuilt())), answer(&owner())]);
    assert_eq!(
        cleared().uncovered().code("design-conformance"),
        "changes::ux::not_conformed"
    );
    assert_eq!(
        cleared().covered(vec!["/q/1/answer"]).statuses()["design-conformance"],
        "pass"
    );
    let accepted = || {
        at_review(vec![(
            "/c/1",
            conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
        )])
        .accepted_held(vec![accepting(ACCEPTED, &owner())])
    };
    let (status, detail) = accepted().uncovered().check("design-conformance");
    assert_eq!(status, "missing");
    assert!(
        detail.contains("(changes::ux::acceptance_not_owner)"),
        "{detail}"
    );
    assert_eq!(
        accepted()
            .covered(vec![ACCEPTED])
            .check("design-conformance"),
        ("pass", String::new())
    );
}

/// The owner's answer agreeing the mockup, with `by.person` set, agrees
/// nothing until a round the owner signed covers it.
#[test]
fn an_uncovered_answer_agreeing_the_mockup_agrees_nothing_and_a_covered_one_agrees_it() {
    let version = listed_version();
    let agreeing = || {
        at_plan(&named_version()).records(agreeing_refs(
            "Agree it.",
            &[&version],
            "agree",
            &owner(),
        ))
    };
    assert_eq!(agreeing().uncovered().check("mockups").0, "missing");
    assert_eq!(
        agreeing().covered(vec!["/a/m"]).check("mockups"),
        ("pass", String::new())
    );
}

/// Review C's probe and review D's low finding: an answer to the
/// difference's question that chose any option but `accept`, such as
/// `fix`, clears nothing, and neither does an answer to a question that
/// defines no `accept` option; the answer that chose `accept` clears it.
#[test]
fn only_an_answer_that_chose_the_accept_option_clears_a_difference() {
    let chose = |choice: &str| {
        (
            "/q/1/answer",
            (
                "plans/answer/v2",
                json!({"question": "/q/1", "choice": choice, "by": owner()}),
            ),
        )
    };
    let fix = at_review(vec![("/c/1", conformance(&unbuilt())), chose("fix")]);
    assert_eq!(fix.code("design-conformance"), "changes::ux::not_conformed");
    let options = json!([{"id": "yes", "text": "Yes."}, {"id": "no", "text": "No."}]);
    let other = (
        "/q/1",
        (
            "plans/question/v2",
            json!({"question": "Skip the graph?", "options": options}),
        ),
    );
    let undefined = at_review(vec![
        ("/c/1", conformance(&unbuilt())),
        other,
        chose("accept"),
    ]);
    assert_eq!(
        undefined.code("design-conformance"),
        "changes::ux::not_conformed"
    );
    let accepted = at_review(vec![("/c/1", conformance(&unbuilt())), chose("accept")]);
    assert_eq!(accepted.statuses()["design-conformance"], "pass");
}

/// Review C's probe: the owner's answer to the plan-approval question,
/// whether it chose `approve` or `revise`, accepts no difference, because
/// it did not choose an `accept` option; his answer that chose `accept`
/// does.
#[test]
fn an_answer_that_did_not_choose_accept_accepts_no_difference_and_one_that_did_does() {
    for choice in ["approve", "revise"] {
        let options = json!([
            {"id": "approve", "text": "Approve /changes/t as planned in /changes/t/plans/1."},
            {"id": "revise", "text": "Revise the plan, then ask again."},
        ]);
        let question = json!({"question": "Do you approve the plan?", "blocks": "/changes/t", "options": options});
        let answer = json!({"question": QUESTION, "choice": choice, "by": owner()});
        let found = at_review(vec![(
            "/c/1",
            conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
        )])
        .accepted(vec![
            (QUESTION, ("plans/question/v2", question)),
            (ACCEPTED, ("plans/answer/v2", answer)),
        ]);
        let (status, detail) = found.check("design-conformance");
        assert_eq!(status, "missing", "{choice}");
        assert!(
            detail.contains("changes::ux::acceptance_not_accepting"),
            "{detail}"
        );
    }
    let admitted = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )])
    .accepted_held(vec![accepting(ACCEPTED, &owner())]);
    assert_eq!(admitted.statuses()["design-conformance"], "pass");
}

/// Review G's and sec-i's medium findings: the owner's signed `accept`
/// answer clears a difference only when its question blocks this change
/// and the chosen option's `clears` names the difference by its record and
/// id; naming its element in words, even in full, clears nothing. Each
/// refusal says why with its code, and the twin that meets both clears it.
#[test]
fn an_accept_answer_clears_only_a_difference_its_question_names_for_this_change() {
    let owners = || answer(&json!({"person": PERSON}));
    let three = json!({"verdict": "differs", "differences": [
        {"id": "graph", "element": "graph", "kind": "missing", "expected": "a node per phase", "question": "/q/1"},
        {"id": "header", "element": "header", "kind": "missing", "expected": "a title", "question": "/q/1"},
        {"id": "footer", "element": "footer", "kind": "missing", "expected": "a link", "question": "/q/1"},
    ]});
    let graph = json!([{"conformance": "/c/1", "difference": "graph"}]);
    let elsewhere = builders_question_with(&graph, &json!({"blocks": "/changes/somewhere-else"}));
    let (status, detail) = at_review(vec![("/c/1", conformance(&unbuilt())), elsewhere, owners()])
        .check("design-conformance");
    assert_eq!(status, "missing");
    assert!(
        detail.contains("(changes::ux::question_unrelated)"),
        "{detail}"
    );
    let (status, detail) =
        at_review(vec![("/c/1", conformance(&three)), owners()]).check("design-conformance");
    assert_eq!(status, "missing");
    assert!(!detail.contains("graph is missing"), "{detail}");
    for element in ["header", "footer"] {
        assert!(
            detail.contains(&format!("{element} is missing"))
                && detail.contains("question_unnamed"),
            "{detail}"
        );
    }
    let mut worded = builders_question_with(&graph, &json!({}));
    worded.1.1["options"][0]["text"] = json!("Accept the graph, the header and the footer.");
    let (_, detail) = at_review(vec![("/c/1", conformance(&three)), worded, owners()])
        .check("design-conformance");
    assert!(detail.contains("header is missing"), "{detail}");
    let every = json!([
        {"conformance": "/c/1", "difference": "graph"},
        {"conformance": "/c/1", "difference": "header"},
        {"conformance": "/c/1", "difference": "footer"},
    ]);
    let named = builders_question_with(&every, &json!({}));
    let all = at_review(vec![("/c/1", conformance(&three)), named, owners()]);
    assert_eq!(all.check("design-conformance"), ("pass", String::new()));
    let unblocked = builders_question_with(&graph, &json!({"blocks": null}));
    let (_, detail) = at_review(vec![("/c/1", conformance(&unbuilt())), unblocked, owners()])
        .check("design-conformance");
    assert!(detail.contains("question_unrelated"), "{detail}");
}

/// An answer to the builder's question that chose another option, or that
/// no round covers, says why with its code; the covered `accept` clears.
#[test]
fn an_answer_that_leaves_a_difference_blocked_says_why_with_its_code() {
    let mut kept = answer(&json!({"person": PERSON}));
    kept.1.1["choice"] = json!("fix");
    let (_, detail) =
        at_review(vec![("/c/1", conformance(&unbuilt())), kept]).check("design-conformance");
    assert!(
        detail.contains("(changes::ux::question_not_accepting)"),
        "{detail}"
    );
    let (_, detail) = at_review(vec![
        ("/c/1", conformance(&unbuilt())),
        answer(&json!({"person": PERSON})),
    ])
    .uncovered()
    .check("design-conformance");
    assert!(
        detail.contains("(changes::ux::question_not_owner)"),
        "{detail}"
    );
    let cleared = at_review(vec![
        ("/c/1", conformance(&unbuilt())),
        answer(&json!({"person": PERSON})),
    ]);
    assert_eq!(cleared.statuses()["design-conformance"], "pass");
}

/// The accepted route: an acceptance whose chosen option's `clears` names
/// neither difference settles neither, with
/// `changes::ux::acceptance_unnamed`, though its question names both in
/// words; one whose `clears` names both settles both.
#[test]
fn an_acceptance_settles_only_the_differences_its_question_or_option_names() {
    let mut vague = asking(QUESTION, "/changes/t");
    vague.1.1["options"][0]["clears"] = json!([]);
    let (status, detail) = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )])
    .accepted(vec![accepting(ACCEPTED, &owner()), vague])
    .check("design-conformance");
    assert_eq!(status, "missing");
    assert!(
        detail.contains(&format!(
            "row owner names {ACCEPTED} as accepted (changes::ux::acceptance_unnamed)"
        )),
        "{detail}"
    );
    let named = at_review(vec![(
        "/c/1",
        conformance(&accepted_in(Some(ACCEPTED), Some(ACCEPTED))),
    )])
    .accepted_held(vec![accepting(ACCEPTED, &owner())]);
    assert_eq!(named.statuses()["design-conformance"], "pass");
}

/// A difference the conformance record gives no `id` cannot be named in a
/// `clears`, so no answer clears it and the detail says why; the same
/// difference with its id is cleared.
#[test]
fn a_difference_with_no_id_is_cleared_by_no_answer_and_its_twin_with_an_id_is() {
    let mut unnamed = unbuilt();
    unnamed["differences"][0]
        .as_object_mut()
        .unwrap()
        .remove("id");
    let (status, detail) = at_review(vec![
        ("/c/1", conformance(&unnamed)),
        answer(&json!({"person": PERSON})),
    ])
    .check("design-conformance");
    assert_eq!(status, "missing");
    assert!(detail.contains("question_unnamed"), "{detail}");
    let cleared = at_review(vec![
        ("/c/1", conformance(&unbuilt())),
        answer(&json!({"person": PERSON})),
    ]);
    assert_eq!(cleared.statuses()["design-conformance"], "pass");
}

/// A record whose two differences `first` and `second` both name the
/// builder's question, the second a login form that posts over http.
fn two_differences(first: &str, second: &str) -> Value {
    let listed = json!([
        {"id": first, "element": "graph", "kind": "missing", "expected": "a node per phase", "question": "/q/1"},
        {"id": second, "element": "login form", "kind": "different", "expected": "posts over https", "built": "posts over http", "question": "/q/1"},
    ]);
    json!({"verdict": "differs", "differences": listed})
}

/// Reviews sec-k and sec-l: a conformance record that gives two
/// differences the same id clears nothing, so one `clears` entry naming
/// that id cannot settle a difference the owner did not read about; the
/// twin record with distinct ids, each named in `clears`, passes.
#[test]
fn a_conformance_record_that_repeats_a_difference_id_clears_nothing_and_its_twin_with_distinct_ids_does()
 {
    let repeated = at_review(vec![
        ("/c/1", conformance(&two_differences("graph", "graph"))),
        answer(&json!({"person": PERSON})),
    ]);
    let (status, detail) = repeated.check("design-conformance");
    assert_eq!(status, "missing");
    assert!(
        detail.contains("changes::ux::repeated_difference"),
        "{detail}"
    );
    assert!(detail.contains("login form"), "{detail}");
    let clears = json!([
        {"conformance": "/c/1", "difference": "graph"},
        {"conformance": "/c/1", "difference": "login"},
    ]);
    let distinct = at_review(vec![
        ("/c/1", conformance(&two_differences("graph", "login"))),
        builders_question_with(&clears, &json!({})),
        answer(&json!({"person": PERSON})),
    ]);
    assert_eq!(
        distinct.check("design-conformance"),
        ("pass", String::new())
    );
}
