//! A round names at most 20 answers and decisions, the same list asks at
//! the same path, and an item covers its record only while the round is
//! approved, the record and an answer's question keep the content the round
//! names in the board the round names, and every item the round names,
//! rebuilt from the current records, is the one the owner was shown. Each
//! refusal has an admitted twin.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use board_model::{Code, Effect, Fields, LogicalPath, Refusal};
use board_ops::{
    Absent, DecideReport, Elsewhere, GetReport, Limit, MountError, MountUpdateReport, PutError,
    PutReport, QueryError, QueryReport, ReadError, RefsError, RefsReport, Settings, Shown,
    SyncError, Synced, Variables,
};
use board_plugin::{CallReport, Target};
use board_tree::ResolveError;
use serde_json::{Map, Value, json};

use super::cover::{Candidate, Covered};
use super::*;
use crate::gates::Approval;
use crate::gates::kinds::QUESTION_TYPE;

const ROOT: &str = "/boards/here";
const ANSWER: &str = "/projects/a/answers/1";
const QUESTION: &str = "/projects/a/questions/1";

fn body(value: &Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn answered() -> Map<String, Value> {
    body(&json!({"$type": ANSWER_TYPE, "question": QUESTION, "choice": "approve"}))
}

/// The approval question [`answered`] answers, blocking `blocks`, whose
/// `approve` option says `approve`.
fn question(blocks: &str, approve: &str) -> Map<String, Value> {
    body(&json!({
        "$type": QUESTION_TYPE, "question": "Approve?", "blocks": blocks,
        "options": [{"id": "approve", "text": approve}, {"id": "b", "text": "Hold."}],
    }))
}

fn asked_t() -> Map<String, Value> {
    question(
        "/changes/t",
        "Approve /changes/t as planned in /changes/t/plans/1.",
    )
}

/// The round item `built` gives the answer at `path` in the board at `root`
/// with `content`, answering `asked`.
fn item(root: &str, path: &str, content: &Map<String, Value>, asked: &Map<String, Value>) -> Item {
    Item {
        board: root.to_owned(),
        path: path.to_owned(),
        kind: ANSWER_TYPE.to_owned(),
        digest: digest(content),
        question: Some(digest(asked)),
        chosen: item::chosen(content, Some(asked)).map(str::to_owned),
        line: line_of(ANSWER_TYPE, content, Some(asked)),
    }
}

/// The candidate at `path` of this board, at `root`, answering `asked`.
fn candidate<'a>(
    root: &str,
    path: &'a str,
    content: &'a Map<String, Value>,
    asked: Option<&'a Map<String, Value>>,
) -> Candidate<'a> {
    Candidate {
        path,
        place: Place {
            root: root.to_owned(),
            inner: path.to_owned(),
            own: true,
        },
        body: content,
        question: asked,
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
    let one = [item(ROOT, ANSWER, &answered(), &asked_t())];
    let (at, _) = asked(&one);
    assert_eq!(asked(&one).0, at);
    assert!(at.starts_with("/rounds/"), "{at}");
    let other = [item(ROOT, "/projects/a/answers/2", &answered(), &asked_t())];
    assert_ne!(asked(&other).0, at);
}

#[test]
fn an_item_covers_its_record_only_with_the_same_content_in_the_same_board() {
    let (content, asked) = (answered(), asked_t());
    let items = [item(ROOT, ANSWER, &content, &asked)];
    let same = [candidate(ROOT, ANSWER, &content, Some(&asked))];
    assert_eq!(matching(&items, &same), vec![ANSWER.to_owned()]);
    let mut edited = content.clone();
    edited.insert("words".to_owned(), json!("Changed after the round."));
    let edits = [candidate(ROOT, ANSWER, &edited, Some(&asked))];
    assert_eq!(matching(&items, &edits), Vec::<String>::new());
    let elsewhere = [candidate("/boards/other", ANSWER, &content, Some(&asked))];
    assert_eq!(matching(&items, &elsewhere), Vec::<String>::new());
}

/// The reviews' replay: the answer is unchanged, but its question now
/// blocks another change, or its option names a later plan revision or a
/// waiver. The item binds the question's digest and the chosen text, so
/// none of these matches; the question as signed does.
#[test]
fn an_item_stops_covering_its_answer_once_the_question_it_answers_is_rewritten() {
    let (content, asked) = (answered(), asked_t());
    let items = [item(ROOT, ANSWER, &content, &asked)];
    let rewritten = [
        question(
            "/changes/u",
            "Approve /changes/u as planned in /changes/u/plans/1.",
        ),
        question(
            "/changes/t",
            "Approve /changes/t as planned in /changes/t/plans/2.",
        ),
        question("/changes/t", "Waive /changes/t#owner-approval."),
    ];
    for each in &rewritten {
        let found = [candidate(ROOT, ANSWER, &content, Some(each))];
        assert_eq!(matching(&items, &found), Vec::<String>::new(), "{each:?}");
    }
    let unread = [candidate(ROOT, ANSWER, &content, None)];
    assert_eq!(matching(&items, &unread), Vec::<String>::new());
    let signed = [candidate(ROOT, ANSWER, &content, Some(&asked))];
    assert_eq!(matching(&items, &signed), vec![ANSWER.to_owned()]);
}

/// A record reached through a mount is matched where it lives: the
/// mounted board's root and its path there, as `changes round` names it.
#[test]
fn an_item_naming_a_mounted_boards_record_covers_it_when_read_through_the_mount() {
    let decision = body(&json!({"$type": DECISION_TYPE, "decision": "Ship it."}));
    let item = Item {
        board: "/boards/team".to_owned(),
        path: "/projects/v/decisions/1".to_owned(),
        kind: DECISION_TYPE.to_owned(),
        digest: digest(&decision),
        question: None,
        chosen: None,
        line: line_of(DECISION_TYPE, &decision, None),
    };
    let through = |root: &str, inner: &str| Candidate {
        path: "/repos/team/projects/v/decisions/1",
        place: Place {
            root: root.to_owned(),
            inner: inner.to_owned(),
            own: false,
        },
        body: &decision,
        question: None,
    };
    let items = [item];
    assert_eq!(
        matching(
            &items,
            &[through("/boards/team", "/projects/v/decisions/1")]
        ),
        vec!["/repos/team/projects/v/decisions/1".to_owned()]
    );
    assert_eq!(
        matching(
            &items,
            &[through(ROOT, "/repos/team/projects/v/decisions/1")]
        ),
        Vec::<String>::new()
    );
}

#[test]
fn a_decisions_line_shows_what_it_decides_and_its_refs_and_an_answers_the_chosen_option() {
    let decision = body(&json!({
        "decision": "Ship   it.", "decides": "/changes/t/plans/1", "refs": ["/changes/t"],
    }));
    assert_eq!(
        line_of(DECISION_TYPE, &decision, None),
        "decides: /changes/t/plans/1 / refs: /changes/t / decision: Ship it."
    );
    let asked = body(&json!({
        "question": "Approve?", "options": [{"id": "approve", "text": "Approve it."}],
    }));
    let answer = body(&json!({"choice": "approve", "words": "Yes."}));
    assert_eq!(
        line_of(ANSWER_TYPE, &answer, Some(&asked)),
        "chose: Approve it. / words: Yes. / asked: Approve?"
    );
}

/// A 250-character question is cut, and the chosen option, which the
/// owner signs, is shown whole however long it is.
#[test]
fn a_long_question_is_cut_and_the_chosen_option_is_never_cut() {
    let long = "q".repeat(250);
    let option = format!(
        "Approve /changes/t as planned in /changes/t/plans/1. {}",
        "o".repeat(200)
    );
    let asked = body(&json!({"question": long, "options": [{"id": "approve", "text": option}]}));
    let answer = body(&json!({"choice": "approve"}));
    let line = line_of(ANSWER_TYPE, &answer, Some(&asked));
    assert!(
        line.starts_with(&format!("chose: {option} / asked: q")),
        "{line}"
    );
    assert!(line.ends_with('…'), "{line}");
    let short =
        body(&json!({"question": "Approve?", "options": [{"id": "approve", "text": option}]}));
    let whole = line_of(ANSWER_TYPE, &answer, Some(&short));
    assert_eq!(whole, format!("chose: {option} / asked: Approve?"));
}

/// How the owner answered a round in the fake personal board.
#[derive(Clone, Copy)]
enum Answer {
    Approved,
    Refused,
    Pending,
    /// Board cannot confirm the signature, as after a key rotation.
    Unverified,
}

/// One answered round in the fake personal board: its items, the owner's
/// answer, and the path it is kept at when that is not the one its items
/// give.
#[derive(Clone)]
struct Asked {
    items: Vec<Item>,
    answer: Answer,
    at: Option<String>,
}

impl Asked {
    fn at(&self) -> String {
        (self.at.clone()).unwrap_or_else(|| asked(&self.items).0)
    }

    /// The round's effect as Board keeps it under `/effects/answered/`.
    fn effect(&self) -> Effect {
        let (_, shown) = asked(&self.items);
        let Shown::Record(bytes) = shown else {
            unreachable!("a round shows a record")
        };
        let record: Value = serde_json::from_slice(&bytes).unwrap();
        Effect::new(
            "/boards/personal".to_owned(),
            PLUGIN.parse().unwrap(),
            ROUND.to_owned(),
            self.at(),
        )
        .showing(Some(record), None)
    }
}

/// A personal board holding answered rounds and the records the rounds
/// name, which is also the board the change is read in, or no personal
/// board.
#[derive(Clone)]
struct Owner {
    personal: bool,
    rounds: Vec<Asked>,
    records: Vec<(String, String, Map<String, Value>)>,
    settings: Settings,
}

impl Owner {
    /// The board holding [`answered`] and `asked` at their paths, with one
    /// round of `items` the owner answered as `answer`.
    fn new(items: Vec<Item>, answer: Answer) -> Self {
        Self {
            personal: true,
            rounds: vec![Asked {
                items,
                answer,
                at: None,
            }],
            records: vec![
                (ANSWER.to_owned(), ANSWER_TYPE.to_owned(), answered()),
                (QUESTION.to_owned(), QUESTION_TYPE.to_owned(), asked_t()),
            ],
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

    /// Replaces the record at `path` with `content`.
    fn holding(mut self, path: &str, content: &Map<String, Value>) -> Self {
        for each in &mut self.records {
            if each.0 == path {
                each.2 = content.clone();
            }
        }
        self
    }

    fn cover(&self, candidates: &[Candidate]) -> Covered {
        Rounds::read(self).unwrap().cover(self, ROOT, candidates)
    }

    /// What the rounds cover of [`ANSWER`] as it is held now, with its
    /// question as it is held now.
    fn covered(&self) -> BTreeSet<String> {
        let content = self.held(ANSWER);
        let asked = self.held(QUESTION);
        self.cover(&[candidate(ROOT, ANSWER, &content, Some(&asked))])
            .paths
    }

    fn held(&self, path: &str) -> Map<String, Value> {
        (self.records.iter().find(|each| each.0 == path))
            .unwrap()
            .2
            .clone()
    }
}

impl Host for Owner {
    fn query(&self, sql: &str, _limit: Limit) -> Result<QueryReport, QueryError> {
        let rows = if sql.contains("changes.round") {
            (self.rounds.iter())
                .map(|round| {
                    let effect = round.effect();
                    let logical = format!("/effects/answered/{}", effect.id());
                    vec![
                        json!(logical),
                        json!(serde_json::to_string(&effect).unwrap()),
                    ]
                })
                .collect()
        } else {
            (self.records.iter())
                .filter(|(path, _, _)| sql.contains(&format!("'{path}'")))
                .map(|(path, kind, body)| {
                    let body = serde_json::to_string(body).unwrap();
                    vec![json!(path), json!(kind), Value::Null, json!(body)]
                })
                .collect()
        };
        Ok(QueryReport {
            columns: Vec::new(),
            rows,
            truncated: false,
            over_budget: false,
            memory: None,
        })
    }

    fn refs(
        &self,
        paths: &[LogicalPath],
        _absent: Absent,
        _fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        Ok((paths.iter())
            .map(|path| {
                let source = ResolveError::not_found(path, LogicalPath::root());
                Err(RefsError::Read {
                    source: ReadError::Resolve { source },
                })
            })
            .collect())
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

    /// The owner's answer to the round asked at `path` with `shown`.
    fn decided(
        &self,
        capability: &str,
        path: &LogicalPath,
        shown: Option<&Shown>,
    ) -> Result<Option<DecideReport>, Box<Refusal>> {
        let Some(Shown::Record(given)) = shown else {
            return Ok(None);
        };
        let given: Value = serde_json::from_slice(given).unwrap();
        let found = self.rounds.iter().find(|round| {
            let Shown::Record(own) = asked(&round.items).1 else {
                return false;
            };
            let own: Value = serde_json::from_slice(&own).unwrap();
            capability == ROUND && path.to_string() == round.at() && given == own
        });
        let Some(round) = found else {
            return Ok(None);
        };
        let refused = |code| Err(Box::new(Refusal::new(code, "no", &Fields::default())));
        match round.answer {
            Answer::Approved => Ok(Some(DecideReport {
                capability: capability.to_owned(),
                path: path.clone(),
                effect: None,
            })),
            Answer::Pending => Ok(None),
            Answer::Refused => refused(Code::SettingsRefused),
            Answer::Unverified => refused(Code::SettingsUnsigned),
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

fn true_items() -> Vec<Item> {
    vec![item(ROOT, ANSWER, &answered(), &asked_t())]
}

#[test]
fn an_approved_round_covers_its_items_and_a_pending_or_refused_one_covers_nothing() {
    let approved = Owner::new(true_items(), Answer::Approved);
    assert_eq!(approved.covered(), BTreeSet::from([ANSWER.to_owned()]));
    for answer in [Answer::Pending, Answer::Refused] {
        assert!(Owner::new(true_items(), answer).covered().is_empty());
    }
}

#[test]
fn an_approved_round_covers_nothing_once_its_record_or_question_changes() {
    let mut edited = answered();
    edited.insert("words".to_owned(), json!("Changed."));
    let owner = Owner::new(true_items(), Answer::Approved);
    assert!(owner.clone().holding(ANSWER, &edited).covered().is_empty());
    let retargeted = question(
        "/changes/u",
        "Approve /changes/u as planned in /changes/u/plans/1.",
    );
    let moved = owner.clone().holding(QUESTION, &retargeted);
    assert!(moved.covered().is_empty());
    let Covered { skipped, .. } = {
        let content = answered();
        let asked = moved.held(QUESTION);
        moved.cover(&[candidate(ROOT, ANSWER, &content, Some(&asked))])
    };
    assert!(skipped.is_empty(), "an edit is not a fault: {skipped:?}");
    assert_eq!(owner.covered().len(), 1);
}

#[test]
fn with_no_personal_board_no_round_covers_anything() {
    let mut owner = Owner::new(true_items(), Answer::Approved);
    owner.personal = false;
    assert!(owner.covered().is_empty());
}

/// The reviews' hand-written round: an agent writes the pending effect
/// itself with 21 items. It counts for nothing and the detail names it; a
/// round of 20 true items counts.
#[test]
fn a_hand_written_round_of_twenty_one_items_covers_nothing_and_one_of_twenty_covers() {
    let filler = |n: usize| {
        let mut each = item(
            ROOT,
            &format!("/projects/a/answers/x{n}"),
            &answered(),
            &asked_t(),
        );
        each.digest = format!("sha256:{n:064}");
        each
    };
    let mut over = true_items();
    over.extend((1..=MOST).map(filler));
    let owner = Owner::new(over, Answer::Approved);
    let content = answered();
    let asked = asked_t();
    let covered = owner.cover(&[candidate(ROOT, ANSWER, &content, Some(&asked))]);
    assert!(covered.paths.is_empty());
    assert!(
        covered.skipped[0].contains("names 21 items"),
        "{:?}",
        covered.skipped
    );
    let mut twenty = true_items();
    twenty.extend((1..MOST).map(filler));
    let mut owner = Owner::new(twenty, Answer::Approved);
    for n in 1..MOST {
        let path = format!("/projects/a/answers/x{n}");
        owner
            .records
            .push((path, ANSWER_TYPE.to_owned(), answered()));
    }
    // The filler items' digests are false, so the round is stale, and an
    // honest twenty-item round of true items counts.
    assert!(owner.covered().is_empty());
    let honest: Vec<Item> = (owner.records.iter())
        .filter(|(_, kind, _)| kind == ANSWER_TYPE)
        .map(|(path, _, content)| item(ROOT, path, content, &asked_t()))
        .collect();
    assert_eq!(honest.len(), MOST);
    owner.rounds = vec![Asked {
        items: honest,
        answer: Answer::Approved,
        at: None,
    }];
    assert_eq!(owner.covered(), BTreeSet::from([ANSWER.to_owned()]));
}

/// A round whose line is not the one its record gives, as an agent shows
/// the owner "Order lunch" for an approval, counts for nothing, and the
/// detail says so; its twin with the true line counts.
#[test]
fn a_round_with_a_false_line_covers_nothing_and_one_with_the_true_line_covers() {
    let mut items = true_items();
    items[0].line = "Order lunch / chose: sandwiches".to_owned();
    let owner = Owner::new(items, Answer::Approved);
    let content = answered();
    let asked = asked_t();
    let covered = owner.cover(&[candidate(ROOT, ANSWER, &content, Some(&asked))]);
    assert!(covered.paths.is_empty());
    assert!(
        covered.skipped[0].contains("shows a line"),
        "{:?}",
        covered.skipped
    );
    assert_eq!(
        Owner::new(true_items(), Answer::Approved).covered().len(),
        1
    );
}

/// A round kept at a path its items do not give, which `changes round`
/// never asks, counts for nothing.
#[test]
fn a_round_kept_at_another_path_covers_nothing() {
    let mut owner = Owner::new(true_items(), Answer::Approved);
    owner.rounds[0].at = Some("/rounds/anything-i-like".to_owned());
    assert!(owner.covered().is_empty());
}

/// One round whose signature Board cannot confirm is passed over and
/// named, and another approved round still covers its items.
#[test]
fn a_round_board_cannot_confirm_is_skipped_and_the_others_still_count() {
    let mut owner = Owner::new(true_items(), Answer::Unverified);
    let content = answered();
    let asked = asked_t();
    let alone = owner.cover(&[candidate(ROOT, ANSWER, &content, Some(&asked))]);
    assert!(alone.paths.is_empty());
    assert!(
        alone.skipped[0].contains("could not be confirmed"),
        "{:?}",
        alone.skipped
    );
    let decision = body(&json!({"$type": DECISION_TYPE, "decision": "Ship it."}));
    owner.records.push((
        "/d/1".to_owned(),
        DECISION_TYPE.to_owned(),
        decision.clone(),
    ));
    let signed = Item {
        board: ROOT.to_owned(),
        path: "/d/1".to_owned(),
        kind: DECISION_TYPE.to_owned(),
        digest: digest(&decision),
        question: None,
        chosen: None,
        line: line_of(DECISION_TYPE, &decision, None),
    };
    owner.rounds.push(Asked {
        items: vec![signed],
        answer: Answer::Approved,
        at: None,
    });
    let both = owner.cover(&[
        candidate(ROOT, ANSWER, &content, Some(&asked)),
        candidate(ROOT, "/d/1", &decision, None),
    ]);
    assert_eq!(both.paths, BTreeSet::from(["/d/1".to_owned()]));
    assert_eq!(both.skipped.len(), 1, "{:?}", both.skipped);
}

#[test]
fn a_signed_approve_covers_the_answer_it_bound_and_no_approval_covers_none() {
    let signed = Approval::Signed {
        revision: "/changes/t/plans/1".to_owned(),
        answer: Some(ANSWER.to_owned()),
    };
    assert_eq!(approved(&signed), Some(ANSWER.to_owned()));
    let before_rounds = Approval::Signed {
        revision: "/changes/t/plans/1".to_owned(),
        answer: None,
    };
    assert_eq!(approved(&before_rounds), None);
    assert_eq!(approved(&Approval::None), None);
}
