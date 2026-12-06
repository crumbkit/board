//! Record ids: when a board gives them, what a put writes for each record's
//! id, and finding a record by its id (docs/architecture/records/ids.md).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use board_model::{
    Classified, Code, Fields, LogicalPath, MAX_RECORD_BYTES, RecordId, Refusal, Role, Source,
    canonical_json, classify, frontmatter_with_id, frontmatter_without_id, with_id,
};
use board_tree::{IdDraw, Working};
use serde_json::Value;

use crate::board::Board;
use crate::host::literal;
use crate::index::{RefreshError, transact};
use crate::put::{Failure, Prepared, PutError, Removal};
use crate::query::{QueryError, QueryReport};

mod board;
#[cfg(test)]
pub(crate) use board::RANDOM_UNREADABLE;
pub use board::board_id_at;
pub(crate) use board::{CONFIG_FILE, draw_board_id, with_board_id};

/// The earliest build date a board's `min_board` names beside
/// `"ids": true` when its ids are on. The
/// `ids` key turns them on, and a date at or after this one alone does not
/// (docs/architecture/records/ids.md).
///
/// It is after the build date of every Board that cannot read `$id`: the
/// v0.1.8 release, and every commit of main before the merge of the change
/// that added ids, which lands before this date. Such a `min_board`
/// therefore refuses writes by each of those Boards, which would drop
/// `$id`. The date cannot catch a build with no date or a build of an old
/// branch made after it, but each of those Boards predates the `ids` key,
/// reads the `min_board` as one it cannot read, and refuses to write
/// (docs/architecture/writes/minimum.md).
pub const IDS_SINCE: &str = "2026-12-02T00:00:00Z";

/// How many more ids a put draws after the one it drew is held.
pub(crate) const REDRAWS: usize = 3;

/// What draws each fresh id a put tries, and each id a sync gives the
/// records it writes.
#[derive(Debug)]
pub(crate) struct Draw(pub(crate) IdDraw);

impl Default for Draw {
    fn default() -> Self {
        Self(IdDraw::new(fresh))
    }
}

/// An id of 128 bits from the system's random source, or `None` when it
/// cannot be read.
fn fresh() -> Option<RecordId> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(RecordId::from_bytes(bytes))
}

/// Why a put refuses the id it would write.
#[derive(Debug, thiserror::Error)]
pub enum IdRefused {
    #[error(
        "{path} holds the id {stored}, and the record gives {given}; a record's id never changes"
    )]
    Changed {
        path: LogicalPath,
        stored: RecordId,
        given: RecordId,
    },
    #[error("the id {id} that {path} would hold is held at {holder}")]
    Taken {
        path: LogicalPath,
        id: RecordId,
        holder: String,
    },
    #[error("every id drawn for {path} is held, after {tries} tries")]
    Exhausted { path: LogicalPath, tries: usize },
    #[error("the ids this board holds cannot be read: {source}")]
    Unread {
        #[source]
        source: Box<RefreshError>,
    },
}

impl IdRefused {
    pub fn code(&self) -> Code {
        match self {
            Self::Changed { .. } => Code::IdChanged,
            Self::Taken { .. } => Code::IdTaken,
            Self::Exhausted { .. } => Code::IdExhausted,
            Self::Unread { source } => source.code(),
        }
    }

    pub fn fields(&self) -> Fields {
        match self {
            Self::Changed { path, .. } | Self::Exhausted { path, .. } => Fields::at(path),
            Self::Taken { path, holder, .. } => Fields {
                target: Some(holder.clone()),
                ..Fields::at(path)
            },
            Self::Unread { .. } => Fields::default(),
        }
    }
}

/// Where each id is held in a board's working tree: each holder's logical
/// path, or its physical path when it has none.
type Holders = HashMap<RecordId, Vec<(String, String)>>;

impl Board {
    /// Whether this board gives records ids: its `min_board` holds
    /// `"ids": true`. A date alone, even one at or after [`IDS_SINCE`],
    /// turns nothing on.
    pub fn ids_on(&self) -> bool {
        (self.config().min_board.as_ref()).is_some_and(crate::version::MinBoard::ids)
    }

    /// Draws each fresh id with `draw` from now on, as a test does to make
    /// one collide.
    pub fn draw_ids(&mut self, draw: impl Fn() -> RecordId + Send + Sync + 'static) {
        self.draw = Draw(IdDraw::new(move || Some(draw())));
        self.give_ids();
    }

    /// Reads the index kept under `cache` when a put must learn which ids
    /// the board holds, rather than one built in memory.
    pub fn index_in(&mut self, cache: Option<PathBuf>) {
        self.cache = cache;
    }

    /// Where the board's working tree holds each of `wanted`, read through
    /// the index after a refresh. The refresh costs what a warm query's
    /// does with the index kept under `cache`; without one, the index is
    /// built in memory, as a query's is.
    fn holders(&self, wanted: &HashSet<RecordId>) -> Result<Holders, RefreshError> {
        let index = self.index(self.cache.as_deref())?;
        let (holders, _, _) = transact(index, |writer| {
            let refresh = self.refresh(writer)?;
            self.trace.borrow_mut().count("parsed", refresh.work.parsed);
            let mut holders = Holders::new();
            for entry in &refresh.entries {
                let Some(id) = (refresh.facts.get(&entry.path))
                    .and_then(|held| held.fact.id.as_ref())
                    .filter(|id| wanted.contains(id))
                    .cloned()
                else {
                    continue;
                };
                let shown = (entry.logical.as_ref())
                    .map_or_else(|| entry.path.clone(), ToString::to_string);
                holders
                    .entry(id)
                    .or_default()
                    .push((entry.path.clone(), shown));
            }
            Ok((holders, Vec::new()))
        })?;
        Ok(holders)
    }

    /// The bytes each of `prepared` writes, with the id decided: the one it
    /// gives, else the one its file holds, else the one a record that
    /// `removed` takes away with the same body holds, else in an id board a
    /// fresh one. Refuses an id that differs from the one its file holds,
    /// or that another path holds and the put does not remove.
    pub(crate) fn identified<'p>(
        &self,
        prepared: &'p [Prepared],
        removed: &[Removal],
    ) -> Result<Vec<Cow<'p, [u8]>>, Failure> {
        let mut decided: Vec<Option<(RecordId, Check)>> = Vec::with_capacity(prepared.len());
        let mut refused = Vec::new();
        let mut moved = self.moved(removed);
        for (at, item) in prepared.iter().enumerate() {
            let decision = if item.admitted.takes_id {
                self.decide_id(item, &mut moved)
            } else {
                Ok(None)
            };
            match decision {
                Ok(decision) => decided.push(decision),
                Err(error) => {
                    refused.push((at, PutError::Id(Box::new(error))));
                    decided.push(None);
                }
            }
        }
        let wanted: HashSet<RecordId> = (decided.iter().flatten())
            .filter(|(_, check)| *check != Check::Kept)
            .map(|(id, _)| id.clone())
            .collect();
        let unread = |source| {
            Failure::Error(PutError::Id(Box::new(IdRefused::Unread {
                source: Box::new(source),
            })))
        };
        let mut holders = if wanted.is_empty() {
            Holders::new()
        } else {
            self.holders(&wanted).map_err(unread)?
        };
        let freed: HashSet<&str> = removed
            .iter()
            .map(|removal| removal.file.as_str())
            .collect();
        let mut claimed: HashMap<RecordId, &LogicalPath> = HashMap::new();
        for (at, (item, decision)) in prepared.iter().zip(&mut decided).enumerate() {
            let Some((id, check)) = decision else {
                continue;
            };
            let held = |holders: &Holders, id: &RecordId| -> Option<String> {
                let elsewhere = (holders.get(id).into_iter().flatten())
                    .find(|(file, _)| *file != item.target.path && !freed.contains(file.as_str()));
                elsewhere
                    .map(|(_, shown)| shown.clone())
                    .or_else(|| claimed.get(id).map(ToString::to_string))
            };
            if *check == Check::Fresh {
                let mut tries = 0;
                while held(&holders, id).is_some() {
                    tries += 1;
                    if let Some(drawn) = (tries <= REDRAWS).then(|| self.draw.0.draw()).flatten() {
                        // A redrawn id is looked up alone: a fresh id is
                        // held elsewhere about once in 2^64 draws.
                        if !holders.contains_key(&drawn) {
                            let looked = self.holders(&HashSet::from([drawn.clone()]));
                            holders.extend(looked.map_err(unread)?);
                        }
                        *id = drawn;
                    } else {
                        let path = item.path.clone();
                        let error = IdRefused::Exhausted { path, tries };
                        refused.push((at, PutError::Id(Box::new(error))));
                        break;
                    }
                }
            } else if let Some(holder) = held(&holders, id) {
                let (path, id) = (item.path.clone(), id.clone());
                let error = IdRefused::Taken { path, id, holder };
                refused.push((at, PutError::Id(Box::new(error))));
            }
            claimed.insert(id.clone(), &item.path);
        }
        let written: Vec<Cow<'p, [u8]>> = (prepared.iter().zip(decided))
            .map(|(item, decision)| written(item, decision.map(|(id, _)| id)))
            .collect();
        // The id adds bytes the put's own size check did not see.
        for (at, (item, bytes)) in prepared.iter().zip(&written).enumerate() {
            if bytes.len() > MAX_RECORD_BYTES && item.canonical.len() <= MAX_RECORD_BYTES {
                let (path, bytes) = (item.path.clone(), bytes.len());
                refused.push((at, PutError::TooLarge { path, bytes }));
            }
        }
        if !refused.is_empty() {
            refused.sort_by_key(|(at, _)| *at);
            return Err(Failure::Lines(refused));
        }
        Ok(written)
    }

    /// The id `item` writes, and what must be checked of it, or `None`.
    fn decide_id(
        &self,
        item: &Prepared,
        moved: &mut Vec<(RecordId, Vec<u8>)>,
    ) -> Result<Option<(RecordId, Check)>, IdRefused> {
        let stored = self.stored_id(&item.target.path);
        Ok(match (item.admitted.id.clone(), stored) {
            (Some(given), Some(stored)) if given != stored => {
                return Err(IdRefused::Changed {
                    path: item.path.clone(),
                    stored,
                    given,
                });
            }
            (Some(given), Some(_)) => Some((given, Check::Kept)),
            (Some(given), None) => Some((given, Check::Given)),
            (None, Some(stored)) => Some((stored, Check::Kept)),
            (None, None) => {
                let found = moved.iter().position(|(_, body)| *body == item.canonical);
                match found {
                    Some(at) => Some((moved.remove(at).0, Check::Kept)),
                    None if self.ids_on() => self.draw.0.draw().map(|id| (id, Check::Fresh)),
                    None => None,
                }
            }
        })
    }

    /// The id of the record in the working tree at the `/`-separated
    /// physical `path`, when it holds one.
    fn stored_id(&self, path: &str) -> Option<RecordId> {
        let Ok(Working::Read(contents)) = self.repository().read_working(path) else {
            return None;
        };
        classify(path, Some(&contents.bytes)).id().cloned()
    }

    /// Each record that `removed` takes away and that holds an id, with its
    /// body apart from the id, which a record written in the same put with
    /// that body moves: a JSON record's value in canonical form, and a
    /// Markdown record's whole text without its `$id` line.
    fn moved(&self, removed: &[Removal]) -> Vec<(RecordId, Vec<u8>)> {
        let read = |removal: &Removal| {
            let Ok(Working::Read(contents)) = self.repository().read_working(&removal.file) else {
                return None;
            };
            let classified = classify(&removal.file, Some(&contents.bytes));
            let id = classified.id().cloned()?;
            let body = match Role::of(&removal.file) {
                Some(Role::Markdown) => frontmatter_without_id(&contents.bytes)?,
                _ => canonical_json(&value(classified)?).into_bytes(),
            };
            Some((id, body))
        };
        removed.iter().filter_map(read).collect()
    }
}

/// The value of a classified record.
fn value(classified: Classified) -> Option<Value> {
    match classified.content {
        board_model::Content::Record { value, .. }
        | board_model::Content::Pointer { value, .. } => Some(value),
        _ => None,
    }
}

/// What a put must check of the id it decided for a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    /// The record's file, or one the put removes, holds it already.
    Kept,
    /// The record gives it, and no other path may hold it.
    Given,
    /// Drawn now: drawn again while another path holds it.
    Fresh,
}

/// The bytes `item` writes holding `id`: a JSON record in canonical form
/// with `$id`, a Markdown record with `$id` first in its frontmatter.
fn written(item: &Prepared, id: Option<RecordId>) -> Cow<'_, [u8]> {
    let canonical = Cow::Borrowed(item.canonical.as_slice());
    let Some(id) = id else {
        return canonical;
    };
    match Role::of(&item.target.path) {
        Some(Role::Markdown) if item.admitted.id.is_none() => {
            frontmatter_with_id(&item.canonical, &id).map_or(canonical, Cow::Owned)
        }
        Some(Role::Markdown) => canonical,
        _ => Cow::Owned(
            canonical_json(&with_id(item.admitted.value.clone(), Some(&id))).into_bytes(),
        ),
    }
}

/// One id's paths in one source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub id: RecordId,
    /// Each path that holds the id: its logical path from the root board,
    /// or its path in the source when it has none.
    pub paths: Vec<String>,
}

/// The statement that finds each of `ids` in `source`: two index probes
/// each, the blob that holds the id and then the entries that hold the blob.
/// Bytes read at a typed and an untyped path have a `blobs` row for each
/// reading, so each path is listed once.
fn locating(ids: &[RecordId], source: &Source) -> String {
    let ids: Vec<String> = ids.iter().map(|id| literal(id.as_str())).collect();
    let source = literal(&board_index::source_name(source));
    format!(
        "SELECT DISTINCT b.id, coalesce(e.logical, e.path) AS path FROM main.blobs AS b \
         JOIN entries AS e ON e.blob = b.blob AND e.role = b.role AND e.id = b.id \
         WHERE b.id IN ({}) AND e.source = {source} ORDER BY b.id, path",
        ids.join(", ")
    )
}

/// Each of `ids` with the paths `report`, the rows of [`locating`], gives
/// it, in the order asked and once each.
fn located(ids: &[RecordId], report: &QueryReport) -> Vec<Located> {
    let mut found: HashMap<&str, Vec<String>> = HashMap::new();
    for row in &report.rows {
        if let [Value::String(id), Value::String(path)] = row.as_slice() {
            found.entry(id.as_str()).or_default().push(path.clone());
        }
    }
    let mut seen = HashSet::new();
    (ids.iter())
        .filter(|id| seen.insert(id.as_str()))
        .map(|id| Located {
            id: id.clone(),
            paths: found.remove(id.as_str()).unwrap_or_default(),
        })
        .collect()
}

impl Board {
    /// Each of `ids` with the paths in `source` that hold it, read through
    /// the index kept under `cache`.
    pub fn locate_ids(
        &self,
        ids: &[RecordId],
        source: &Source,
        cache: Option<&Path>,
    ) -> Result<Vec<Located>, QueryError> {
        locate_with(ids, source, |sql| {
            self.query(sql, crate::MAX_LIMIT, None, cache)
        })
    }
}

/// Each of `ids` with the paths in `source` that hold it, from the rows
/// `query` gives for the statement [`locating`] writes.
pub(crate) fn locate_with(
    ids: &[RecordId],
    source: &Source,
    query: impl FnOnce(&str) -> Result<QueryReport, QueryError>,
) -> Result<Vec<Located>, QueryError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(located(ids, &query(&locating(ids, source))?))
}

impl From<&IdRefused> for Refusal {
    fn from(refused: &IdRefused) -> Self {
        Self::new(refused.code(), refused, &refused.fields())
    }
}

impl Board {
    /// Degrades each record of the working tree in `checked` that `check`
    /// finds wrong by its id, when nothing else is wrong with it: one
    /// without an id in an id board is `board::id::missing`, and one whose
    /// id another path of the board holds is `board::id::duplicate`.
    /// `facts` holds every entry of the working tree, in scope or not, so
    /// a duplicate outside the scope is still found.
    pub(crate) fn check_ids(
        &self,
        checked: &mut [crate::Checked],
        facts: &HashMap<String, crate::index::Indexed>,
    ) {
        let mut holders: HashMap<&RecordId, Vec<&str>> = HashMap::new();
        for (path, indexed) in facts {
            if let Some(id) = &indexed.fact.id {
                holders.entry(id).or_default().push(path);
            }
        }
        let on = self.ids_on();
        for entry in checked.iter_mut() {
            let ok = entry.status == board_tree::Status::Ok;
            let Some(fact) = (facts.get(&entry.path)).map(|indexed| &indexed.fact) else {
                continue;
            };
            if !ok || entry.source != Source::WorkingTree {
                continue;
            }
            // A record whose `$type` this board's `types` gave it takes no id
            // unless it holds one; a file that names its own `$type` does
            // (docs/architecture/records/typing.md).
            let takes =
                !fact.mapped && fact.record_type.as_ref().is_some_and(board_model::takes_id);
            let (code, reason, at) = match &fact.id {
                None if on && takes => (
                    Code::IdMissing,
                    "has no `$id`, and this board gives every record one".to_owned(),
                    None,
                ),
                None => continue,
                Some(id) => {
                    let others: Vec<&str> = (holders.get(id).into_iter().flatten())
                        .copied()
                        .filter(|other| *other != entry.path)
                        .collect();
                    if others.is_empty() {
                        continue;
                    }
                    let mut others: Vec<String> = (others.into_iter())
                        .map(|other| format!("/{}", other.strip_suffix(".json").unwrap_or(other)))
                        .collect();
                    others.sort_unstable();
                    let reason =
                        format!("holds the id {id}, which {} holds too", others.join(", "));
                    let at = others[0].parse().ok();
                    (Code::IdDuplicate, reason, at)
                }
            };
            entry.status = board_tree::Status::Degraded(code);
            entry.detail = Some(crate::Detail {
                reason,
                failures: 1,
                at,
                ..crate::Detail::default()
            });
        }
    }
}

#[cfg(test)]
mod tests;
