//! A prune in limited steps: each writing run that finds the index doubled,
//! or a prune under way, takes one step and records the next in `state`
//! (docs/architecture/performance/warm/index.md, Pruning in steps).

use rusqlite::{OptionalExtension, params};

use crate::open::IndexError;
use crate::schema::{
    COUNTED, GROUPS, Group, MERGE_BODIES_FTS, MERGE_SHARE, MERGED, UNKEPT_BODY_BYTES, UNMERGED,
    WALKED,
};
use crate::store::Writer;

impl Writer {
    /// Takes one step of the prune under way, or begins one when the index
    /// has at least doubled in pages since the last prune, so pruning costs
    /// work in proportion to growth. A new index records its size instead,
    /// so it does not prune what it just built. Each step's work is limited
    /// (`Limits::STEP`), and `state` records where the next writing run
    /// goes on. Returns the rows it deleted.
    pub fn prune_step(&self) -> Result<usize, IndexError> {
        self.prune_step_within(&Limits::STEP)
    }

    /// [`Writer::prune_step`] within `limits`.
    pub(crate) fn prune_step_within(&self, limits: &Limits) -> Result<usize, IndexError> {
        self.drain()?;
        if self.pruning()?.is_none() {
            let recorded = self.state_value("pruned_pages")?;
            let pages = self.pages()?;
            match recorded.and_then(|value| value.parse::<i64>().ok()) {
                Some(recorded) if pages < 2 * recorded => return Ok(0),
                Some(_) => self.begin_prune()?,
                None => {
                    self.record(pages)?;
                    return Ok(0);
                }
            }
        }
        self.step(limits)
    }

    /// Runs a whole prune now: every step, each without a limit. Deletes
    /// every fact that no source's tree and no working-tree file reaches,
    /// merges `bodies_fts` when enough body bytes have gone since its last
    /// merge, gives the freed pages back to the file, and records its size.
    /// Returns the rows it deleted.
    pub fn prune(&self) -> Result<usize, IndexError> {
        self.drain()?;
        self.begin_prune()?;
        let mut deleted = 0;
        while self.pruning()?.is_some() {
            deleted += self.step(&Limits::WHOLE)?;
        }
        Ok(deleted)
    }

    /// Begins a prune at its first step.
    pub(crate) fn begin_prune(&self) -> Result<(), IndexError> {
        self.set_pruning(GROUPS[0].name, "")
    }

    /// The step of the prune under way and the unit it stopped after, or
    /// `None` when no prune is under way.
    fn pruning(&self) -> Result<Option<(String, String)>, IndexError> {
        let Some(step) = self.state_value("prune_step")? else {
            return Ok(None);
        };
        let at = self.state_value("prune_at")?.unwrap_or_default();
        Ok(Some((step, at)))
    }

    fn set_pruning(&self, step: &str, at: &str) -> Result<(), IndexError> {
        let mut statement = self
            .connection()
            .prepare_cached("INSERT OR REPLACE INTO main.state (key, value) VALUES (?1, ?2)")?;
        statement.execute(["prune_step", step])?;
        statement.execute(["prune_at", at])?;
        Ok(())
    }

    /// Ends the prune under way, recording the index's size.
    fn end_prune(&self) -> Result<(), IndexError> {
        self.connection().execute(
            "DELETE FROM main.state WHERE key IN ('prune_step', 'prune_at')",
            [],
        )?;
        self.record(self.pages()?)
    }

    fn state_value(&self, key: &str) -> Result<Option<String>, IndexError> {
        Ok(self
            .connection()
            .prepare_cached("SELECT value FROM main.state WHERE key = ?1")?
            .query_row([key], |row| row.get(0))
            .optional()?)
    }

    /// Takes one step of the prune under way within `limits`. A fact step
    /// that finds its table empty past where it stopped goes on to the next
    /// fact step in the same run, as that costs one lookup. Returns the rows it
    /// deleted.
    fn step(&self, limits: &Limits) -> Result<usize, IndexError> {
        loop {
            let Some((name, at)) = self.pruning()? else {
                return Ok(0);
            };
            let position = GROUPS.iter().position(|group| group.name == name);
            let (next, deleted) = match (position, name.as_str()) {
                (Some(position), _) => {
                    let after = GROUPS.get(position + 1).map_or("merge", |next| next.name);
                    // The merge and the vacuum are steps of their own.
                    let empty = GROUPS.get(position + 1).map_or(Some(0), |_| None);
                    let group = &GROUPS[position];
                    let rows = (limits.rows / group.share).max(1);
                    match self.delete_window(group, &at, rows)? {
                        Window::Empty => (Some(after.to_owned()), empty),
                        Window::Last(deleted) => (Some(after.to_owned()), Some(deleted)),
                        Window::More { deleted, last } => {
                            self.set_pruning(&name, &last)?;
                            return Ok(deleted);
                        }
                    }
                }
                (None, "merge") => {
                    if self.merge(limits.merge)? {
                        return Ok(0);
                    }
                    (Some("vacuum".to_owned()), Some(0))
                }
                (None, "vacuum") => {
                    if self.vacuum(limits.pages)? {
                        return Ok(0);
                    }
                    (None, Some(0))
                }
                // A step this build does not know: begin again.
                (None, _) => (Some(GROUPS[0].name.to_owned()), None),
            };
            match next {
                Some(next) => self.set_pruning(&next, "")?,
                None => self.end_prune()?,
            }
            if let Some(deleted) = deleted {
                return Ok(deleted);
            }
        }
    }

    /// Deletes the unreached rows of the units in `group`'s window of at
    /// most `rows` rows after the unit `at`.
    fn delete_window(&self, group: &Group, at: &str, rows: i64) -> Result<Window, IndexError> {
        let (first, last, read): (Option<String>, Option<String>, i64) = self
            .connection()
            .prepare_cached(group.window)?
            .query_row(params![at, rows], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
        let (Some(first), Some(last)) = (first, last) else {
            return Ok(Window::Empty);
        };
        let first = first.as_str();
        self.keep_range(group, first, &last)?;
        let listed = self.listed.get().map(|scan| scan.hex());
        let gone: i64 = if group.name == "bodies" {
            self.connection()
                .prepare_cached(UNKEPT_BODY_BYTES)?
                .query_row(params![first, last], |row| row.get(0))?
        } else {
            0
        };
        let mut deleted = 0;
        for sql in group.deletes {
            let mut statement = self.connection().prepare_cached(sql)?;
            deleted += if statement.parameter_count() == 3 {
                statement.execute(params![first, last, listed])?
            } else {
                statement.execute(params![first, last])?
            };
        }
        if gone > 0 {
            self.connection()
                .query_row(UNMERGED, [gone], |row| row.get::<_, i64>(0))?;
        }
        if deleted > 0 {
            self.connection().execute(COUNTED, [])?;
        }
        Ok(if read >= rows {
            Window::More { deleted, last }
        } else {
            Window::Last(deleted)
        })
    }

    /// Fills `temp.kept` with what `group`'s deletes need to know is reached
    /// between the units `first` and `last`, as [`Group::kept`] says.
    pub(crate) fn keep_range(
        &self,
        group: &Group,
        first: &str,
        last: &str,
    ) -> Result<(), IndexError> {
        if group.kept.is_empty() {
            return Ok(());
        }
        self.connection().execute_batch(WALKED)?;
        for sql in group.kept {
            self.connection()
                .prepare_cached(sql)?
                .execute(params![first, last])?;
        }
        Ok(())
    }

    /// Merges `bodies_fts` by at most `pages` pages when enough body bytes
    /// have gone since its last merge. Returns whether merging remains.
    fn merge(&self, pages: i64) -> Result<bool, IndexError> {
        let unmerged: i64 = self
            .state_value("unmerged_body_bytes")?
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        if unmerged == 0 || unmerged.saturating_mul(MERGE_SHARE) < self.bytes()? {
            return Ok(false);
        }
        let before = self.connection().total_changes();
        self.connection().execute(MERGE_BODIES_FTS, [pages])?;
        // FTS5 counts no more than one change for a merge that found
        // nothing to merge.
        if self.connection().total_changes() - before >= 2 {
            return Ok(true);
        }
        self.connection().execute(MERGED, [])?;
        Ok(false)
    }

    /// Gives at most `pages` free pages back to the file. Returns whether
    /// free pages remain.
    fn vacuum(&self, pages: i64) -> Result<bool, IndexError> {
        // Each row frees one page, so it runs to the end.
        let sql = format!("PRAGMA main.incremental_vacuum({pages})");
        let mut vacuum = self.connection().prepare(&sql)?;
        let mut freed = vacuum.query([])?;
        while freed.next()?.is_some() {}
        drop(freed);
        let free: i64 = self
            .connection()
            .query_row("PRAGMA main.freelist_count", [], |row| row.get(0))?;
        Ok(free > 0)
    }

    /// Records `pages` as the index's size after the last prune.
    fn record(&self, pages: i64) -> Result<(), IndexError> {
        self.connection().execute(
            "INSERT OR REPLACE INTO main.state (key, value) VALUES ('pruned_pages', ?1)",
            [pages.to_string()],
        )?;
        Ok(())
    }

    /// The index's size in bytes.
    fn bytes(&self) -> Result<i64, IndexError> {
        let size: i64 = self
            .connection()
            .query_row("PRAGMA main.page_size", [], |row| row.get(0))?;
        Ok(self.pages()?.saturating_mul(size))
    }

    /// The index's size in pages.
    fn pages(&self) -> Result<i64, IndexError> {
        Ok(self
            .connection()
            .query_row("PRAGMA main.page_count", [], |row| row.get(0))?)
    }
}

/// What one prune step may do. A fact step reads at most `rows` rows of its
/// table and deletes the unreached ones, with the rest of the last unit they
/// reach; the merge step writes at most `merge` pages of `bodies_fts`; the
/// vacuum step frees at most `pages` pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub rows: i64,
    pub pages: i64,
    pub merge: i64,
}

impl Limits {
    /// The limits of a step inside a writing command.
    pub(crate) const STEP: Self = Self {
        rows: 10_000,
        pages: 4_096,
        merge: 2_000,
    };
    /// No limit, for a whole prune.
    pub(crate) const WHOLE: Self = Self {
        rows: i64::MAX,
        pages: 2_147_483_647,
        merge: 2_147_483_647,
    };
}

/// What a fact step's window found.
enum Window {
    /// No rows past where the step stopped.
    Empty,
    /// The table's last rows, and the rows it deleted.
    Last(usize),
    /// A full window, the rows it deleted, and its last unit.
    More { deleted: usize, last: String },
}
