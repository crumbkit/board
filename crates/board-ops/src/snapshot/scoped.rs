//! A run limited to one folder: it reads the working tree's kept decision
//! and the kept rows of each mounted source its scope reaches, and reports
//! the rows in its scope (docs/architecture/performance/warm/index.md).

use std::collections::HashMap;

use board_index::Writer;
use board_model::{BlobSet, LogicalPath, ObjectId, Source};
use board_tree::{Entry, Listings, Mounted, Scopes, in_scope};

use super::decide::{self, Decisions, Keep};
use super::partial::{Again, Heads, Slotted};
use super::{Cycles, Facts, Need};
use crate::board::Board;
use crate::index::{RefreshError, Refreshed, Validating, busy};

impl Board {
    /// Decides the working tree for a run scoped by `keep`. When the slot
    /// is one change behind and allows it ([`Board::again`]), it decides
    /// again the entries the change could alter, with the whole tree in
    /// scope, keeps the slot, and reports the slot's rows `keep` admits;
    /// when another process holds the index's write lock, it reports those
    /// rows without keeping them, rather than wait. Otherwise it decides
    /// the entries in scope and neither reads nor writes the slot.
    pub(super) fn decide_scoped(
        &self,
        read: (&Writer, &BlobSet, &Scopes, &Cycles),
        (entries, facts, listings, head): (&[Entry], &mut Facts, Listings, Option<ObjectId>),
        slotted: Option<&Slotted>,
        (need, validating): (Need, &mut Validating<'_>),
        (decided, work): (&mut Decisions, &mut Refreshed),
        keep: &dyn Fn(&str, Option<&LogicalPath>) -> bool,
    ) -> Result<(), RefreshError> {
        let (writer, plain, _, cycles) = read;
        let again = match slotted.filter(|_| need.reads_kept()) {
            Some(slotted) => {
                Self::again(writer, slotted, entries, facts)?.map(|again| (slotted, again))
            }
            None => None,
        };
        let partial = match again {
            Some((slotted, again)) => {
                let heads = self.heads(writer, (slotted, head), (entries, &again.only), work)?;
                heads.map(|(heads, flipped)| (slotted, again, heads, flipped))
            }
            None => None,
        };
        let Some((slotted, Again { only, removed }, mut heads, flipped)) = partial else {
            let timed = self.timed("snapshot.head");
            let mut heads = Heads::Listed(self.head(writer, head, &mut work.trees)?);
            drop(timed);
            let listed = (entries, facts, listings, &mut heads);
            self.decide_worktree(read, listed, (None, None, validating), decided, work)?;
            return Ok(());
        };
        let whole: Scopes = HashMap::from([(Source::WorkingTree, vec![None])]);
        let again = (Some(&only), Some(&slotted.crossings), validating);
        let listed = (entries, facts, listings, &mut heads);
        let read = (writer, plain, &whole, cycles);
        let rows = self.decide_worktree(read, listed, again, decided, work)?;
        if !rows.storable {
            // Every entry was decided, and none is kept.
            (decided.checked).retain(|row| keep(&row.path, row.logical.as_ref()));
            (decided.resolved).retain(|row| keep(&row.path, row.logical.as_ref()));
            (decided.references).retain(|row| keep(&row.path, row.logical.as_ref()));
            return Ok(());
        }
        let gone: Vec<&str> = (only.iter().chain(&removed)).map(String::as_str).collect();
        let inputs = (&rows.inputs[..], &flipped[..]);
        match Self::keep_slot(writer, (slotted, Some(&gone)), inputs, decided) {
            Ok(()) => Self::report_slot(writer, slotted, need, decided, Some(keep)),
            Err(error) if need.reports_kept() && busy(&error) => {
                let unkept = (slotted, &gone[..], &flipped[..]);
                Self::unkept_slot(writer, unkept, need, decided, keep)
            }
            Err(error) => Err(error),
        }
    }

    /// Reads into `decided` the kept rows in scope of `mounted` when the
    /// index keeps its decision and the scope reaches it, or decides it
    /// when it was walked ([`Board::decide_mounted`]), and records that the
    /// run reached it.
    pub(super) fn decide_source(
        &self,
        read: (&Writer, &BlobSet, &Scopes, &Cycles),
        mounted: &Mounted<Facts>,
        need: Need,
        (decided, work): (&mut Decisions, &mut Refreshed),
    ) -> Result<(), RefreshError> {
        let (writer, _, scopes, _) = read;
        let source = Source::Commit(mounted.commit);
        let read_kept = need.reads_kept() && mounted.kept;
        // A source was not walked when its decision is kept or the scope
        // does not reach it.
        let Some(walked) = (mounted.walked.as_ref()).filter(|_| !read_kept) else {
            let key = mounted.key.as_ref().filter(|_| mounted.kept);
            let reached = scopes.contains_key(&source);
            if let Some(key) = key.filter(|_| read_kept && reached) {
                work.kept += 1;
                // A source only partly in scope reports its rows in it.
                let within = |path: &str, logical: Option<&LogicalPath>| {
                    in_scope(scopes, &source, inside(mounted, path, logical).as_ref())
                };
                let keep: Keep<'_> = (!mounted.whole).then_some(&within as _);
                decided.read_kept(writer, (&decide::board(mounted), key), need, keep)?;
            }
            writer.reach(&source, key, Some(&mounted.scan))?;
            return Ok(());
        };
        work.pointers_read += self.decide_mounted(read, mounted, walked, decided)?;
        Ok(())
    }
}

/// The logical path inside `mounted` of its kept row at the physical
/// `path`, which `logical` names from the root: `logical` without the
/// mount's route, or for a row with no path from the root, the one its
/// physical path gives.
fn inside(
    mounted: &Mounted<Facts>,
    path: &str,
    logical: Option<&LogicalPath>,
) -> Option<LogicalPath> {
    let Some(logical) = logical else {
        return LogicalPath::of_physical(path).ok();
    };
    match mounted.route.as_str() {
        "/" => Some(logical.clone()),
        route => match logical.as_str().strip_prefix(route)? {
            "" => Some(LogicalPath::root()),
            rest => rest.parse().ok(),
        },
    }
}
