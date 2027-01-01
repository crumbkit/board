//! Each source's decision and mounted sources' pointer lists, kept under keys that
//! board-tree makes and this crate never reads into
//! (docs/architecture/performance/warm/decisions.md), and the views that show
//! what one run decided.

use board_model::{
    Change, Code, Digest, Kind, LogicalPath, Mount, ObjectId, RecordType, Role, Source,
};
use board_tree::{Held, Probed};
use rusqlite::{OptionalExtension, params};

use crate::open::{IndexError, Storage};
use crate::schema::RESOLVED;
use crate::sets::Place;
use crate::store::{Decided, Resolved, View, Writer, source_name};

/// The columns `fresh` and `decided` share, after the source's.
type Columns<'r> = (
    &'r str,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<&'static str>,
    &'r str,
    Option<String>,
    &'static str,
    Option<&'static str>,
);

fn columns(entry: &Resolved) -> Columns<'_> {
    (
        &entry.path,
        entry.logical.as_ref().map(ToString::to_string),
        entry.blob.map(|blob| blob.to_string()),
        entry.size.map(u64::cast_signed),
        entry.role.map(Role::as_str),
        entry.typed.as_ref().map_or("", RecordType::as_str),
        entry.schema.map(|schema| schema.to_string()),
        entry.kind.as_str(),
        entry.code.map(Code::as_str),
    )
}

/// One row the index keeps of a source's decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptRow {
    pub path: String,
    pub logical: Option<LogicalPath>,
    pub kind: Kind,
    pub code: Option<Code>,
    /// What check reports beyond the row, as `put_decision` was given it.
    pub detail: Option<String>,
    pub change: Change,
}

impl Decided {
    pub fn storage(&self) -> &Storage {
        self.index.storage()
    }

    /// Fills the views with the entries this run decided and with the
    /// decisions the index keeps of the sources it reached, and returns the
    /// index as a view of them.
    pub fn view(self) -> Result<View, IndexError> {
        let connection = &self.index.connection;
        // One transaction, so the inserts commit together.
        let fill = connection.unchecked_transaction()?;
        fill.execute_batch(RESOLVED)?;
        let mut statement = fill.prepare_cached(
            "INSERT INTO temp.fresh
             (source, path, logical, blob, size, role, typed, schema, kind, code, change)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )?;
        for entry in &self.entries {
            let (path, logical, blob, size, role, typed, schema, kind, code) = columns(entry);
            let source = source_name(&entry.source);
            let change = entry.change.as_str();
            statement.execute(params![
                source, path, logical, blob, size, role, typed, schema, kind, code, change
            ])?;
        }
        drop(statement);
        fill.commit()?;
        Ok(View::new(self.index, self.prunes))
    }
}

impl Writer {
    /// The pointers listed under `scan`, each with the mount it holds, or
    /// `None` when the index holds no such list or cannot read it.
    pub fn pointers(&self, scan: &Digest) -> Result<Option<Vec<Held>>, IndexError> {
        type Row = [Option<String>; 6];
        let rows = self
            .connection()
            .prepare_cached(
                "SELECT path, logical, blob, repo, follow, commit_id FROM main.pointers
                 WHERE scan = ?1 ORDER BY path",
            )?
            .query_map([scan.hex()], |row| {
                Ok([
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ])
            })?
            .collect::<Result<Vec<Row>, _>>()?;
        if rows.is_empty() {
            return Ok(None);
        }
        let held = rows
            .into_iter()
            .filter(|[path, ..]| path.as_deref() != Some(""))
            .map(|[path, logical, blob, repo, follow, commit]| {
                let mount = match (repo, follow, commit) {
                    (Some(repo), Some(follow), Some(commit)) => Some(Mount {
                        repo,
                        follow,
                        commit: ObjectId::from_hex(&commit)?,
                    }),
                    _ => None,
                };
                Some(Held {
                    path: path?,
                    logical: logical?.parse().ok()?,
                    blob: ObjectId::from_hex(&blob?)?,
                    mount,
                })
            })
            .collect();
        Ok(held)
    }

    /// Keeps the pointers `held` under `scan`, each with the mount it holds.
    pub fn put_pointers(&self, scan: &Digest, held: &[Held]) -> Result<(), IndexError> {
        let scan = scan.hex();
        let mut statement = self.connection().prepare_cached(
            "INSERT OR REPLACE INTO main.pointers
             (scan, path, logical, blob, repo, follow, commit_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let none = None::<String>;
        statement.execute(params![scan, "", none, none, none, none, none])?;
        for held in held {
            let (logical, blob) = (held.logical.to_string(), held.blob.to_string());
            let mount = held.mount.as_ref();
            statement.execute(params![
                scan,
                held.path,
                logical,
                blob,
                mount.map(|mount| &mount.repo),
                mount.map(|mount| &mount.follow),
                mount.map(|mount| mount.commit.to_string()),
            ])?;
        }
        Ok(())
    }

    /// Valid pointer entries kept under `slot`, read through `decided_pointer`.
    pub fn slot_pointers(&self, slot: &Digest) -> Result<Vec<Held>, IndexError> {
        let mut stmt = self.connection().prepare_cached(
            "SELECT d.path, d.logical, d.blob, d.code FROM main.decided AS d \
             JOIN main.blobs AS b ON b.blob = d.blob AND b.role = d.role AND b.typed = d.typed \
             WHERE d.key = ?1 AND d.kind = 'pointer' AND b.code IS NULL ORDER BY d.path",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map([slot.hex()], |r| {
            let (p, l, b, c): (String, Option<String>, Option<String>, Option<String>) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let walk_degraded = c.as_deref().is_some_and(|text| {
                matches!(
                    Code::parse(text),
                    None | Some(
                        Code::PathShadowed
                            | Code::PathCaseCollision
                            | Code::PathMalformed
                            | Code::RepoUnreadable
                            | Code::RepoSubmodule
                            | Code::SymlinkOutside
                            | Code::SymlinkLoop
                            | Code::SymlinkDangling
                    )
                )
            });
            let parsed = l
                .and_then(|s| s.parse().ok())
                .zip(b.and_then(|s| ObjectId::from_hex(&s)));
            Ok((!walk_degraded)
                .then_some(parsed)
                .flatten()
                .map(|(logical, blob)| Held {
                    path: p,
                    logical,
                    blob,
                    mount: None,
                }))
        })? {
            out.extend(row?);
        }
        Ok(out)
    }

    /// What opening a mounted repository found, kept under `stamp`.
    pub fn probe(&self, stamp: &Digest) -> Result<Option<Result<Probed, Code>>, IndexError> {
        let sql = "SELECT path, root, common, origin, error_code FROM main.probes WHERE stamp = ?1";
        let found = self
            .connection()
            .prepare_cached(sql)?
            .query_row([stamp.hex()], |r| {
                let [p, rt, c, o, e]: [Option<String>; 5] =
                    [r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?];
                Ok(match (e, p, rt.and_then(|s| ObjectId::from_hex(&s))) {
                    (Some(e), _, _) => Code::parse(&e).map(Err),
                    (None, Some(p), Some(rt)) => Some(Ok(Probed {
                        path: p.into(),
                        root: rt,
                        common: c.map(Into::into),
                        origin: o,
                    })),
                    _ => None,
                })
            })
            .optional()?
            .flatten();
        if found.is_some() {
            self.used(stamp)?;
        }
        Ok(found)
    }

    /// Keeps `probed` under `stamp`. A path that is not UTF-8 is not kept.
    pub fn put_probe(
        &self,
        stamp: &Digest,
        probed: &Result<Probed, Code>,
    ) -> Result<(), IndexError> {
        let sql = "INSERT OR REPLACE INTO main.probes (stamp, path, root, common, origin, error_code) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
        let (p, rt, c, o, e) = match probed {
            Ok(p) => {
                let common = p
                    .common
                    .as_deref()
                    .map(|c| c.to_str().ok_or(()))
                    .transpose();
                let (Some(path), Ok(common)) = (p.path.to_str(), common) else {
                    return Ok(());
                };
                (
                    Some(path),
                    Some(p.root.to_string()),
                    common,
                    p.origin.as_deref(),
                    None,
                )
            }
            Err(e) => (None, None, None, None, Some(e.as_str())),
        };
        let mut stmt = self.connection().prepare_cached(sql)?;
        stmt.execute(params![stamp.hex(), p, rt, c, o, e])?;
        self.used(stamp)
    }

    /// Records that this run used the probe under `stamp`.
    fn used(&self, stamp: &Digest) -> Result<(), IndexError> {
        self.connection()
            .prepare_cached("INSERT OR IGNORE INTO temp.probed (stamp) VALUES (?1)")?
            .execute([stamp.hex()])?;
        Ok(())
    }

    /// Whether the index keeps a decision under `key`.
    pub fn has_decision(&self, key: &Digest) -> Result<bool, IndexError> {
        let mut statement = (self.connection())
            .prepare_cached("SELECT 1 FROM main.decided WHERE key = ?1 LIMIT 1")?;
        Ok(statement.exists([key.hex()])?)
    }

    /// Keeps `entries`, one source's whole decision, under `key`, each with
    /// its `detail`, as the newest set for `place`, and deletes the sets of
    /// `place` older than the one before it (`Writer::supersede`). Their
    /// source is not kept: a key names a tree, not a commit. A working-tree
    /// entry's change is kept; a mounted entry is committed.
    pub fn put_decision<'e>(
        &self,
        key: &Digest,
        place: Place<'_>,
        entries: impl IntoIterator<Item = (&'e Resolved, Option<String>)>,
    ) -> Result<(), IndexError> {
        self.supersede(key, place)?;
        let key = key.hex();
        let mut statement = self.connection().prepare_cached(
            "INSERT OR REPLACE INTO main.decided
             (key, path, logical, blob, size, role, typed, schema, kind, code, detail, change)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        for (entry, detail) in entries {
            let (path, logical, blob, size, role, typed, schema, kind, code) = columns(entry);
            let change = (entry.source == Source::WorkingTree).then(|| entry.change.as_str());
            statement.execute(params![
                key, path, logical, blob, size, role, typed, schema, kind, code, detail, change
            ])?;
        }
        Ok(())
    }

    /// The rows kept under `key`, by path.
    pub fn decision(&self, key: &Digest) -> Result<Vec<KeptRow>, IndexError> {
        type Row = (
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let rows = self
            .connection()
            .prepare_cached(
                "SELECT path, logical, kind, code, detail, change FROM main.decided
                 WHERE key = ?1 ORDER BY path",
            )?
            .query_map([key.hex()], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })?
            .collect::<Result<Vec<Row>, _>>()?;
        rows.into_iter()
            .map(|(path, logical, kind, code, detail, change)| {
                let unreadable =
                    |logical: &Option<LogicalPath>, column, value: &str| IndexError::Unreadable {
                        path: path.clone(),
                        logical: logical.clone(),
                        column,
                        value: value.to_owned(),
                    };
                let logical = match logical {
                    Some(text) => {
                        Some((text.parse()).map_err(|_| unreadable(&None, "logical", &text))?)
                    }
                    None => None,
                };
                let kind = Kind::parse(&kind).ok_or_else(|| unreadable(&logical, "kind", &kind))?;
                let code = match code {
                    Some(text) => Some(
                        Code::parse(&text).ok_or_else(|| unreadable(&logical, "code", &text))?,
                    ),
                    None => None,
                };
                let change = match change.as_deref() {
                    None | Some("committed") => Change::Committed,
                    Some("uncommitted") => Change::Uncommitted,
                    Some(text) => return Err(unreadable(&logical, "change", text)),
                };
                Ok(KeptRow {
                    path,
                    logical,
                    kind,
                    code,
                    detail,
                    change,
                })
            })
            .collect()
    }

    /// Records that this run reached `source`, whose decision the index
    /// keeps under `key` when there is one, and whose pointers it lists
    /// under `scan` when it is a mounted source.
    pub fn reach(
        &self,
        source: &Source,
        key: Option<&Digest>,
        scan: Option<&Digest>,
    ) -> Result<(), IndexError> {
        self.connection()
            .prepare_cached(
                "INSERT OR REPLACE INTO temp.reached (source, key, scan) VALUES (?1, ?2, ?3)",
            )?
            .execute(params![
                source_name(source),
                key.map(Digest::hex),
                scan.map(Digest::hex)
            ])?;
        Ok(())
    }
}
