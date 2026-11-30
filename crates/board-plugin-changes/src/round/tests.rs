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

/// A `plans/question/v2` blocking `/changes/t` whose `approve` option
/// carries the typed `fields`.
fn typed(fields: &Value) -> Map<String, Value> {
    let mut option = json!({"id": "approve", "text": "Approve the plan."});
    for (key, value) in fields.as_object().unwrap() {
        option[key] = value.clone();
    }
    body(&json!({
        "$type": "plans/question/v2", "question": "Approve?", "blocks": "/changes/t",
        "options": [option, {"id": "b", "text": "Hold."}],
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
        question_path: (content.get("question").and_then(Value::as_str)).map(str::to_owned),
        chosen: item::chosen(content, Some(asked)).map(str::to_owned),
        line: line_of(ANSWER_TYPE, content, Some(asked)).unwrap(),
        bound: Vec::new(),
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
    assert_eq!(matched(&items, &same), vec![ANSWER.to_owned()]);
    let mut edited = content.clone();
    edited.insert("words".to_owned(), json!("Changed after the round."));
    let edits = [candidate(ROOT, ANSWER, &edited, Some(&asked))];
    assert_eq!(matched(&items, &edits), Vec::<String>::new());
    let elsewhere = [candidate("/boards/other", ANSWER, &content, Some(&asked))];
    assert_eq!(matched(&items, &elsewhere), Vec::<String>::new());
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
        assert_eq!(matched(&items, &found), Vec::<String>::new(), "{each:?}");
    }
    let unread = [candidate(ROOT, ANSWER, &content, None)];
    assert_eq!(matched(&items, &unread), Vec::<String>::new());
    let signed = [candidate(ROOT, ANSWER, &content, Some(&asked))];
    assert_eq!(matched(&items, &signed), vec![ANSWER.to_owned()]);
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
        question_path: None,
        chosen: None,
        line: line_of(DECISION_TYPE, &decision, None).unwrap(),
        bound: Vec::new(),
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
        matched(
            &items,
            &[through("/boards/team", "/projects/v/decisions/1")]
        ),
        vec!["/repos/team/projects/v/decisions/1".to_owned()]
    );
    assert_eq!(
        matched(
            &items,
            &[through(ROOT, "/repos/team/projects/v/decisions/1")]
        ),
        Vec::<String>::new()
    );
}

#[test]
fn a_decisions_line_shows_what_it_decides_its_refs_and_urls_and_an_answers_the_chosen_option() {
    let decision = body(&json!({
        "decision": "Ship   it.", "decides": "/changes/t/plans/1", "refs": ["/changes/t"],
        "urls": ["https://example.test/m1", "/artifacts/m2"],
    }));
    assert_eq!(
        line_of(DECISION_TYPE, &decision, None).unwrap(),
        "decides: /changes/t/plans/1 / refs: /changes/t / urls: https://example.test/m1, \
         /artifacts/m2 / decision: Ship it."
    );
    let asked = body(&json!({
        "question": "Approve?", "blocks": "/changes/t",
        "options": [{"id": "approve", "text": "Approve it."}],
    }));
    let answer = body(&json!({"choice": "approve", "words": "Yes."}));
    assert_eq!(
        line_of(ANSWER_TYPE, &answer, Some(&asked)).unwrap(),
        "chose [approve]: Approve it. / words: Yes. / blocks: /changes/t / asked: Approve?"
    );
}

/// A question longer than a line is cut, and the chosen option, which
/// the owner signs, is shown whole up to the limit of a part.
#[test]
fn a_long_question_is_cut_and_the_chosen_option_is_never_cut() {
    let long = "q".repeat(item::LINE + 10);
    let option = format!(
        "Approve /changes/t as planned in /changes/t/plans/1. {}",
        "o".repeat(200)
    );
    let asked = body(&json!({"question": long, "options": [{"id": "approve", "text": option}]}));
    let answer = body(&json!({"choice": "approve"}));
    let line = line_of(ANSWER_TYPE, &answer, Some(&asked)).unwrap();
    assert!(
        line.starts_with(&format!("chose [approve]: {option} / asked: q")),
        "{line}"
    );
    assert!(line.ends_with('…'), "{line}");
    let short =
        body(&json!({"question": "Approve?", "options": [{"id": "approve", "text": option}]}));
    let whole = line_of(ANSWER_TYPE, &answer, Some(&short)).unwrap();
    assert_eq!(
        whole,
        format!("chose [approve]: {option} / asked: Approve?")
    );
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
    /// Files that hold text, such as a plan's `.md`, by path.
    files: Vec<(String, String)>,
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
            files: Vec::new(),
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

    /// The text of each file [`Owner::files`] holds; nothing is elsewhere.
    fn get_each(
        &self,
        paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        Ok((paths.iter())
            .map(|path| {
                let held = (self.files.iter()).find(|(each, _)| *each == path.to_string());
                let Some((_, text)) = held else {
                    let source = ResolveError::not_found(path, LogicalPath::root());
                    return Err(ReadError::Resolve { source });
                };
                let blob = board_model::ObjectId::from_hex(&"1".repeat(40)).unwrap();
                Ok(GetReport {
                    location: board_model::Location {
                        board: board_model::Board {
                            repository: ROOT.into(),
                            source: board_model::Source::WorkingTree,
                        },
                        path: path.to_string().trim_start_matches('/').to_owned(),
                        object: board_model::Object::Blob(blob),
                        pointers: Vec::new(),
                        follow: None,
                    },
                    display: path.clone(),
                    bytes: text.as_bytes().to_vec(),
                    record: Ok(json!({})),
                    id: None,
                })
            })
            .collect())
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

/// The items `built` gives for the paths `owner` holds now.
fn built_from(owner: &Owner, paths: &[&str]) -> Vec<Item> {
    (paths.iter())
        .map(|path| built(owner, ROOT, path).unwrap())
        .collect()
}

fn true_items() -> Vec<Item> {
    built_from(&Owner::new(Vec::new(), Answer::Approved), &[ANSWER])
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
    let short = body(&json!({"$type": DECISION_TYPE, "decision": "Ship."}));
    for n in 1..MOST {
        let path = format!("/projects/a/answers/x{n}");
        owner
            .records
            .push((path, DECISION_TYPE.to_owned(), short.clone()));
    }
    // The filler items' digests are false, so the round is stale, and an
    // honest twenty-item round of true items, short enough to read, counts.
    assert!(owner.covered().is_empty());
    let paths: Vec<String> = (owner.records.iter())
        .filter(|(_, kind, _)| kind == ANSWER_TYPE || kind == DECISION_TYPE)
        .map(|(path, _, _)| path.clone())
        .collect();
    let honest: Vec<Item> = (paths.iter())
        .map(|path| built(&owner, ROOT, path).unwrap())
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
    owner.rounds.push(Asked {
        items: built_from(&owner, &["/d/1"]),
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

/// The question [`answered`] answers, with options `first` and `second`
/// both of whose ids are `approve`, the first about lunch.
fn repeating(second: &str) -> Map<String, Value> {
    body(&json!({
        "$type": QUESTION_TYPE, "question": "Lunch?", "blocks": "/changes/t",
        "options": [
            {"id": "approve", "text": "Yes, order the sandwiches."},
            {"id": second, "text": "Approve /changes/t as planned in /changes/t/plans/1."},
        ],
    }))
}

/// Review D's high finding: a question whose two options share the id
/// `approve` builds no item, so `changes round` refuses it, and no round
/// item matches an answer to it; the same question with distinct ids
/// builds and matches.
#[test]
fn a_question_that_repeats_an_option_id_builds_and_matches_no_item_and_its_twin_does() {
    let owner = Owner::new(Vec::new(), Answer::Approved).holding(QUESTION, &repeating("approve"));
    assert_eq!(
        built(&owner, ROOT, ANSWER),
        Err(Unbuilt::RepeatedOption("approve".to_owned()))
    );
    let content = answered();
    let repeated = repeating("approve");
    let items = [item(ROOT, ANSWER, &content, &repeated)];
    let candidates = [candidate(ROOT, ANSWER, &content, Some(&repeated))];
    assert_eq!(matched(&items, &candidates), Vec::<String>::new());
    let distinct = repeating("other");
    let twin = Owner::new(Vec::new(), Answer::Approved).holding(QUESTION, &distinct);
    assert!(built(&twin, ROOT, ANSWER).is_ok());
    let items = [item(ROOT, ANSWER, &content, &distinct)];
    let candidates = [candidate(ROOT, ANSWER, &content, Some(&distinct))];
    assert_eq!(matched(&items, &candidates), vec![ANSWER.to_owned()]);
}

/// A decision at `/d/1` with `fields`, held beside the fixture records.
fn deciding(fields: &Value) -> Owner {
    let mut decision = json!({"$type": DECISION_TYPE, "decision": "Sign off the sheet."});
    for (key, value) in fields.as_object().unwrap() {
        decision[key] = value.clone();
    }
    let mut owner = Owner::new(Vec::new(), Answer::Approved);
    (owner.records).push(("/d/1".to_owned(), DECISION_TYPE.to_owned(), body(&decision)));
    owner
}

/// Review C's two probes: a decision whose mockup is named only in its
/// `urls` shows the mockup in its line, and one whose text names the
/// mockup after ten routine sentences shows the whole text. A decision
/// text over the limit of a part is refused, never cut.
#[test]
fn a_decisions_line_shows_its_urls_and_whole_text_and_one_too_long_to_show_is_refused() {
    let mockup = "https://example.test/artifact/m1";
    let urls = deciding(&json!({"urls": [mockup], "refs": []}));
    let [only] = built_from(&urls, &["/d/1"]).try_into().unwrap();
    assert_eq!(
        only.line,
        format!("urls: {mockup} / decision: Sign off the sheet.")
    );
    let routine = "The page lists each change with its phase. ".repeat(10);
    let text = format!("{routine}Agreed version 1795531196-2e27 of {mockup}.");
    let long = deciding(&json!({"decision": text}));
    let [whole] = built_from(&long, &["/d/1"]).try_into().unwrap();
    assert!(
        whole
            .line
            .ends_with(&format!("Agreed version 1795531196-2e27 of {mockup}.")),
        "{}",
        whole.line
    );
    let over = deciding(&json!({"decision": "word ".repeat(item::PART / 5 + 1)}));
    assert!(matches!(
        built(&over, ROOT, "/d/1"),
        Err(Unbuilt::TooLong { .. })
    ));
}

/// Each part of a line that is never cut has a limit: an option text,
/// words, a decision's decides and its refs one character over it are
/// refused, and the same at the limit are admitted.
#[test]
fn each_uncut_part_over_its_limit_is_refused_and_one_at_the_limit_is_admitted() {
    let at = "x".repeat(item::PART - "words: ".len());
    let over = format!("{at}x");
    let words = |words: &str| {
        let mut content = answered();
        content.insert("words".to_owned(), json!(words));
        line_of(ANSWER_TYPE, &content, Some(&asked_t()))
    };
    assert!(words(&at).is_ok());
    assert!(matches!(words(&over), Err(Unbuilt::TooLong { .. })));
    let option = |text: &str| {
        let asked = question("/changes/t", text);
        line_of(ANSWER_TYPE, &answered(), Some(&asked))
    };
    let at = "x".repeat(item::PART - "chose [approve]: ".len());
    assert!(option(&at).is_ok());
    assert!(matches!(
        option(&format!("{at}x")),
        Err(Unbuilt::TooLong { .. })
    ));
    for (key, label) in [("decides", "decides: "), ("refs", "refs: ")] {
        let at = "x".repeat(item::PART - label.len());
        let value = |text: String| {
            if key == "refs" {
                json!([text])
            } else {
                json!(text)
            }
        };
        let decision = |text: String| body(&json!({"decision": "Ship it.", key: value(text)}));
        assert!(
            line_of(DECISION_TYPE, &decision(at.clone()), None).is_ok(),
            "{key}"
        );
        assert!(
            matches!(
                line_of(DECISION_TYPE, &decision(format!("{at}x")), None),
                Err(Unbuilt::TooLong { .. })
            ),
            "{key}"
        );
    }
}

/// A round whose lines together pass the limit the owner can read is
/// refused, and one at the limit is admitted; a stored round over it
/// counts for nothing.
#[test]
fn a_round_whose_lines_pass_the_reading_limit_is_refused_and_one_at_it_is_admitted() {
    let with_line = |n: usize, chars: usize| {
        let mut each = item(ROOT, &format!("/a/{n}"), &answered(), &asked_t());
        each.line = "x".repeat(chars);
        each
    };
    let at: Vec<Item> = (0..10).map(|n| with_line(n, READ / 10)).collect();
    assert!(readable(&at).is_ok());
    let mut over = at.clone();
    over[0] = with_line(0, READ / 10 + 1);
    assert_eq!(
        readable(&over).unwrap_err().code,
        "changes::round::too_long"
    );
    let mut owner = Owner::new(over, Answer::Approved);
    owner.rounds[0].items.push(true_items().remove(0));
    let content = answered();
    let asked = asked_t();
    let covered = owner.cover(&[candidate(ROOT, ANSWER, &content, Some(&asked))]);
    assert!(covered.paths.is_empty());
    assert!(
        covered.skipped[0].contains("characters"),
        "{:?}",
        covered.skipped
    );
}

/// Review C's medium and review B's low finding: the round binds the
/// content of the understanding check a decision decides, so
/// rewriting it after the round voids the decision's cover; unchanged, or
/// with only a recheck added, it covers. The change record its refs also
/// name is not bound.
#[test]
fn a_decision_stops_counting_once_the_understanding_check_its_refs_name_is_rewritten() {
    let understood = "/changes/t/understanding/data";
    let check = body(
        &json!({"$type": "changes/understanding/v1", "change": "/changes/t", "subject": "data", "stores": "One row per run."}),
    );
    let mut owner = deciding(&json!({"decides": understood, "refs": ["/changes/t"]}));
    (owner.records).push((
        understood.to_owned(),
        "changes/understanding/v1".to_owned(),
        check.clone(),
    ));
    let items = built_from(&owner, &["/d/1"]);
    assert_eq!(
        items[0].bound,
        vec![Bound {
            path: understood.to_owned(),
            digest: digest(&check)
        }]
    );
    owner.rounds = vec![Asked {
        items,
        answer: Answer::Approved,
        at: None,
    }];
    let decision = owner.held("/d/1");
    let covered = |owner: &Owner| {
        owner
            .cover(&[candidate(ROOT, "/d/1", &decision, None)])
            .paths
    };
    assert_eq!(covered(&owner), BTreeSet::from(["/d/1".to_owned()]));
    let mut rechecked = check.clone();
    rechecked.insert(
        "rechecks".to_owned(),
        json!([{"question": "Q?", "answer": "A.", "design": "A.", "point": "p", "matches": true}]),
    );
    let later = owner.clone().holding(understood, &rechecked);
    assert_eq!(covered(&later), BTreeSet::from(["/d/1".to_owned()]));
    let mut rewritten = check.clone();
    rewritten.insert("stores".to_owned(), json!("Every viewer's name."));
    let after = owner.clone().holding(understood, &rewritten);
    assert!(covered(&after).is_empty());
}

/// The round binds each record an answer's chosen option names in its
/// `refs`, so an understanding check rewritten after the round voids the
/// answer's cover.
#[test]
fn an_answer_stops_counting_once_the_understanding_check_its_option_names_is_rewritten() {
    let understood = "/changes/t/understanding/data";
    let check = body(
        &json!({"$type": "changes/understanding/v1", "change": "/changes/t", "subject": "data", "stores": "One row per run."}),
    );
    let asked = typed(&json!({"refs": [understood]}));
    let mut owner = Owner::new(Vec::new(), Answer::Approved).holding(QUESTION, &asked);
    (owner.records).push((
        understood.to_owned(),
        "changes/understanding/v1".to_owned(),
        check.clone(),
    ));
    let items = built_from(&owner, &[ANSWER]);
    assert!(
        items[0].bound.contains(&Bound {
            path: understood.to_owned(),
            digest: digest(&check)
        }),
        "{:?}",
        items[0].bound
    );
    owner.rounds = vec![Asked {
        items,
        answer: Answer::Approved,
        at: None,
    }];
    assert_eq!(owner.covered(), BTreeSet::from([ANSWER.to_owned()]));
    let mut rewritten = check.clone();
    rewritten.insert("stores".to_owned(), json!("Every viewer's name."));
    assert!(owner.holding(understood, &rewritten).covered().is_empty());
}

const PLAN_PATH: &str = "/changes/t/plans/1";
const PLAN_TEXT: &str = "/changes/t/plans/1.md";

/// The plan revision an approving option's `approves` names, with its text.
fn plan_revision() -> Map<String, Value> {
    body(&json!({"$type": "changes/plan/v1", "text": PLAN_TEXT, "uses": []}))
}

/// The fixture board holding the plan revision at [`PLAN_PATH`] and its
/// text, and one approved round of what `built` gives for `paths` there.
fn approving(mut owner: Owner, paths: &[&str]) -> Owner {
    (owner.records).push((
        PLAN_PATH.to_owned(),
        "changes/plan/v1".to_owned(),
        plan_revision(),
    ));
    (owner.files).push((
        PLAN_TEXT.to_owned(),
        "## Outcome\n\nA suite stops.\n".to_owned(),
    ));
    owner.rounds = vec![Asked {
        items: built_from(&owner, paths),
        answer: Answer::Approved,
        at: None,
    }];
    owner
}

/// Both reviews' high finding: a round binds the plan revision an approving
/// answer's `approves` names, by its record and the SHA-256 of its text, so editing the
/// revision's text or record in place after the owner signs voids the
/// answer's cover; unedited, or with only a record attached to the
/// revision, it covers.
#[test]
fn an_answer_stops_counting_once_the_plan_revision_it_approves_is_edited_in_place() {
    let asked = typed(&json!({"approves": PLAN_PATH}));
    let owner = Owner::new(Vec::new(), Answer::Approved).holding(QUESTION, &asked);
    let owner = approving(owner, &[ANSWER]);
    let bound = &owner.rounds[0].items[0].bound;
    let paths: Vec<&str> = bound.iter().map(|each| each.path.as_str()).collect();
    assert_eq!(paths, [PLAN_PATH, PLAN_TEXT], "{bound:?}");
    assert_eq!(owner.covered(), BTreeSet::from([ANSWER.to_owned()]));
    let mut rewritten = owner.clone();
    rewritten.files[0].1 = "## Outcome\n\nA suite deletes every store it finds.\n".to_owned();
    assert!(rewritten.covered().is_empty());
    let mut repointed = plan_revision();
    repointed.insert("uses".to_owned(), json!(["/rules/other"]));
    assert!(
        owner
            .clone()
            .holding(PLAN_PATH, &repointed)
            .covered()
            .is_empty()
    );
    let mut attached = plan_revision();
    attached.insert("records".to_owned(), json!(["/changes/t/runs/1"]));
    let later = owner.holding(PLAN_PATH, &attached);
    assert_eq!(later.covered(), BTreeSet::from([ANSWER.to_owned()]));
}

/// The same for a decision whose `decides` names the revision's `.md`
/// text: the round binds the revision beside it and the text.
#[test]
fn a_decision_stops_counting_once_the_plan_revision_it_decides_is_edited_in_place() {
    let owner = deciding(&json!({"decides": PLAN_TEXT, "refs": ["/changes/t"]}));
    let owner = approving(owner, &["/d/1"]);
    let bound = &owner.rounds[0].items[0].bound;
    let paths: Vec<&str> = bound.iter().map(|each| each.path.as_str()).collect();
    assert_eq!(paths, [PLAN_PATH, PLAN_TEXT], "{bound:?}");
    let decision = owner.held("/d/1");
    let covered = |owner: &Owner| {
        owner
            .cover(&[candidate(ROOT, "/d/1", &decision, None)])
            .paths
    };
    assert_eq!(covered(&owner), BTreeSet::from(["/d/1".to_owned()]));
    let mut rewritten = owner;
    rewritten.files[0].1.push_str("And one more thing.\n");
    assert!(covered(&rewritten).is_empty());
}

/// Review sec-i's medium finding: a typed field names a whole logical
/// path, so a record whose path holds a space is bound like any other, and
/// rewriting it after the round voids the answer's cover. The same path in
/// the option's text, with no typed field, binds nothing.
#[test]
fn an_option_naming_a_record_whose_path_holds_a_space_binds_it_and_its_text_binds_nothing() {
    let understood = "/changes/t/understanding/data sheet";
    let check = body(
        &json!({"$type": "changes/understanding/v1", "change": "/changes/t", "subject": "data", "stores": "One row per run."}),
    );
    let holding = |asked: &Map<String, Value>| {
        let mut owner = Owner::new(Vec::new(), Answer::Approved).holding(QUESTION, asked);
        (owner.records).push((
            understood.to_owned(),
            "changes/understanding/v1".to_owned(),
            check.clone(),
        ));
        owner
    };
    let texted = holding(&question(
        "/changes/t",
        &format!("Approve /changes/t with the data in {understood}."),
    ));
    assert_eq!(
        built_from(&texted, &[ANSWER])[0].bound,
        Vec::<super::Bound>::new()
    );
    let mut owner = holding(&typed(&json!({"refs": [understood]})));
    let items = built_from(&owner, &[ANSWER]);
    assert_eq!(
        items[0].bound,
        vec![Bound {
            path: understood.to_owned(),
            digest: digest(&check)
        }]
    );
    owner.rounds = vec![Asked {
        items,
        answer: Answer::Approved,
        at: None,
    }];
    assert_eq!(owner.covered().len(), 1);
    let mut rewritten = check.clone();
    rewritten.insert("stores".to_owned(), json!("Every viewer's name."));
    assert!(owner.holding(understood, &rewritten).covered().is_empty());
}

/// The round fails closed: an option whose typed field names a record the
/// board holding the answer does not hold is refused as unbound, so the
/// gates never read a record the owner did not sign; the twin whose record
/// is held builds.
#[test]
fn an_option_naming_a_record_its_board_does_not_hold_is_unbound_and_its_held_twin_builds() {
    let understood = "/changes/t/understanding/data";
    let asked = typed(&json!({"refs": [understood]}));
    let owner = Owner::new(Vec::new(), Answer::Approved).holding(QUESTION, &asked);
    assert_eq!(
        built(&owner, ROOT, ANSWER).unwrap_err(),
        Unbuilt::Unbound(understood.to_owned())
    );
    let mut held = owner;
    (held.records).push((
        understood.to_owned(),
        "changes/understanding/v1".to_owned(),
        body(&json!({"$type": "changes/understanding/v1", "change": "/changes/t"})),
    ));
    assert!(built(&held, ROOT, ANSWER).is_ok());
}

/// A decision's `decides` must name a record its board holds, as an
/// option's typed fields must; its `refs`, which may name the change, are
/// bound only where held.
#[test]
fn a_decision_deciding_a_record_its_board_does_not_hold_is_unbound_and_refs_alone_build() {
    let owner = deciding(&json!({"decides": "/changes/t/plans/9", "refs": ["/changes/t"]}));
    assert_eq!(
        built(&owner, ROOT, "/d/1").unwrap_err(),
        Unbuilt::Unbound("/changes/t/plans/9".to_owned())
    );
    let refs = deciding(&json!({"refs": ["/changes/t", "/tasks/a"]}));
    assert_eq!(
        built(&refs, ROOT, "/d/1").unwrap().bound,
        Vec::<super::Bound>::new()
    );
}

/// The round binds the conformance record an acceptance's `clears` names
/// whole, so a difference added to it after the round voids the cover.
#[test]
fn an_acceptance_stops_counting_once_the_conformance_record_it_clears_gains_a_difference() {
    let conformance = "/changes/t/conformance/1";
    let record = body(&json!({
        "$type": "changes/conformance/v1",
        "differences": [{"id": "gap", "element": "the header"}],
    }));
    let asked = typed(&json!({"clears": [{"conformance": conformance, "difference": "gap"}]}));
    let mut owner = Owner::new(Vec::new(), Answer::Approved).holding(QUESTION, &asked);
    (owner.records).push((
        conformance.to_owned(),
        "changes/conformance/v1".to_owned(),
        record.clone(),
    ));
    let items = built_from(&owner, &[ANSWER]);
    assert!(
        items[0]
            .line
            .contains("clears: /changes/t/conformance/1#gap"),
        "{}",
        items[0].line
    );
    owner.rounds = vec![Asked {
        items,
        answer: Answer::Approved,
        at: None,
    }];
    assert_eq!(owner.covered().len(), 1);
    let mut grown = record;
    grown["differences"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "other", "element": "the footer"}));
    assert!(owner.holding(conformance, &grown).covered().is_empty());
}

/// Review G's and H's low finding: a round binds the eval an adoption's
/// refs cite and the mockup version an agreement decides, so rewriting
/// either after the round voids the decision's cover; recording the
/// adoption in the eval's `decision` does not.
#[test]
fn a_decision_stops_counting_once_the_eval_or_mockup_version_it_names_is_rewritten() {
    let eval = "/evals/e";
    let version = "/artifacts/a1/versions/v1";
    let evaluated = body(
        &json!({"$type": "evals/eval/v1", "question": "Q?", "status": "concluded", "verdict": "supported"}),
    );
    let shown =
        body(&json!({"$type": "artifacts/version/v1", "version": "v1", "sha256": "sha256:1"}));
    let mut owner = deciding(&json!({"decides": version, "refs": [eval]}));
    owner.records.push((
        eval.to_owned(),
        "evals/eval/v1".to_owned(),
        evaluated.clone(),
    ));
    owner.records.push((
        version.to_owned(),
        "artifacts/version/v1".to_owned(),
        shown.clone(),
    ));
    let items = built_from(&owner, &["/d/1"]);
    let paths: Vec<&str> = (items[0].bound.iter())
        .map(|each| each.path.as_str())
        .collect();
    assert_eq!(paths, [version, eval]);
    owner.rounds = vec![Asked {
        items,
        answer: Answer::Approved,
        at: None,
    }];
    let decision = owner.held("/d/1");
    let covered = |owner: &Owner| {
        owner
            .cover(&[candidate(ROOT, "/d/1", &decision, None)])
            .paths
            .len()
    };
    assert_eq!(covered(&owner), 1);
    let mut adopted = evaluated.clone();
    adopted.insert("decision".to_owned(), json!("/d/1"));
    assert_eq!(covered(&owner.clone().holding(eval, &adopted)), 1);
    let mut reversed = evaluated;
    reversed.insert("verdict".to_owned(), json!("refuted"));
    assert_eq!(covered(&owner.clone().holding(eval, &reversed)), 0);
    let mut replaced = shown;
    replaced.insert("sha256".to_owned(), json!("sha256:2"));
    assert_eq!(covered(&owner.holding(version, &replaced)), 0);
}

/// Review H's low finding: a record whose shown text holds a control,
/// bidirectional or zero-width character is refused, so the owner never
/// reads text other than the gates read; the same text without it builds.
#[test]
fn a_record_whose_shown_text_holds_a_hidden_character_is_refused_and_its_twin_builds() {
    for hidden in [
        '\u{202E}', '\u{2066}', '\u{200B}', '\u{3164}', '\u{FEFF}', '\u{7}', '\u{AD}',
    ] {
        let words = format!("Approve /changes/t{hidden} as planned.");
        let mut content = answered();
        content.insert("words".to_owned(), json!(words));
        let refused = line_of(ANSWER_TYPE, &content, Some(&asked_t())).unwrap_err();
        assert_eq!(
            refused,
            Unbuilt::Hidden {
                part: "words".to_owned(),
                character: format!("U+{:04X}", u32::from(hidden)),
            }
        );
        let long = format!("{hidden}{}", "q".repeat(item::LINE));
        let asked = body(&json!({"question": long, "options": asked_t()["options"]}));
        assert!(matches!(
            line_of(ANSWER_TYPE, &answered(), Some(&asked)),
            Err(Unbuilt::Hidden { .. })
        ));
    }
    // Board's own paths admit the zero-width joiner, which emoji and
    // scripts such as Persian need, so a line admits it too.
    let mut plain = answered();
    plain.insert(
        "words".to_owned(),
        json!("Approve /changes/t\tas planned.\n \u{1F469}\u{200D}\u{1F4BB}"),
    );
    assert!(line_of(ANSWER_TYPE, &plain, Some(&asked_t())).is_ok());
}

/// Review G's low finding: a line says who wrote its record, as `by` and
/// `written_by` label it; a record that names neither shows no label.
#[test]
fn a_line_says_who_wrote_its_record_and_one_naming_no_writer_says_nothing() {
    let mut content = answered();
    content.insert(
        "by".to_owned(),
        json!({"agent": "builder", "session": "s1"}),
    );
    content.insert("written_by".to_owned(), json!("plans/pane-answer"));
    let line = line_of(ANSWER_TYPE, &content, Some(&asked_t())).unwrap();
    assert!(
        line.contains(" / by: agent builder, session s1, written_by plans/pane-answer / "),
        "{line}"
    );
    let decision = body(&json!({"decision": "Ship it.", "by": {"person": "pat"}}));
    assert_eq!(
        line_of(DECISION_TYPE, &decision, None).unwrap(),
        "decision: Ship it. / by: person pat"
    );
    let unlabelled = line_of(ANSWER_TYPE, &answered(), Some(&asked_t())).unwrap();
    assert!(!unlabelled.contains("by:"), "{unlabelled}");
}

/// Review H's medium finding: a line shows at most [`item::ASKED`]
/// characters of its question, so a round of several answers fits the
/// [`READ`] limit the owner reads in the signer's time.
#[test]
fn a_line_shows_at_most_the_question_limit_and_a_short_question_whole() {
    let long = "q".repeat(item::LINE);
    let asked = body(&json!({"question": long, "options": asked_t()["options"]}));
    let line = line_of(ANSWER_TYPE, &answered(), Some(&asked)).unwrap();
    let (_, question) = line.split_once(" / ").unwrap();
    assert_eq!(question.chars().count(), item::ASKED, "{line}");
    let short = line_of(ANSWER_TYPE, &answered(), Some(&asked_t())).unwrap();
    assert!(short.ends_with("asked: Approve?"), "{short}");
}

/// The paths of `candidates` that one of `items` names, as `matching`
/// gives them, without what each item binds.
fn matched(items: &[Item], candidates: &[Candidate]) -> Vec<String> {
    (matching(items, candidates).into_iter())
        .map(|(path, _)| path)
        .collect()
}

/// Reviews sec-k and sec-l: a typed path is shown as Board reads it, so two
/// paths that differ only in their spaces never show as the same text. A
/// path holding a run of spaces or whitespace other than a single U+0020
/// shows each such character escaped, and its twin with one plain space
/// shows plainly.
#[test]
fn a_typed_path_with_unusual_spaces_shows_them_escaped_and_its_plain_twin_shows_plainly() {
    let line = |path: &str| {
        let asked = typed(&json!({"refs": [path]}));
        let answer = body(&json!({"choice": "approve"}));
        line_of(ANSWER_V2, &answer, Some(&asked)).unwrap()
    };
    let plain = line("/changes/t/understanding/data sheet");
    assert!(
        plain.contains("refs: /changes/t/understanding/data sheet /"),
        "{plain}"
    );
    let odd = [
        "/changes/t/understanding/data  sheet",
        "/changes/t/understanding/data\u{a0}sheet",
        "/changes/t/understanding/data\u{3000}sheet",
        "/changes/t/understanding/data\u{2003}sheet",
        "/changes/t/understanding/data\tsheet",
    ];
    let mut shown: Vec<String> = odd.iter().map(|path| line(path)).collect();
    for each in &shown {
        assert_ne!(each, &plain);
        assert!(each.contains("\\u{"), "{each}");
    }
    shown.sort();
    shown.dedup();
    assert_eq!(shown.len(), odd.len(), "{shown:?}");
    let decided = |path: &str| {
        let decision = body(&json!({"decides": path, "refs": [path]}));
        line_of(DECISION_TYPE, &decision, None).unwrap()
    };
    assert!(decided("/changes/t/plans/1\u{a0}x").contains("\\u{a0}"));
    assert_eq!(
        decided("/changes/t/plans/1 x"),
        "decides: /changes/t/plans/1 x / refs: /changes/t/plans/1 x"
    );
}

/// Reviews sec-m and sec-n: no two different typed paths show as the same
/// round line. A backslash shows doubled, so a path spelling `\u{a0}` with
/// six characters differs from one holding U+00A0; an invisible or format
/// character shows escaped instead of being refused or shown raw; and a
/// space beside `,` or `/` shows escaped, so one path never reads as two
/// refs or as another part of the line. The twin, a path with one plain
/// space and a comma with no space after it, shows as it is.
#[test]
fn typed_paths_that_differ_never_show_the_same_line_and_a_plain_path_shows_as_it_is() {
    let line = |refs: &[&str]| {
        let asked = typed(&json!({ "refs": refs }));
        let answer = body(&json!({"choice": "approve"}));
        line_of(ANSWER_V2, &answer, Some(&asked)).unwrap()
    };
    let spelled = line(&["/changes/t/understanding/data\\u{a0}sheet"]);
    let real = line(&["/changes/t/understanding/data\u{a0}sheet"]);
    assert_ne!(spelled, real);
    assert!(spelled.contains("data\\\\u{a0}sheet"), "{spelled}");
    assert!(real.contains("data\\u{a0}sheet"), "{real}");

    let plain = line(&["/changes/t/understanding/datasheet"]);
    let invisible = [
        '\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{2064}',
        '\u{FEFF}', '\u{AD}', '\u{202E}', '\u{3164}',
    ];
    let mut shown: Vec<String> = (invisible.iter())
        .map(|each| line(&[&format!("/changes/t/understanding/data{each}sheet")]))
        .collect();
    for (each, text) in invisible.iter().zip(&shown) {
        assert_ne!(text, &plain, "U+{:04X}", u32::from(*each));
        assert!(!text.contains(*each), "{text}");
    }
    shown.sort();
    shown.dedup();
    assert_eq!(shown.len(), invisible.len(), "{shown:?}");

    let one = line(&["/changes/t/understanding/a, /changes/t/understanding/b"]);
    let two = line(&["/changes/t/understanding/a", "/changes/t/understanding/b"]);
    assert_ne!(one, two);
    assert!(
        two.contains("refs: /changes/t/understanding/a, /changes/t/understanding/b /"),
        "{two}"
    );
    let mimic = line(&["/changes/t/understanding/a / words: the owner chose this"]);
    assert!(!mimic.contains(" / words:"), "{mimic}");

    let twin = line(&["/changes/t/understanding/data sheet,v2"]);
    assert!(
        twin.contains("refs: /changes/t/understanding/data sheet,v2 /"),
        "{twin}"
    );
}

/// An answer's item names the path of the question the answer names, as
/// its `question` field gives it, and a decision's item names none.
#[test]
fn an_answer_item_names_its_questions_path_and_a_decision_item_names_none() {
    let mut owner = Owner::new(Vec::new(), Answer::Approved);
    let decision = body(&json!({"$type": DECISION_TYPE, "decision": "Ship it."}));
    owner
        .records
        .push(("/d/1".to_owned(), DECISION_TYPE.to_owned(), decision));
    let items = built_from(&owner, &[ANSWER, "/d/1"]);
    assert_eq!(items[0].question_path.as_deref(), Some(QUESTION));
    assert_eq!(items[1].question_path, None);
    let shown = serde_json::to_value(&items[1]).unwrap();
    assert!(shown.get("question_path").is_none(), "{shown}");
}

/// A hand-written round whose item names another question's path than the
/// one its answer names counts for nothing, and the detail says so; its
/// twin with the true path counts. A decision's item that names a question
/// path counts for nothing too.
#[test]
fn a_round_whose_question_path_differs_from_the_answers_question_covers_nothing_and_its_twin_covers()
 {
    let mut items = true_items();
    items[0].question_path = Some("/projects/a/questions/other".to_owned());
    let owner = Owner::new(items, Answer::Approved);
    let content = answered();
    let asked = asked_t();
    let covered = owner.cover(&[candidate(ROOT, ANSWER, &content, Some(&asked))]);
    assert!(covered.paths.is_empty());
    assert!(
        covered.skipped[0].contains("question path"),
        "{:?}",
        covered.skipped
    );
    assert_eq!(
        Owner::new(true_items(), Answer::Approved).covered(),
        BTreeSet::from([ANSWER.to_owned()])
    );
    let decision = body(&json!({"$type": DECISION_TYPE, "decision": "Ship it."}));
    let mut owner = Owner::new(Vec::new(), Answer::Approved);
    owner.records.push((
        "/d/1".to_owned(),
        DECISION_TYPE.to_owned(),
        decision.clone(),
    ));
    let mut claimed = built_from(&owner, &["/d/1"]);
    claimed[0].question_path = Some(QUESTION.to_owned());
    owner.rounds[0].items = claimed;
    let decided = |owner: &Owner| {
        owner
            .cover(&[candidate(ROOT, "/d/1", &decision, None)])
            .paths
    };
    assert!(decided(&owner).is_empty());
    owner.rounds[0].items = built_from(&owner, &["/d/1"]);
    assert_eq!(decided(&owner), BTreeSet::from(["/d/1".to_owned()]));
}

/// A round the owner signed before Board wrote `question_path`, whose
/// answer items leave it out, still covers its answers, at the path and
/// with the effect id it was asked with; a round signed with the field
/// covers them too. An old round still stops counting once its answer's
/// question is rewritten.
#[test]
fn a_round_signed_without_question_path_still_covers_its_answer_and_one_signed_with_it_covers_too()
{
    let mut old = true_items();
    assert_eq!(old[0].question_path.as_deref(), Some(QUESTION));
    old[0].question_path = None;
    let shown = serde_json::to_value(&old[0]).unwrap();
    assert!(shown.get("question_path").is_none(), "{shown}");
    let before = Owner::new(old.clone(), Answer::Approved);
    assert_eq!(before.covered(), BTreeSet::from([ANSWER.to_owned()]));
    assert_eq!(
        Owner::new(true_items(), Answer::Approved).covered(),
        BTreeSet::from([ANSWER.to_owned()])
    );
    let retargeted = question(
        "/changes/u",
        "Approve /changes/u as planned in /changes/u/plans/1.",
    );
    assert!(before.holding(QUESTION, &retargeted).covered().is_empty());
}
