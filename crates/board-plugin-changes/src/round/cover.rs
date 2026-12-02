//! Which answers and decisions a signature covers: the items of the
//! owner's approved rounds, matched by where the record lives and its
//! current digest, with an answer's question and chosen option.
//!
//! The owner reads only an item's line, so a round counts only when every
//! item it names, rebuilt from the current records, is the item the owner
//! signed, as `approve.rs::signed` rebuilds what `changes.approve` showed.
//! A round that names more than [`MOST`] items, or that is kept at a path
//! its items do not give, counts for nothing, since `changes round` never
//! asks one.

use std::collections::{BTreeMap, BTreeSet};

use board_model::Code;
use board_ops::{Elsewhere, Host, Shown};
use serde_json::{Map, Value};

use super::item::{Place, built, chosen, located};
use super::{Item, MOST, READ, ROUND, asked, digest, read_chars};
use crate::PLUGIN;
use crate::board::{rows, text};
use crate::change::Referenced;
use crate::gates::kinds::{ANSWER_TYPE, QUESTION_TYPE};
use crate::gates::typed::is_answer;
use crate::gates::{DECISION_TYPE, repeated_option};

/// Every answered `changes.round` effect in the personal board.
const ANSWERED: &str = "SELECT logical, body FROM records WHERE code IS NULL \
     AND type = 'board/effect/v1' AND logical LIKE '/effects/answered/%' \
     AND json_extract(body, '$.op') = 'changes.round'";

/// One answered round: the record the owner was shown, the path it was
/// asked at, its effect's id, its items, and why it cannot count when
/// `changes round` could not have asked it.
struct Round {
    record: Value,
    at: String,
    id: String,
    items: Vec<Item>,
    wrong: Option<String>,
}

/// The owner's answered rounds, read once from the personal board, which
/// [`Rounds::cover`] confirms with `Host::decided`.
pub(crate) struct Rounds<'h> {
    personal: Option<Box<dyn Host + 'h>>,
    answered: Vec<Round>,
}

/// What the owner's rounds cover of a change's candidates: the paths, for
/// each the paths of the records its item binds, and a line for each round
/// Board passed over because it could not confirm it. A record held in
/// another board binds nothing here, since its item's bound paths are that
/// board's, so its typed fields count for nothing in this board.
#[derive(Debug, Default)]
pub(crate) struct Covered {
    pub(crate) paths: BTreeSet<String>,
    pub(crate) bound: BTreeMap<String, BTreeSet<String>>,
    pub(crate) skipped: Vec<String>,
}

/// One answer or decision an owner check may count: its path as the change
/// reads it, where it lives, its content and, for an answer, the question
/// the owner checks read for it, which is the attached record at the path
/// its `question` names.
pub(crate) struct Candidate<'a> {
    pub(crate) path: &'a str,
    pub(crate) place: Place,
    pub(crate) body: &'a Map<String, Value>,
    pub(crate) question: Option<&'a Map<String, Value>>,
}

impl<'h> Rounds<'h> {
    /// The answered `changes.round` effects in the personal board; none when
    /// there is no personal board. `Err` says why Board could not read them.
    pub(crate) fn read(host: &'h dyn Host) -> Result<Self, String> {
        let personal = match host.board(&Elsewhere::Personal) {
            Ok(personal) => personal,
            Err(refusal) if refusal.code.as_str() == Code::SettingsNoPersonal.as_str() => {
                return Ok(Self {
                    personal: None,
                    answered: Vec::new(),
                });
            }
            Err(refusal) => return Err(format!("{} {}", refusal.code.as_str(), refusal.message)),
        };
        let found = rows(personal.as_ref(), ANSWERED).map_err(|error| error.message)?;
        let answered = (found.iter())
            .filter_map(|row| parsed(text(row.first())?, text(row.get(1))?))
            .collect();
        Ok(Self {
            personal: Some(personal),
            answered,
        })
    }

    /// Whether any round was read, so a caller need not place candidates.
    pub(crate) fn any(&self) -> bool {
        self.personal.is_some() && !self.answered.is_empty()
    }

    /// Of `candidates`, read through `host`, whose board's root is `root`,
    /// the paths that an approved round names with their current content.
    /// Only a round that names one of them is rebuilt from the current
    /// records and confirmed with `Host::decided`, which checks the owner's
    /// signature of it. A round Board cannot confirm is passed over and
    /// named in `skipped`, and the other rounds still count.
    pub(crate) fn cover(&self, host: &dyn Host, root: &str, candidates: &[Candidate]) -> Covered {
        let mut found = Covered::default();
        let Some(personal) = &self.personal else {
            return found;
        };
        let mut boards = Boards::new(host, root);
        for round in &self.answered {
            let matching = matching(&round.items, candidates);
            if matching.is_empty() || matching.iter().all(|(each, _)| found.paths.contains(each)) {
                continue;
            }
            let id = &round.id;
            if let Some(why) = &round.wrong {
                found
                    .skipped
                    .push(format!("round {id} {why}, so it counts for nothing"));
                continue;
            }
            match boards.rebuilt(&round.items) {
                Err(why) => {
                    found
                        .skipped
                        .push(format!("round {id} could not be rebuilt: {why}"));
                    continue;
                }
                Ok(rebuilt) if same(&rebuilt, &round.items) => {}
                Ok(rebuilt) => {
                    if !stale(&rebuilt, &round.items) {
                        found.skipped.push(format!(
                            "round {id} shows a line, type or question path its records do not \
                             give, so it counts for nothing"
                        ));
                    }
                    continue;
                }
            }
            let Ok(at) = round.at.parse() else {
                continue;
            };
            let bytes = serde_json::to_vec(&round.record).expect("a parsed record serializes");
            match personal.decided(ROUND, &at, Some(&Shown::Record(bytes))) {
                Ok(Some(_)) => {
                    for (path, bound) in matching {
                        found.paths.insert(path.clone());
                        found.bound.entry(path).or_default().extend(bound);
                    }
                }
                Ok(None) => {}
                Err(refusal) if refusal.code.as_str() == Code::SettingsRefused.as_str() => {}
                Err(refusal) => found.skipped.push(format!(
                    "round {id} could not be confirmed: {} {}",
                    refusal.code.as_str(),
                    refusal.message
                )),
            }
        }
        found
    }
}

/// Whether a record `rebuilt` differs in content from the one `signed`
/// names, as an edit after the round does: then the round no longer counts,
/// and nothing is wrong with it.
fn stale(rebuilt: &[Option<Item>], signed: &[Item]) -> bool {
    (rebuilt.iter().zip(signed)).any(|(now, was)| {
        now.as_ref().is_none_or(|now| {
            (&now.digest, &now.question, &now.chosen, &now.bound)
                != (&was.digest, &was.question, &was.chosen, &was.bound)
        })
    })
}

/// Whether every record `rebuilt` gives the item the owner `signed`.
///
/// Any signed item with no `question_path` is compared with the rebuilt
/// item's left out, whether its round was asked before Board wrote the
/// field or written by hand since. This rule is permanent and grants
/// nothing: the item's `digest` covers the answer's whole body, its
/// `question` field included, so the path binds nothing the digest leaves
/// unbound; and the effect id and the owner's signature bind the shown
/// record's bytes, so removing `question_path` from a signed round makes
/// another record that `parsed` or `Host::decided` rejects. Keep the
/// digest covering the `question` field if this changes.
fn same(rebuilt: &[Option<Item>], signed: &[Item]) -> bool {
    rebuilt.len() == signed.len()
        && (rebuilt.iter().zip(signed)).all(|(now, was)| {
            now.as_ref().is_some_and(|now| {
                if was.question_path.is_none() {
                    let older = Item {
                        question_path: None,
                        ..now.clone()
                    };
                    older == *was
                } else {
                    now == was
                }
            })
        })
}

/// The boards a round's items name, each opened once: the one the caller
/// reads at its own root, and any other by its root.
struct Boards<'a> {
    host: &'a dyn Host,
    root: &'a str,
    opened: BTreeMap<String, Result<Box<dyn Host + 'a>, String>>,
}

impl<'a> Boards<'a> {
    fn new(host: &'a dyn Host, root: &'a str) -> Self {
        Self {
            host,
            root,
            opened: BTreeMap::new(),
        }
    }

    /// Each of `items` as [`built`] builds it from the current record, or
    /// none when nothing readable is there now. `Err` says which board
    /// Board could not open.
    fn rebuilt(&mut self, items: &[Item]) -> Result<Vec<Option<Item>>, String> {
        let mut found = Vec::with_capacity(items.len());
        for item in items {
            let holder: &dyn Host = if item.board == self.root {
                self.host
            } else {
                let host = self.host;
                let opened = (self.opened.entry(item.board.clone())).or_insert_with(|| {
                    host.board(&Elsewhere::Directory(item.board.clone().into()))
                        .map_err(|refusal| {
                            format!(
                                "{} cannot be opened: {} {}",
                                item.board,
                                refusal.code.as_str(),
                                refusal.message
                            )
                        })
                });
                opened.as_deref().map_err(Clone::clone)?
            };
            found.push(built(holder, &item.board, &item.path).ok());
        }
        Ok(found)
    }
}

/// The answered round at `logical` whose effect is `body`, when it is a
/// `changes.round` of this plugin kept under its own id, with why it cannot
/// count when it names no item or more than [`MOST`], or is kept at a path
/// its items do not give.
fn parsed(logical: &str, body: &str) -> Option<Round> {
    let effect = board_model::Effect::from_value(&serde_json::from_str(body).ok()?).ok()?;
    let id = logical.rsplit_once('/')?.1;
    if effect.op != ROUND || effect.plugin.as_str() != PLUGIN || effect.id() != id {
        return None;
    }
    let record = effect.record?;
    let items: Vec<Item> = serde_json::from_value(record.get("round")?.clone()).ok()?;
    let wrong = if items.is_empty() || items.len() > MOST {
        Some(format!(
            "names {} items where a round names 1 to {MOST}",
            items.len()
        ))
    } else if read_chars(&items) > READ {
        Some(format!(
            "shows lines of {} characters where a round shows at most {READ}",
            read_chars(&items)
        ))
    } else if asked(&items).0 != effect.path {
        Some(format!(
            "is kept at {}, which its items do not give",
            effect.path
        ))
    } else {
        None
    };
    Some(Round {
        record,
        at: effect.path,
        id: id.to_owned(),
        items,
        wrong,
    })
}

/// The paths of `candidates` that one of `items` names where the record
/// lives with its current digest, and, for an answer, with the digest of
/// the question the owner checks read for it and the option it chose there,
/// each with the paths its item binds when the record lives in the board
/// the caller reads, and none otherwise. An answer whose question repeats
/// an option id matches no item, since no single option is the one it
/// chose.
pub(crate) fn matching(items: &[Item], candidates: &[Candidate]) -> Vec<(String, Vec<String>)> {
    (candidates.iter())
        .filter(|each| {
            each.question
                .is_none_or(|question| repeated_option(question).is_none())
        })
        .filter_map(|each| {
            let digest = digest(each.body);
            let question = each.question.map(super::digest);
            let chosen = chosen(each.body, each.question);
            let item = (items.iter()).find(|item| {
                item.board == each.place.root
                    && item.path == each.place.inner
                    && item.digest == digest
                    && (!is_answer(&item.kind)
                        || (item.question == question && item.chosen.as_deref() == chosen))
            })?;
            let bound = (item.bound.iter())
                .filter(|_| each.place.own)
                .map(|bound| bound.path.clone())
                .collect();
            Some((each.path.to_owned(), bound))
        })
        .collect()
}

/// The answers and decisions of `records` and `accepted`, which owner
/// checks may count.
pub(crate) fn candidates<'a>(
    records: &'a Referenced,
    accepted: &'a Referenced,
) -> Vec<(&'a str, &'a Map<String, Value>)> {
    let mut found: Vec<(&str, &Map<String, Value>)> = Vec::new();
    for each in [records, accepted] {
        for kind in [ANSWER_TYPE, DECISION_TYPE] {
            for (path, body) in each.of_type(kind) {
                if !found.iter().any(|(seen, _)| *seen == path) {
                    found.push((path, body));
                }
            }
        }
    }
    found
}

/// What the owner's `rounds` cover of the answers and decisions of
/// `records` and `accepted`, read through `host`, whose root is `root`.
/// Each is placed where it lives, so a record reached through a mount
/// matches the item `changes round` gave it. When Board cannot place them,
/// each counts as this board's own, which matches no item naming a mounted
/// board's record.
pub(crate) fn signed(
    host: &dyn Host,
    root: &str,
    records: &Referenced,
    accepted: &Referenced,
    rounds: &Rounds,
) -> Covered {
    if !rounds.any() {
        return Covered::default();
    }
    let found = candidates(records, accepted);
    let paths: Vec<String> = found.iter().map(|(path, _)| (*path).to_owned()).collect();
    let places = located(host, root, &paths).unwrap_or_default();
    let question = |body: &Map<String, Value>| {
        let path = body.get("question").and_then(Value::as_str)?;
        (records
            .of_type(QUESTION_TYPE)
            .chain(accepted.of_type(QUESTION_TYPE)))
        .find(|(each, _)| *each == path)
        .map(|(_, body)| body)
    };
    let candidates: Vec<Candidate> = (found.iter().enumerate())
        .map(|(at, (path, body))| Candidate {
            path,
            place: (places.get(at).cloned().flatten()).unwrap_or_else(|| Place {
                root: root.to_owned(),
                inner: (*path).to_owned(),
                own: true,
            }),
            body,
            question: question(body),
        })
        .collect();
    rounds.cover(host, root, &candidates)
}
