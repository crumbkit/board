//! A round names at most 20 answers and decisions, the same list asks at
//! the same path, and an item covers its record only while the round is
//! approved and the record keeps the content the round names in the board
//! the round names. Each refusal has an admitted twin.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use board_model::{Code, Effect, Fields, LogicalPath, Refusal};
use board_ops::{
    Absent, DecideReport, Elsewhere, GetReport, Limit, MountError, MountUpdateReport, PutError,
    PutReport, QueryError, QueryReport, ReadError, RefsError, RefsReport, Settings, Shown,
    SyncError, Synced, Variables,
};
use board_plugin::{CallReport, Target};
use serde_json::{Map, Value, json};

use super::*;
use crate::gates::Approval;

const ROOT: &str = "/boards/here";
const ANSWER: &str = "/projects/a/answers/1";

fn body(value: &Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn answered() -> Map<String, Value> {
    body(&json!({"$type": ANSWER_TYPE, "question": "/q/1", "choice": "approve"}))
}

/// The round item for `path` in the board at `root` with `content`.
fn item(root: &str, path: &str, content: &Map<String, Value>) -> Item {
    Item {
        board: root.to_owned(),
        path: path.to_owned(),
        kind: ANSWER_TYPE.to_owned(),
        digest: digest(content),
        line: "Approve? / chose: Approve it.".to_owned(),
    }
}

#[test]
fn an_empty_list_and_one_over_twenty_refuse_and_twenty_with_repeats_are_admitted() {
    assert_eq!(
        checked(Vec::new()).unwrap_err().code,
        "changes::round::empty"
    );
    let many: Vec<String> = (0..=MOST).map(|n| format!("/a/{n}")).collect();
    assert_eq!(
        checked(many.clone()).unwrap_err().code,
        "changes::round::too_many"
    );
    let mut twenty = many[..MOST].to_vec();
    twenty.push("/a/0/".to_owned());
    assert_eq!(checked(twenty).unwrap().len(), MOST);
}

#[test]
fn the_same_list_asks_at_the_same_path_and_another_list_at_another() {
    let one = [item(ROOT, ANSWER, &answered())];
    let (at, _) = asked(&one);
    assert_eq!(asked(&one).0, at);
    assert!(at.starts_with("/rounds/"), "{at}");
    let other = [item(ROOT, "/projects/a/answers/2", &answered())];
    assert_ne!(asked(&other).0, at);
}

#[test]
fn an_item_covers_its_record_only_with_the_same_content_in_the_same_board() {
    let content = answered();
    let items = [item(ROOT, ANSWER, &content)];
    let candidates = [(ANSWER, &content)];
    assert_eq!(matching(&items, ROOT, &candidates), vec![ANSWER.to_owned()]);
    let mut edited = content.clone();
    edited.insert("words".to_owned(), json!("Changed after the round."));
    assert_eq!(
        matching(&items, ROOT, &[(ANSWER, &edited)]),
        Vec::<String>::new()
    );
    assert_eq!(
        matching(&items, "/boards/other", &candidates),
        Vec::<String>::new()
    );
}

#[test]
fn a_decisions_line_is_its_text_and_an_answers_names_the_question_and_the_chosen_option() {
    let decision = body(&json!({"decision": "Ship   it."}));
    assert_eq!(line_of(DECISION_TYPE, &decision, None), "Ship it.");
    let question = body(&json!({
        "question": "Approve?", "options": [{"id": "approve", "text": "Approve it."}],
    }));
    let answer = body(&json!({"choice": "approve", "words": "Yes."}));
    assert_eq!(
        line_of(ANSWER_TYPE, &answer, Some(&question)),
        "Approve? / chose: Approve it. / Yes."
    );
}

/// How the owner answered a round in the fake personal board.
#[derive(Clone, Copy)]
enum Answer {
    Approved,
    Refused,
    Pending,
}

/// A personal board holding one answered round of `items`, which the
/// owner answered as `answer`, or no personal board.
#[derive(Clone)]
struct Owner {
    personal: bool,
    items: Vec<Item>,
    answer: Answer,
    settings: Settings,
}

impl Owner {
    fn new(items: Vec<Item>, answer: Answer) -> Self {
        Self {
            personal: true,
            items,
            answer,
            settings: Settings {
                now: SystemTime::UNIX_EPOCH,
                day_start: None,
                utc_offset: 0,
                caller: None,
                environment: Variables::default(),
                cache_home: None,
            },
        }
    }

    /// The round's effect as Board keeps it under `/effects/answered/`.
    fn effect(&self) -> Effect {
        let (at, shown) = asked(&self.items);
        let Shown::Record(bytes) = shown else {
            unreachable!("a round shows a record")
        };
        let record: Value = serde_json::from_slice(&bytes).unwrap();
        Effect::new(
            "/boards/personal".to_owned(),
            PLUGIN.parse().unwrap(),
            ROUND.to_owned(),
            at,
        )
        .showing(Some(record), None)
    }

    fn covered(&self, root: &str, candidates: &[(&str, &Map<String, Value>)]) -> BTreeSet<String> {
        Rounds::read(self).unwrap().cover(root, candidates).unwrap()
    }
}

impl Host for Owner {
    fn query(&self, sql: &str, _limit: Limit) -> Result<QueryReport, QueryError> {
        assert!(sql.contains("changes.round"), "{sql}");
        let effect = self.effect();
        let logical = format!("/effects/answered/{}", effect.id());
        let row = vec![
            json!(logical),
            json!(serde_json::to_string(&effect).unwrap()),
        ];
        Ok(QueryReport {
            columns: Vec::new(),
            rows: vec![row],
            truncated: false,
            over_budget: false,
            memory: None,
        })
    }

    fn refs(
        &self,
        _paths: &[LogicalPath],
        _absent: Absent,
        _fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        unreachable!("reading rounds resolves nothing")
    }

    fn get_each(
        &self,
        _paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        unreachable!("reading rounds reads no files")
    }

    fn put(&self, _lines: &[Value]) -> Result<PutReport, PutError> {
        unreachable!("reading rounds writes nothing")
    }

    fn call(&self, _target: &Target, _input: &Value) -> Result<CallReport, Box<Refusal>> {
        unreachable!("reading rounds calls no plugin")
    }

    fn board(&self, _elsewhere: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>> {
        if !self.personal {
            let refusal = Refusal::new(Code::SettingsNoPersonal, "none", &Fields::default());
            return Err(Box::new(refusal));
        }
        Ok(Box::new(self.clone()))
    }

    fn decide(
        &self,
        _capability: &str,
        _path: &LogicalPath,
        _shown: Option<&Shown>,
    ) -> Result<DecideReport, Box<Refusal>> {
        unreachable!("reading rounds asks the owner nothing")
    }

    /// The owner's answer to the round, which only the round's own path and
    /// content answer.
    fn decided(
        &self,
        capability: &str,
        path: &LogicalPath,
        shown: Option<&Shown>,
    ) -> Result<Option<DecideReport>, Box<Refusal>> {
        let (at, own) = asked(&self.items);
        let (Some(Shown::Record(given)), Shown::Record(own)) = (shown, own) else {
            return Ok(None);
        };
        let given: Value = serde_json::from_slice(given).unwrap();
        let own: Value = serde_json::from_slice(&own).unwrap();
        if capability != ROUND || path.to_string() != at || given != own {
            return Ok(None);
        }
        match self.answer {
            Answer::Approved => Ok(Some(DecideReport {
                capability: capability.to_owned(),
                path: path.clone(),
                effect: None,
            })),
            Answer::Pending => Ok(None),
            Answer::Refused => Err(Box::new(Refusal::new(
                Code::SettingsRefused,
                "refused",
                &Fields::default(),
            ))),
        }
    }

    fn sync(&self, _push: bool, _deadline: Duration) -> Result<Synced, SyncError> {
        unreachable!("reading rounds syncs nothing")
    }

    fn mount_update(
        &self,
        _path: &LogicalPath,
        _deadline: Duration,
    ) -> Result<MountUpdateReport, MountError> {
        unreachable!("reading rounds updates no mount")
    }

    fn settings(&self) -> &Settings {
        &self.settings
    }
}

#[test]
fn an_approved_round_covers_its_items_and_a_pending_or_refused_one_covers_nothing() {
    let content = answered();
    let candidates = [(ANSWER, &content)];
    let items = || vec![item(ROOT, ANSWER, &content)];
    let approved = Owner::new(items(), Answer::Approved);
    assert_eq!(
        approved.covered(ROOT, &candidates),
        BTreeSet::from([ANSWER.to_owned()])
    );
    for answer in [Answer::Pending, Answer::Refused] {
        assert!(
            Owner::new(items(), answer)
                .covered(ROOT, &candidates)
                .is_empty()
        );
    }
}

#[test]
fn an_approved_round_covers_nothing_once_its_record_changes_or_in_another_board() {
    let content = answered();
    let owner = Owner::new(vec![item(ROOT, ANSWER, &content)], Answer::Approved);
    let mut edited = content.clone();
    edited.insert("choice".to_owned(), json!("b"));
    assert!(owner.covered(ROOT, &[(ANSWER, &edited)]).is_empty());
    assert!(
        owner
            .covered("/boards/other", &[(ANSWER, &content)])
            .is_empty()
    );
    assert_eq!(owner.covered(ROOT, &[(ANSWER, &content)]).len(), 1);
}

#[test]
fn with_no_personal_board_no_round_covers_anything() {
    let content = answered();
    let mut owner = Owner::new(vec![item(ROOT, ANSWER, &content)], Answer::Approved);
    owner.personal = false;
    assert!(owner.covered(ROOT, &[(ANSWER, &content)]).is_empty());
}

#[test]
fn a_signed_approve_covers_the_answer_it_followed_and_no_approval_covers_none() {
    let signed = Approval::Signed {
        revision: "/changes/t/plans/1".to_owned(),
        answer: ANSWER.to_owned(),
    };
    assert_eq!(approved(&signed), Some(ANSWER.to_owned()));
    assert_eq!(approved(&Approval::None), None);
}
