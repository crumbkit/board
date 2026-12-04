//! `changes.approve` asks only once an attached answer chose an option that
//! names the change, and reports what the owner's decide answered.

use board_model::{Code, Fields, Refusal};
use board_ops::{DecideReport, Shown};
use serde_json::{Map, Value, json};

use super::{
    Binding, Content, Output, State, chosen, content_of, followed, outcome, signed, unshown,
};
use crate::change::Referenced;
use crate::gates::{Approval, Observed};
use crate::records::Kind;
use crate::round::Bound;

const PATH: &str = "/changes/t";
const PLAN: &str = "/changes/t/plans/1";

/// The fixture change with an attached question whose option `a`
/// approves `<named>/plans/1` and names `named` in its text, and an
/// attached answer that chose `a`.
fn observed(named: &str) -> Observed {
    let change = json!({
        "$type": "changes/change/v1", "title": "T", "mount": "/", "phase": "plan", "plan": PLAN,
    });
    let options = json!([{
        "id": "a", "text": format!("Approve the plan at {named}."),
        "approves": format!("{named}/plans/1"),
    }]);
    let body = |value: Value| -> Map<String, Value> { value.as_object().unwrap().clone() };
    let records = Referenced {
        records: [
            (
                "/q/1".to_owned(),
                (
                    "plans/question/v2".to_owned(),
                    body(json!({"options": options})),
                ),
            ),
            (
                "/a/1".to_owned(),
                (
                    "plans/answer/v2".to_owned(),
                    body(json!({"question": "/q/1", "choice": "a"})),
                ),
            ),
        ]
        .into_iter()
        .collect(),
        unreadable: Vec::new(),
        unreadable_types: std::collections::BTreeMap::new(),
    };
    let change = crate::change::from_value(change).unwrap();
    Observed::new(PATH, change, Kind::Build, records)
}

#[test]
fn approve_refuses_without_an_answer_whose_option_names_the_change_and_asks_with_one() {
    let refused = followed(&observed("/changes/other")).unwrap_err();
    assert_eq!(refused.code, "changes::approve::not_chosen");
    let named = observed(PATH);
    assert_eq!(
        followed(&named).unwrap(),
        (PLAN.to_owned(), "/a/1", "Approve the plan at /changes/t.")
    );
    // A change with no plan holds no attached answer, so it is not chosen.
    let mut unplanned = observed(PATH);
    unplanned.change.plan = None;
    assert_eq!(
        followed(&unplanned).unwrap_err().code,
        "changes::approve::not_chosen"
    );
}

#[test]
fn approve_refuses_a_waiver_answer_naming_a_check_after_the_change_and_asks_with_the_bare_path() {
    let waiver = followed(&observed("/changes/t#design-conformance")).unwrap_err();
    assert_eq!(waiver.code, "changes::approve::not_chosen");
    assert_eq!(followed(&observed(PATH)).unwrap().1, "/a/1");
}

fn answered(code: Code) -> Result<DecideReport, Box<Refusal>> {
    let fields = Fields {
        effect: Some("e1".to_owned()),
        ..Fields::default()
    };
    Err(Box::new(Refusal::new(code, "decided", &fields)))
}

fn output(effect: &str, state: State) -> Output {
    Output {
        path: PATH.to_owned(),
        plan: PLAN.to_owned(),
        answer: "/a/1".to_owned(),
        effect: Some(effect.to_owned()),
        state,
    }
}

#[test]
fn the_decide_answers_asked_refused_or_approved_and_any_other_refusal_is_passed_on() {
    let of = |decided| outcome(PATH.to_owned(), PLAN.to_owned(), "/a/1".to_owned(), decided);
    assert_eq!(
        of(answered(Code::SettingsAsked)).unwrap(),
        output("e1", State::Asked)
    );
    assert_eq!(
        of(answered(Code::SettingsRefused)).unwrap(),
        output("e1", State::Refused)
    );
    let approved = DecideReport {
        capability: "changes.approve".to_owned(),
        path: PATH.parse().unwrap(),
        effect: Some("e1".to_owned()),
    };
    assert_eq!(of(Ok(approved)).unwrap(), output("e1", State::Approved));
    let other = of(answered(Code::SettingsNoPersonal)).unwrap_err();
    assert_eq!(other.code, "changes::board::refused");
}

/// The revision a Touch ID statement `shown` names.
fn plan_of(shown: &Shown) -> String {
    let Shown::Record(bytes) = shown else {
        panic!("a statement of changes.approve is a record");
    };
    let record: Value = serde_json::from_slice(bytes).unwrap();
    record["plan"].as_str().unwrap().to_owned()
}

fn content(digest: &str) -> Content {
    Content {
        title: "T".to_owned(),
        digest: digest.to_owned(),
    }
}

/// Each answer `chosen` gives of `observed`, with what binds it as
/// `binding` builds it for an option that names no record to bind.
fn bindings(observed: &Observed) -> Vec<(&str, &str, Option<Binding>)> {
    (chosen(observed).into_iter())
        .map(|(answer, option)| {
            let (_, body) = observed.records.get(answer).unwrap();
            let question = (body.get("question").and_then(Value::as_str))
                .and_then(|question| observed.records.get(question))
                .map(|(_, asked)| crate::round::digest(asked));
            let binding = Binding {
                digest: crate::round::digest(body),
                question,
                bound: Vec::new(),
            };
            (answer, option, Some(binding))
        })
        .collect()
}

#[test]
fn the_signed_approval_names_the_newest_revision_whose_statement_the_owner_signed() {
    let named = observed(PATH);
    let answers = bindings(&named);
    let revisions = [
        ("/changes/t/plans/2".to_owned(), content("sha256:2")),
        ("/changes/t/plans/1".to_owned(), content("sha256:1")),
        ("/changes/t/plans/0".to_owned(), content("sha256:0")),
    ];
    let report = || DecideReport {
        capability: "changes.approve".to_owned(),
        path: PATH.parse().unwrap(),
        effect: None,
    };
    let older = signed(&named, &revisions, &answers, |shown| {
        Ok((plan_of(shown) != "/changes/t/plans/2").then(report))
    });
    assert_eq!(
        older,
        Approval::Signed {
            revision: "/changes/t/plans/1".to_owned(),
        }
    );
    let none = signed(&named, &revisions, &answers, |_| Ok(None));
    assert_eq!(none, Approval::None);
    let personal = signed(&named, &revisions, &answers, |_| {
        Err(Box::new(Refusal::new(
            Code::SettingsNoPersonal,
            "no personal board",
            &Fields::default(),
        )))
    });
    assert_eq!(personal, Approval::None);
    let unread = signed(&named, &revisions, &answers, |_| {
        Err(Box::new(Refusal::new(
            Code::SettingsUnsigned,
            "the signature is bad",
            &Fields::default(),
        )))
    });
    assert!(matches!(unread, Approval::Unread(_)), "{unread:?}");
}

/// The `answer_digest` a Touch ID statement `shown` binds, if any.
fn answer_digest_of(shown: &Shown) -> Option<String> {
    let Shown::Record(bytes) = shown else {
        panic!("a statement of changes.approve is a record");
    };
    let record: Value = serde_json::from_slice(bytes).unwrap();
    record["answer_digest"].as_str().map(str::to_owned)
}

/// An approval that binds the answer's current digest approves the plan,
/// as one signed before rounds, with no digest, does; once the answer is
/// edited, the approval that bound its old content approves nothing.
#[test]
fn a_signed_approve_approves_the_plan_only_while_the_answer_keeps_the_content_it_bound() {
    let named = observed(PATH);
    let answers = bindings(&named);
    let revisions = [(PLAN.to_owned(), content("sha256:1"))];
    let report = || DecideReport {
        capability: "changes.approve".to_owned(),
        path: PATH.parse().unwrap(),
        effect: None,
    };
    let (_, (_, body)) = named
        .records
        .records
        .iter()
        .find(|(p, _)| p == "/a/1")
        .unwrap();
    let bound = crate::round::digest(body);
    let owner_signed = |digest: Option<String>| {
        move |shown: &Shown| Ok((answer_digest_of(shown) == digest).then(report))
    };
    assert_eq!(
        signed(
            &named,
            &revisions,
            &answers,
            owner_signed(Some(bound.clone()))
        ),
        Approval::Signed {
            revision: PLAN.to_owned(),
        }
    );
    assert_eq!(
        signed(&named, &revisions, &answers, owner_signed(None)),
        Approval::Signed {
            revision: PLAN.to_owned(),
        }
    );
    let mut edited = observed(PATH);
    let answer = (edited.records.records.iter_mut())
        .find(|(p, _)| p == "/a/1")
        .unwrap();
    (answer.1)
        .1
        .insert("words".to_owned(), json!("Changed after signing."));
    let answers = bindings(&edited);
    assert_eq!(
        signed(&edited, &revisions, &answers, owner_signed(Some(bound))),
        Approval::None
    );
}

/// Review sec-i: `changes.approve` shows the owner the chosen option and
/// its typed fields as a round does, so an option too long to read, or one
/// holding a hidden character, is refused before the owner is asked; the
/// same option written plainly is followed.
#[test]
fn approve_refuses_an_answer_the_owner_cannot_read_whole_and_follows_its_plain_twin() {
    let with_text = |text: String| {
        let mut found = observed(PATH);
        let (_, (_, question)) = (found.records.records.iter_mut())
            .find(|(path, _)| path == "/q/1")
            .unwrap();
        question["options"][0]["text"] = json!(text);
        found
    };
    let long = with_text(format!(
        "Approve the plan. {}",
        "Waive /changes/t#suite-run. ".repeat(40)
    ));
    let refused = followed(&long).unwrap_err();
    assert_eq!(refused.code, "changes::approve::too_long");
    let hidden = with_text("Approve the plan.\u{200B}".to_owned());
    let refused = followed(&hidden).unwrap_err();
    assert_eq!(refused.code, "changes::approve::hidden_character");
    let plain = with_text("Approve the plan.".to_owned());
    assert_eq!(followed(&plain).unwrap().1, "/a/1");
}

/// The fixture whose approving option also carries `typed`.
fn carrying(typed: &Value) -> Observed {
    let mut found = observed(PATH);
    let (_, (_, question)) = (found.records.records.iter_mut())
        .find(|(path, _)| path == "/q/1")
        .unwrap();
    for (key, value) in typed.as_object().unwrap() {
        question["options"][0][key] = value.clone();
    }
    found
}

/// A binding whose bound records are `paths`.
fn binding_of(paths: &[&str]) -> Binding {
    Binding {
        digest: "sha256:a".to_owned(),
        question: None,
        bound: (paths.iter())
            .map(|path| Bound {
                path: (*path).to_owned(),
                digest: "sha256:b".to_owned(),
            })
            .collect(),
    }
}

/// Reviews sec-k and sec-l: the Touch ID statement of `changes.approve`
/// shows the plan, the chosen option's text and the paths it binds, but no
/// `clears` entry and no difference id. So it refuses an answer whose
/// option clears a difference, or names in `refs` a record the statement
/// does not list among its bound records; the option that only approves
/// the plan, or whose refs the statement lists, is asked.
#[test]
fn approve_refuses_an_option_whose_typed_fields_its_statement_does_not_show_and_asks_its_twin() {
    let data = "/changes/t/understanding/data";
    let clearing = carrying(&json!({
        "clears": [{"conformance": "/changes/t/conformance/1", "difference": "graph"}],
    }));
    let bound = binding_of(&["/changes/t/conformance/1"]);
    let refused = unshown(&clearing, "/a/1", Some(&bound)).unwrap_err();
    assert_eq!(refused.code, "changes::approve::unshown");
    let concerning = carrying(&json!({"refs": [data]}));
    for binding in [None, Some(binding_of(&[]))] {
        let refused = unshown(&concerning, "/a/1", binding.as_ref()).unwrap_err();
        assert_eq!(refused.code, "changes::approve::unshown");
    }
    assert!(unshown(&concerning, "/a/1", Some(&binding_of(&[data]))).is_ok());
    assert!(unshown(&observed(PATH), "/a/1", None).is_ok());
}

/// A file plan's Touch ID title is the heading of the file's text, while
/// the digest still covers the record and its note; with no heading to
/// read, the title is the change's.
#[test]
fn a_file_plan_is_titled_by_its_files_heading_and_digested_by_its_record_and_note() {
    let record = json!({"text": "/changes/t/plans/1.md", "file": {"path": "/x/p.md", "blob": "ab".repeat(20)}});
    let titled = content_of(&observed(PATH), record.clone(), "note", "# From the file\n");
    assert_eq!(titled.title, "From the file");
    let plain = content_of(&observed(PATH), record, "note", "note");
    assert_eq!(plain.title, "T");
    assert_eq!(titled.digest, plain.digest);
}
