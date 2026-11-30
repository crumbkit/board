//! Which answers and decisions a signature covers: the items of the
//! owner's approved rounds, matched by board, path and current digest, and
//! the answer a signed `changes.approve` followed.

use std::collections::BTreeSet;

use board_model::Code;
use board_ops::{Elsewhere, Host, Shown};
use serde_json::{Map, Value};

use super::{Item, ROUND, digest};
use crate::PLUGIN;
use crate::board::{rows, text};
use crate::change::Referenced;
use crate::gates::kinds::ANSWER_TYPE;
use crate::gates::{Approval, DECISION_TYPE};

/// Every answered `changes.round` effect in the personal board.
const ANSWERED: &str = "SELECT logical, body FROM records WHERE code IS NULL \
     AND type = 'board/effect/v1' AND logical LIKE '/effects/answered/%' \
     AND json_extract(body, '$.op') = 'changes.round'";

/// The owner's answered rounds, read once from the personal board, which
/// [`Rounds::cover`] confirms with `Host::decided`.
pub(crate) struct Rounds<'h> {
    personal: Option<Box<dyn Host + 'h>>,
    answered: Vec<(Value, String, Vec<Item>)>,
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

    /// Of `candidates`, the paths in the board whose root is `root` that an
    /// approved round names with their current digest. Only a round that
    /// names one of them is confirmed, with `Host::decided`, which checks
    /// the owner's signature of it.
    pub(crate) fn cover(
        &self,
        root: &str,
        candidates: &[(&str, &Map<String, Value>)],
    ) -> Result<BTreeSet<String>, String> {
        let mut found = BTreeSet::new();
        let Some(personal) = &self.personal else {
            return Ok(found);
        };
        for (record, effect_path, items) in &self.answered {
            let matching = matching(items, root, candidates);
            if matching.is_empty() || matching.iter().all(|each| found.contains(each)) {
                continue;
            }
            let Ok(at) = effect_path.parse() else {
                continue;
            };
            let bytes = serde_json::to_vec(record).expect("a parsed record serializes");
            match personal.decided(ROUND, &at, Some(&Shown::Record(bytes))) {
                Ok(Some(_)) => found.extend(matching),
                Ok(None) => {}
                Err(refusal) if refusal.code.as_str() == Code::SettingsRefused.as_str() => {}
                Err(refusal) => {
                    return Err(format!("{} {}", refusal.code.as_str(), refusal.message));
                }
            }
        }
        Ok(found)
    }
}

/// The shown record, path and items of the answered effect at `logical`
/// whose content is `body`, when it is a `changes.round` of this plugin
/// kept under its own id.
fn parsed(logical: &str, body: &str) -> Option<(Value, String, Vec<Item>)> {
    let effect = board_model::Effect::from_value(&serde_json::from_str(body).ok()?).ok()?;
    let id = logical.rsplit_once('/')?.1;
    if effect.op != ROUND || effect.plugin.as_str() != PLUGIN || effect.id() != id {
        return None;
    }
    let record = effect.record?;
    let items: Vec<Item> = serde_json::from_value(record.get("round")?.clone()).ok()?;
    Some((record, effect.path, items))
}

/// The paths of `candidates` that one of `items` names in the board at
/// `root` with their current digest.
pub(crate) fn matching(
    items: &[Item],
    root: &str,
    candidates: &[(&str, &Map<String, Value>)],
) -> Vec<String> {
    (candidates.iter())
        .filter(|(path, body)| {
            let digest = digest(body);
            (items.iter())
                .any(|item| item.board == root && item.path == *path && item.digest == digest)
        })
        .map(|(path, _)| (*path).to_owned())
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

/// The paths a signed `changes.approve` covers: the answer it followed.
pub(crate) fn approved(approval: &Approval) -> Option<String> {
    match approval {
        Approval::Signed { answer, .. } => Some(answer.clone()),
        Approval::None | Approval::Unread(_) => None,
    }
}
