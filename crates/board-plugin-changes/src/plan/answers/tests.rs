//! Each answer's words, and how a plan's answers meet and hold the ones a
//! check names.

use serde_json::json;

use super::{Answers, Data, Gates, Lifecycle, Ux};

fn answers(given: serde_json::Value) -> Answers {
    serde_json::from_value(given).unwrap()
}

#[test]
fn each_answer_reads_its_two_words_and_refuses_another() {
    let all = answers(json!({"ux": "mockups", "data": "stored", "lifecycle": "record"}));
    assert_eq!(all.ux, Some(Ux::Mockups));
    assert_eq!(all.data, Some(Data::Stored));
    assert_eq!(all.lifecycle, Some(Lifecycle::Record));
    let none = answers(json!({"ux": "none", "data": "none", "lifecycle": "none"}));
    assert_eq!(none.ux, Some(Ux::None));
    assert_eq!(serde_json::to_value(none).unwrap()["data"], "none");
    assert!(serde_json::from_value::<Answers>(json!({"data": "None:"})).is_err());
}

#[test]
fn a_plan_meets_the_answers_a_check_names_when_each_is_equal() {
    let plan = answers(json!({"ux": "none", "data": "stored", "lifecycle": "none"}));
    assert!(plan.meet(answers(json!({"data": "stored"}))));
    assert!(!plan.meet(answers(json!({"data": "none"}))));
    assert!(plan.meet(answers(json!({"ux": "none", "lifecycle": "none"}))));
    assert!(plan.meet(Answers::default()));
}

#[test]
fn the_fields_left_out_are_those_wanted_and_not_given() {
    let wanted = answers(json!({"ux": "none", "data": "none", "lifecycle": "none"}));
    let plan = answers(json!({"data": "stored"}));
    assert_eq!(
        plan.left_out(wanted),
        ["ux (none or mockups)", "lifecycle (none or record)"]
    );
    // An answer that differs settles it, whatever else is left out.
    assert!(!plan.meet(wanted));
    // The twin that gives each answer leaves none out.
    assert_eq!(wanted.left_out(wanted), [""; 0]);
    assert!(wanted.meet(wanted));
}

#[test]
fn the_gates_answer_reads_its_three_words_and_refuses_another() {
    for (word, gates) in [
        ("none", Gates::None),
        ("tightens", Gates::Tightens),
        ("loosens", Gates::Loosens),
    ] {
        let given = answers(json!({"gates": word}));
        assert_eq!(given.gates, Some(gates), "{word}");
        assert_eq!(serde_json::to_value(given).unwrap(), json!({"gates": word}));
    }
    assert!(serde_json::from_value::<Answers>(json!({"gates": "loosen"})).is_err());
}

/// A plan that gives no `gates` answer changes no gate, so it meets a
/// check that names `gates` none and no other; `gates` is never left
/// out, so a plan without it is written.
#[test]
fn a_plan_without_a_gates_answer_meets_gates_none_only_and_never_leaves_it_out() {
    let plan = answers(json!({"ux": "none", "data": "none", "lifecycle": "none"}));
    assert!(plan.meet(answers(json!({"gates": "none"}))));
    assert!(!plan.meet(answers(json!({"gates": "loosens"}))));
    assert!(!plan.meet(answers(json!({"gates": "tightens"}))));
    assert!(plan.hold(answers(json!({"gates": "none"}))));
    assert_eq!(plan.left_out(answers(json!({"gates": "loosens"}))), [""; 0]);
    // The twin that gives the answer meets the check that names it.
    let loosens = answers(json!({"gates": "loosens"}));
    assert!(loosens.meet(answers(json!({"gates": "loosens"}))));
    assert!(!loosens.meet(answers(json!({"gates": "none"}))));
    assert!(!loosens.hold(answers(json!({"gates": "none"}))));
}
