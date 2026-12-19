//! The working tree as the last refresh saw it, with what the index holds
//! about each of its blobs, so a warm walk hashes and reads only what
//! changed (docs/architecture/performance/warm/index.md).

use std::cmp::Ordering;
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use board_model::{Code, LogicalPath, ObjectId, Reading, RecordType, Role, Stat};
use board_tree::{Entry, Status};
use rusqlite::{OptionalExtension, params};

use crate::open::IndexError;
use crate::store::{BlobFact, Writer, fact};

mod chunks;

/// One working-tree entry as the last refresh saw it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WorktreeRow {
    /// Where its path is in [`Worktree::paths`].
    path: Range<usize>,
    logical: Logical,
    /// The first problem on the entry's path, or the code it cannot be read
    /// with.
    code: Option<Code>,
    blob: Option<ObjectId>,
    stat: Option<Stat>,
}

/// Stored rows, with their paths one after another.
pub(crate) type Rows = (String, Vec<WorktreeRow>);

/// A row's logical path as stored.
#[derive(Debug, PartialEq, Eq)]
enum Logical {
    /// The one a file has when nothing addresses it otherwise, which its
    /// path gives, so the load copies no text for it.
    Own,
    Stored(Option<String>),
}

/// Whether `logical` is the logical path `path` gives a file when nothing
/// addresses it otherwise: the path after a `/`, without `.json`.
fn own(path: &str, logical: &str) -> bool {
    logical.strip_prefix('/') == Some(path.strip_suffix(".json").unwrap_or(path))
}

/// The working tree as the last refresh saw it, for a walk to ask which
/// files it need not hash again.
#[derive(Debug)]
pub struct Worktree {
    /// Each stored row's path, one after another, so the load makes one
    /// allocation for them.
    paths: String,
    /// Each stored row, in path order.
    rows: Vec<WorktreeRow>,
    /// Where the next path a walk asks about is likeliest to be: after the
    /// last one found, since a walk asks in nearly path order.
    next: usize,
    /// The fact of each stored row's blob in the role its path gives it,
    /// under each type the index read it as, until
    /// [`Worktree::take_facts`] takes them.
    facts: StoredFacts,
    refreshed_ns: Option<i64>,
    started_ns: i64,
    hashed: usize,
    /// Each stored chunk's first path, in order.
    chunks: Vec<String>,
    /// Whether the chunks were a cache miss, so a sync packs every row.
    repack: bool,
}

/// The fact the index holds for each blob of the working tree's stored
/// rows in the role its path gives it, under each type the index read it
/// as, in the order the index keeps blobs.
#[derive(Default)]
pub struct StoredFacts {
    facts: Vec<((ObjectId, Reading), BlobFact)>,
    /// For each value of a blob's first two bytes, where the facts whose
    /// blobs begin with it start, then where the last ends. Blobs are
    /// hashes, so each such run holds about one fact, and finding one reads
    /// no other.
    starts: Vec<usize>,
}

/// A blob's first two bytes, as a number.
fn bucket(blob: &ObjectId) -> usize {
    (blob.as_bytes().first_chunk::<2>()).map_or(0, |lead| usize::from(u16::from_be_bytes(*lead)))
}

impl StoredFacts {
    /// `facts`, in the index's order.
    fn new(facts: Vec<((ObjectId, Reading), BlobFact)>) -> Self {
        let mut starts = Vec::with_capacity(usize::from(u16::MAX) + 2);
        let mut at = 0;
        for value in 0..=usize::from(u16::MAX) + 1 {
            while facts
                .get(at)
                .is_some_and(|((blob, _), _)| bucket(blob) < value)
            {
                at += 1;
            }
            starts.push(at);
        }
        Self { facts, starts }
    }

    /// The fact held for `blob` in `reading`, if the index holds one.
    pub fn get(&self, blob: ObjectId, reading: &Reading) -> Option<&BlobFact> {
        Some(&self.facts[self.find(blob, reading)?].1)
    }

    /// Where the fact for `blob` in `reading` is.
    fn find(&self, blob: ObjectId, reading: &Reading) -> Option<usize> {
        let at = bucket(&blob);
        let (&start, &end) = (self.starts.get(at)?, self.starts.get(at + 1)?);
        let found = self.facts[start..end]
            .binary_search_by(|((held, as_read), _)| order((held, as_read), (&blob, reading)))
            .ok()?;
        Some(start + found)
    }

    /// Where the facts for `blob` read as Markdown are, under each type.
    fn markdown(&self, blob: ObjectId) -> Range<usize> {
        let at = bucket(&blob);
        let (Some(&start), Some(&end)) = (self.starts.get(at), self.starts.get(at + 1)) else {
            return 0..0;
        };
        let held = |((held, reading), _): &((ObjectId, Reading), BlobFact)| {
            *held == blob && reading.role == Role::Markdown
        };
        let first = (start..end).find(|&at| held(&self.facts[at]));
        first.map_or(0..0, |first| {
            first
                ..(first..end)
                    .find(|&at| !held(&self.facts[at]))
                    .unwrap_or(end)
        })
    }

    /// Each blob and reading with its fact, in blob order.
    pub fn iter(&self) -> impl Iterator<Item = (&(ObjectId, Reading), &BlobFact)> {
        self.facts.iter().map(|(key, fact)| (key, fact))
    }

    pub fn len(&self) -> usize {
        self.facts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.facts.is_empty()
    }
}

impl std::fmt::Debug for StoredFacts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

/// How the index orders a blob and reading: by the blob's bytes, as its
/// hex orders, then by the role's spelling, then by the type, the untyped
/// first. The first eight bytes decide nearly every comparison, so they are
/// compared as one number.
fn order(
    (blob, reading): (&ObjectId, &Reading),
    (other, other_read): (&ObjectId, &Reading),
) -> Ordering {
    order_role((blob, reading.role), (other, other_read.role))
        .then_with(|| reading.typed_str().cmp(other_read.typed_str()))
}

/// How the index orders a blob and role: by the blob's bytes, as its hex
/// orders, then by the role's spelling.
fn order_role((blob, role): (&ObjectId, Role), (other, other_role): (&ObjectId, Role)) -> Ordering {
    let lead = |blob: &ObjectId| {
        (blob.as_bytes().first_chunk::<8>()).map_or(0, |lead| u64::from_be_bytes(*lead))
    };
    (lead(blob).cmp(&lead(other)))
        .then_with(|| blob.as_bytes().cmp(other.as_bytes()))
        .then_with(|| rank(role).cmp(&rank(other_role)))
}

/// Where `role` sorts among the roles by its spelling.
pub(crate) const fn rank(role: Role) -> u8 {
    match role {
        Role::Json => 0,
        Role::Markdown => 1,
        Role::ReservedSchema => 2,
        Role::Schema => 3,
    }
}

impl WorktreeRow {
    /// Whether this row holds what a walk found as `entry`, which has the
    /// row's path.
    fn holds(&self, entry: &Entry) -> bool {
        let code = match entry.status {
            Status::Ok => None,
            Status::Degraded(code) => Some(code),
        };
        let logical = entry.logical.as_ref().map(LogicalPath::as_str);
        let logical = match &self.logical {
            Logical::Own => logical.is_some_and(|logical| own(&entry.path, logical)),
            Logical::Stored(stored) => stored.as_deref() == logical,
        };
        logical && self.code == code && self.blob == entry.blob && self.stat == entry.stat
    }
}

impl Worktree {
    /// The fact of each stored row's blob in the role its path gives it,
    /// as [`Writer::blob`] gives it, loaded with the rows. A blob the index
    /// holds no fact for in that role has none.
    pub fn take_facts(&mut self) -> StoredFacts {
        std::mem::take(&mut self.facts)
    }

    /// The blob stored for `path`, if the file can be trusted to hold it
    /// still; otherwise `None`, and the walk hashes the file. A file that
    /// could not be read and has not changed since is tried again, as a cold
    /// rebuild would, but is not counted as hashed.
    pub fn known(&mut self, path: &str, stat: &Stat) -> Option<ObjectId> {
        let row = (self.find(path).map(|at| &self.rows[at]))
            .filter(|row| trusted(row.stat.as_ref(), stat, self.refreshed_ns));
        self.hashed += usize::from(row.is_none());
        row.and_then(|row| row.blob)
    }

    /// Where the row for `path` is, looked for first where the last one
    /// found left off.
    fn find(&mut self, path: &str) -> Option<usize> {
        let paths = &self.paths;
        let at = match self.rows.get(self.next) {
            Some(next) if paths[next.path.clone()] == *path => self.next,
            _ => (self.rows)
                .binary_search_by(|row| paths[row.path.clone()].cmp(path))
                .ok()?,
        };
        self.next = at + 1;
        Some(at)
    }
}

/// Whether a stored blob still holds: the stat is unchanged and, as in git's racy-clean
/// rule, the file was modified in an earlier whole second than the last refresh began.
pub(crate) fn trusted(stored: Option<&Stat>, seen: &Stat, refreshed_ns: Option<i64>) -> bool {
    const SECOND: i64 = 1_000_000_000;
    stored == Some(seen)
        && refreshed_ns
            .is_some_and(|ns| seen.modified_ns.div_euclid(SECOND) < ns.div_euclid(SECOND))
}

impl Writer {
    /// The working tree as the last refresh saw it, with the fact of each
    /// row's blob in the role its path gives it. One ordered scan reads the
    /// rows, one the blobs table and one the links, each matched to the
    /// rows' blobs in blob order here, so the load seeks no blob and hashes
    /// none. The refresh that walks it begins now.
    pub fn worktree(&self) -> Result<Worktree, IndexError> {
        let refreshed_ns: Option<String> = self
            .connection()
            .prepare_cached("SELECT value FROM main.state WHERE key = 'refreshed_ns'")?
            .query_row([], |row| row.get(0))
            .optional()?;
        let ((paths, rows), chunks, repack) = if let Some((rows, chunks)) = self.packed()? {
            (rows, chunks, false)
        } else {
            (self.table_rows()?, Vec::new(), true)
        };
        let mut wanted: Vec<(ObjectId, Role)> = (rows.iter())
            .filter_map(|row| Some((row.blob?, Role::of(&paths[row.path.clone()])?)))
            .collect();
        wanted.sort_unstable_by(|(blob, role), (other, other_role)| {
            order_role((blob, *role), (other, *other_role))
        });
        wanted.dedup();
        let mut facts = self.facts_of(&wanted)?;
        self.links_into(&mut facts)?;
        Ok(Worktree {
            paths,
            rows,
            next: 0,
            facts,
            refreshed_ns: refreshed_ns.and_then(|value| value.parse().ok()),
            started_ns: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| {
                    i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
                }),
            hashed: 0,
            chunks,
            repack,
        })
    }

    /// The rows the chunks hold, with their paths and each chunk's first
    /// path, or `None` when a chunk does not decode, the rows are out of
    /// order, or they number other than the count the last sync stored.
    fn packed(&self) -> Result<Option<(Rows, Vec<String>)>, IndexError> {
        let count: usize = self
            .connection()
            .prepare_cached("SELECT value FROM main.state WHERE key = 'worktree_rows'")?
            .query_row([], |row| row.get::<_, String>(0))
            .optional()?
            .map_or(Some(0), |count| count.parse().ok())
            .unwrap_or(usize::MAX);
        let mut statement = self
            .connection()
            .prepare_cached("SELECT first, rows FROM main.worktree_chunks ORDER BY first")?;
        let (mut paths, mut rows, mut chunks) = (String::new(), Vec::new(), Vec::new());
        let mut query = statement.query([])?;
        while let Some(row) = query.next()? {
            let first = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
            let chunk = row.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?;
            if chunks::decode(chunk, &mut paths, &mut rows).is_none() {
                return Ok(None);
            }
            chunks.push(first.to_owned());
        }
        Ok((rows.len() == count).then_some(((paths, rows), chunks)))
    }

    /// The rows the `worktree` table holds, with their paths.
    pub(crate) fn table_rows(&self) -> Result<Rows, IndexError> {
        let mut statement = self.connection().prepare_cached(
            "SELECT path, logical, code, blob, size, modified_ns, changed_ns, inode, mode
             FROM main.worktree ORDER BY path",
        )?;
        let (mut paths, mut rows) = (String::new(), Vec::new());
        let mut query = statement.query([])?;
        while let Some(row) = query.next()? {
            let path = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
            rows.push(worktree_row(
                row,
                paths.len()..paths.len() + path.len(),
                path,
            )?);
            paths.push_str(path);
        }
        Ok((paths, rows))
    }

    /// The rows the chunks hold, with their paths, as [`Writer::table_rows`]
    /// gives the table's, or `None` on a cache miss.
    #[cfg(test)]
    pub(crate) fn packed_rows(&self) -> Result<Option<Rows>, IndexError> {
        Ok(self.packed()?.map(|(rows, _)| rows))
    }

    /// The fact of each blob and role in `wanted`, which is in the index's
    /// order, that the index holds, under each type it holds, read in one
    /// scan of the blobs table in that order. Only a row whose blob is
    /// wanted has its other columns read, and the scan stops after the last
    /// wanted blob.
    fn facts_of(&self, wanted: &[(ObjectId, Role)]) -> Result<StoredFacts, IndexError> {
        let mut statement = self.connection().prepare_cached(
            "SELECT blob, role, typed, kind, type, code, reason FROM main.blobs
             ORDER BY blob, role, typed",
        )?;
        let mut facts = Vec::with_capacity(wanted.len());
        let mut wanted = wanted.iter().peekable();
        let mut query = statement.query([])?;
        while let Some(row) = query.next()? {
            let text = |at| row.get_ref(at)?.as_str().map_err(rusqlite::Error::from);
            let Some(blob) = ObjectId::from_hex(text(0)?) else {
                continue;
            };
            while (wanted.next_if(|(next, _)| next.as_bytes() < blob.as_bytes())).is_some() {}
            let Some((next, _)) = wanted.peek() else {
                break;
            };
            if *next != blob {
                continue;
            }
            let Some(role) = role(text(1)?) else {
                continue;
            };
            while wanted
                .next_if(|(next, as_role)| order_role((next, *as_role), (&blob, role)).is_lt())
                .is_some()
            {}
            if wanted.peek() != Some(&&(blob, role)) {
                continue;
            }
            let typed = match text(2)? {
                "" => None,
                typed => match RecordType::try_from(typed.to_owned()) {
                    Ok(typed) => Some(typed),
                    Err(_) => continue,
                },
            };
            if let Some(fact) = fact(row, 3)? {
                facts.push(((blob, Reading { role, typed }), fact));
            }
        }
        Ok(StoredFacts::new(facts))
    }

    /// Gives each Markdown fact in `facts` the links its blob holds, in
    /// order. One statement reads the whole table in blob and ordinal
    /// order, which costs less than finding the working tree's blobs in it.
    fn links_into(&self, facts: &mut StoredFacts) -> Result<(), IndexError> {
        let mut statement = self
            .connection()
            .prepare_cached("SELECT blob, destination FROM main.links ORDER BY blob, ordinal")?;
        let mut query = statement.query([])?;
        let mut current: Option<(String, Range<usize>)> = None;
        while let Some(row) = query.next()? {
            let text = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
            let at = match &current {
                Some((last, at)) if last == text => at.clone(),
                _ => {
                    let at = ObjectId::from_hex(text).map_or(0..0, |blob| facts.markdown(blob));
                    current = Some((text.to_owned(), at.clone()));
                    at
                }
            };
            if !at.is_empty() {
                let link: String = row.get(1)?;
                for at in at {
                    facts.facts[at].1.links.push(link.clone());
                }
            }
        }
        Ok(())
    }

    /// Stores the `entries` a walk of `worktree` found in place of what it
    /// held, and returns how many files the walk hashed. When it hashed or
    /// this records anything, files must predate this refresh's start to be
    /// trusted; keeping the older start trusts no file it did not.
    pub fn sync_worktree(
        &self,
        worktree: Worktree,
        entries: &[Entry],
    ) -> Result<usize, IndexError> {
        let mut changed = worktree.hashed > 0 || worktree.repack;
        let mut worktree = Worktree {
            next: 0,
            ..worktree
        };
        let mut sorted: Vec<&Entry> = entries.iter().collect();
        if !sorted.is_sorted_by(|entry, next| entry.path < next.path) {
            // The last entry for a path is the one stored, as the table's
            // INSERT OR REPLACE keeps it.
            sorted.sort_by(|entry, other| entry.path.cmp(&other.path));
            sorted.dedup_by(|later, earlier| {
                let same = later.path == earlier.path;
                if same {
                    *earlier = *later;
                }
                same
            });
        }
        if worktree.repack || worktree.chunks.is_empty() {
            if worktree.repack {
                (self.connection()).execute("DELETE FROM main.worktree_chunks", [])?;
            }
            worktree.chunks = vec![String::new()];
        }
        let mut dirty = vec![worktree.repack; worktree.chunks.len()];
        let mut seen = vec![false; worktree.rows.len()];
        for entry in entries {
            let at = worktree.find(&entry.path);
            if let Some(at) = at {
                seen[at] = true;
            }
            if at.is_some_and(|at| worktree.rows[at].holds(entry)) {
                continue;
            }
            changed = true;
            dirty[chunks::chunk_of(&worktree.chunks, &entry.path)] = true;
            let stat = entry.stat.as_ref();
            let code = match entry.status {
                Status::Ok => None,
                Status::Degraded(code) => Some(code),
            };
            self.connection()
                .prepare_cached(
                    "INSERT OR REPLACE INTO main.worktree
                 (path, logical, code, blob, size, modified_ns, changed_ns, inode, mode)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )?
                .execute(params![
                    entry.path,
                    entry.logical.as_ref().map(LogicalPath::as_str),
                    code.map(Code::as_str),
                    entry.blob.map(|blob| blob.to_string()),
                    stat.map(|stat| stat.size.cast_signed()),
                    stat.map(|stat| stat.modified_ns),
                    stat.map(|stat| stat.changed_ns),
                    stat.map(|stat| stat.inode.cast_signed()),
                    stat.map(|stat| stat.mode),
                ])?;
        }
        let gone = (worktree.rows.iter().zip(&seen)).filter(|(_, seen)| !**seen);
        for (row, _) in gone {
            let path = &worktree.paths[row.path.clone()];
            self.connection()
                .prepare_cached("DELETE FROM main.worktree WHERE path = ?1")?
                .execute([path])?;
            dirty[chunks::chunk_of(&worktree.chunks, path)] = true;
            changed = true;
        }
        for at in (0..dirty.len()).filter(|&at| dirty[at]) {
            self.write_chunk(&worktree.chunks, at, &sorted)?;
        }
        if changed {
            self.connection()
                .prepare_cached(
                    "INSERT OR REPLACE INTO main.state (key, value)
                     VALUES ('refreshed_ns', ?1), ('worktree_rows', ?2)",
                )?
                .execute([worktree.started_ns.to_string(), sorted.len().to_string()])?;
        }
        let hashed = worktree.hashed;
        // The rows are freed on a thread the process does not wait for, as
        // no answer waits on it; at exit the operating system frees them.
        let _ = std::thread::Builder::new().spawn(move || drop(worktree));
        Ok(hashed)
    }

    /// Writes chunk `at` of `chunks` again from the rows of `sorted`, the
    /// walk's entries in path order, that its range holds: split when it
    /// grew past twice [`chunks::CHUNK`], deleted when it holds none. The
    /// first chunk is keyed by the empty path, as it holds every path
    /// below the next.
    fn write_chunk(
        &self,
        chunks: &[String],
        at: usize,
        sorted: &[&Entry],
    ) -> Result<(), IndexError> {
        self.connection()
            .prepare_cached("DELETE FROM main.worktree_chunks WHERE first = ?1")?
            .execute([&chunks[at]])?;
        let held = &sorted[chunks::range_of(chunks, at, sorted)];
        for (piece, rows) in chunks::pieces(held).enumerate() {
            let first = match (piece, at) {
                (0, 0) => "",
                (0, _) => &chunks[at],
                _ => &rows[0].path,
            };
            self.connection()
                .prepare_cached("INSERT INTO main.worktree_chunks (first, rows) VALUES (?1, ?2)")?
                .execute(params![first, chunks::encode(rows)])?;
        }
        Ok(())
    }
}

/// A `worktree` row's own columns, the first nine of `row`, whose `path`
/// is kept at `at`.
fn worktree_row(
    row: &rusqlite::Row<'_>,
    at: Range<usize>,
    path: &str,
) -> rusqlite::Result<WorktreeRow> {
    let stat = match (
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ) {
        (Some(size), Some(modified_ns), Some(changed_ns), Some(inode), Some(mode)) => Some(Stat {
            size: i64::cast_unsigned(size),
            modified_ns,
            changed_ns,
            inode: i64::cast_unsigned(inode),
            mode,
        }),
        _ => None,
    };
    let text = |at| {
        row.get_ref(at)?
            .as_str_or_null()
            .map_err(rusqlite::Error::from)
    };
    let logical = match text(1)? {
        Some(logical) if own(path, logical) => Logical::Own,
        logical => Logical::Stored(logical.map(str::to_owned)),
    };
    Ok(WorktreeRow {
        path: at,
        logical,
        code: text(2)?.and_then(Code::parse),
        blob: text(3)?.and_then(ObjectId::from_hex),
        stat,
    })
}

/// The role the index spells `text`.
fn role(text: &str) -> Option<Role> {
    [
        Role::Json,
        Role::Schema,
        Role::ReservedSchema,
        Role::Markdown,
    ]
    .into_iter()
    .find(|role| role.as_str() == text)
}
