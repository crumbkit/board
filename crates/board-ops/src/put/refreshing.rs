//! The refresh of a built-in plugin's schemas that a put makes when its
//! records have a type the plugin ships (docs/plugins/lifecycle/updating.md).

use std::collections::{HashMap, HashSet};

use board_model::RecordType;
use board_tree::{Lock, Resolver};
use board_validate::Schema;

use super::{Prepared, PutError, Schemas};
use crate::Board;
use crate::refresh::{Line, Planned, RefreshFailed};
use crate::types::schema_at;

/// A put's refresh: the schema lines it plans for the plugins whose types
/// its records have, each plugin planned once.
#[derive(Debug, Default)]
pub(crate) struct Refreshing {
    /// Resolved plugins and each type an enabled plugin ships, with its index,
    /// read on the first lookup.
    shipped: Option<(
        Vec<crate::plugins::ResolvedPlugin>,
        HashMap<RecordType, usize>,
    )>,
    planned: HashSet<usize>,
    lines: Vec<Line>,
    failed: Option<RefreshFailed>,
}

impl Schemas<'_> {
    /// Schemas that refresh a built-in plugin's schemas when a record has
    /// a type the plugin ships: each record is then checked against the
    /// shipped schema, and [`Schemas::beside`] adds the lines to write in
    /// the put's commit.
    pub(crate) fn refreshing() -> Self {
        Self {
            refresh: Some(Refreshing::default()),
            ..Self::default()
        }
    }

    /// Plans the refresh of the plugin that ships `record_type` the first
    /// time a refreshing put looks the type up, and holds each schema it
    /// replaces as the shipped one.
    pub(super) fn refresh_for(&mut self, board: &Board, record_type: &RecordType) {
        if let Some(refresh) = &mut self.refresh
            && !self.held.contains_key(record_type)
        {
            for (shipped, schema) in board.refreshing(refresh, record_type) {
                self.held.insert(shipped, Ok(schema));
                self.compiled += 1;
            }
        }
    }

    /// Plans no refresh for the plugin that ships `record_type`, because a
    /// batch line writes that type's schema: the plugin's stale schemas are
    /// replaced together or not at all, and the batch's records are checked
    /// against the board's copies and the batch's schema lines.
    pub(super) fn hold_back(&mut self, board: &Board, record_type: &RecordType) {
        if let Some(refresh) = &mut self.refresh {
            let (_, shipped) = (refresh.shipped).get_or_insert_with(|| board.shipped_types());
            if let Some(&index) = shipped.get(record_type) {
                refresh.planned.insert(index);
            }
        }
    }

    /// `prepared`, then the schema lines the refresh planned, each written
    /// in `view` under `lock` unless one of `prepared` writes its path. The
    /// lines never go stale under the lock, so a write's failures keep
    /// their indexes.
    pub(crate) fn beside(
        &mut self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        mut prepared: Vec<Prepared>,
    ) -> Result<Vec<Prepared>, PutError> {
        let Some(refresh) = &mut self.refresh else {
            return Ok(prepared);
        };
        if let Some(failed) = refresh.failed.take() {
            return Err(match failed {
                RefreshFailed::Put(error) => error,
                RefreshFailed::Records(error) => PutError::Records(Box::new(error)),
            });
        }
        for line in std::mem::take(&mut refresh.lines) {
            let path = schema_at(&line.record_type)?;
            let item = Board::schema(lock, view, path, line.expect, &line.schema)?;
            if !(prepared.iter()).any(|other| other.target.path == item.target.path) {
                prepared.push(item);
            }
        }
        Ok(prepared)
    }
}

impl Board {
    /// Plans the refresh of the plugin that ships `record_type`, when an
    /// enabled built-in plugin does and `refreshing` has not planned it, and
    /// returns each schema the plan replaces, compiled, for the put to
    /// check its records against. A plan whose records need an older copy
    /// replaces nothing, so the put goes on against the board's copies.
    pub(crate) fn refreshing(
        &self,
        refreshing: &mut Refreshing,
        record_type: &RecordType,
    ) -> Vec<(RecordType, Schema)> {
        let (resolved, shipped) = (refreshing.shipped).get_or_insert_with(|| self.shipped_types());
        let Some(&index) = shipped.get(record_type) else {
            return Vec::new();
        };
        if !refreshing.planned.insert(index) || refreshing.failed.is_some() {
            return Vec::new();
        }
        let plugin = &resolved[index];
        let schemas = plugin.schemas();
        if self.stale(&schemas).is_empty() {
            return Vec::new();
        }
        let Some(manifest) = plugin.manifest() else {
            return Vec::new();
        };
        match self.plan(&manifest.name, &schemas) {
            Ok(Planned::Lines(lines)) => (lines.into_iter())
                .map(|(line, compiled)| {
                    let record_type = line.record_type.clone();
                    refreshing.lines.push(line);
                    (record_type, compiled)
                })
                .collect(),
            Ok(Planned::Current | Planned::Needed(_)) => Vec::new(),
            Err(failed) => {
                refreshing.failed = Some(failed);
                Vec::new()
            }
        }
    }
}
