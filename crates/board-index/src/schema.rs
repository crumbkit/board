//! The tables. They are an interface agents write SQL against, so any change
//! to them is a new index format.

/// The index format, which names the index file. `open.rs` and
/// docs/architecture/index.md say what a new format does to older files.
pub const INDEX_VERSION: u32 = 48;

/// Every table, created in an empty database. Object ids are lowercase hex
/// and codes are their spelling, so a reader needs no Board types. A blob's
/// `typed` is the type its board's `types` give the path it was read at, or
/// empty, so the same bytes at a typed and an untyped path read differently
/// (docs/architecture/records/typing.md). A record's references are
/// numbered in the order the schema finds them, and a Markdown file's links
/// in document order. A kept decision's `detail` is what check reports
/// beyond the row, as JSON, or null, and its `change` is null for a mounted
/// entry, which is committed.
pub(crate) const TABLES: &str = "
CREATE TABLE state (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE trees (
    tree TEXT NOT NULL,
    name TEXT NOT NULL,
    mode INTEGER NOT NULL,
    object TEXT NOT NULL,
    size INTEGER,
    segment TEXT,
    code TEXT,
    PRIMARY KEY (tree, name)
) WITHOUT ROWID;
CREATE TABLE sources (
    source TEXT PRIMARY KEY,
    tree TEXT,
    repository TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE mounts (
    source TEXT NOT NULL,
    path TEXT NOT NULL,
    target TEXT,
    code TEXT,
    PRIMARY KEY (source, path)
) WITHOUT ROWID;
CREATE TABLE worktree (
    path TEXT PRIMARY KEY,
    logical TEXT,
    code TEXT,
    blob TEXT,
    size INTEGER,
    modified_ns INTEGER,
    changed_ns INTEGER,
    inode INTEGER,
    mode INTEGER
) WITHOUT ROWID;
-- What the last walk listed in each directory, so the next lists again only
-- the directories that changed: `path` is the directory's path in the
-- working tree, kept only when it is UTF-8, the stat columns its metadata before it was
-- listed, `listed_ns` when that walk began, and `items` each item's type
-- (d, l, f or ?) and name, each name ended by a zero byte.
CREATE TABLE directories (
    path TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    modified_ns INTEGER NOT NULL,
    changed_ns INTEGER NOT NULL,
    inode INTEGER NOT NULL,
    mode INTEGER NOT NULL,
    listed_ns INTEGER NOT NULL,
    items BLOB NOT NULL
) WITHOUT ROWID;
CREATE TABLE blobs (
    blob TEXT NOT NULL,
    role TEXT NOT NULL,
    typed TEXT NOT NULL,
    kind TEXT NOT NULL,
    type TEXT,
    code TEXT,
    reason TEXT,
    PRIMARY KEY (blob, role, typed)
) WITHOUT ROWID;
-- A rowid table: SQLite writes rows of a few KiB faster to one than WITHOUT
-- ROWID, which suits small rows. A record whose `$type` its board's `types`
-- gave it is kept without that `$type`, which `records` puts back after its
-- other fields, so the same bytes typed two ways keep one body. `id` names
-- the row in `bodies_fts`; as an INTEGER PRIMARY KEY a full VACUUM keeps it.
CREATE TABLE bodies (
    id INTEGER PRIMARY KEY,
    blob TEXT NOT NULL UNIQUE,
    body TEXT NOT NULL
);
-- The trigrams of each body, so search keeps only the records that may
-- hold a word before it reads any. It keeps no copy of the body, and the
-- two triggers keep it in step with `bodies`.
CREATE VIRTUAL TABLE bodies_fts USING fts5(
    body, content = 'bodies', content_rowid = 'id', tokenize = 'trigram'
);
CREATE TRIGGER bodies_stored AFTER INSERT ON bodies BEGIN
    INSERT INTO bodies_fts (rowid, body) VALUES (new.id, new.body);
END;
CREATE TRIGGER bodies_pruned AFTER DELETE ON bodies BEGIN
    INSERT INTO bodies_fts (bodies_fts, rowid, body) VALUES ('delete', old.id, old.body);
END;
-- What search reads in a Markdown file or a JSON file with no `$type`: its
-- first heading and its prose, cut at 64 KiB. A rowid table, as `bodies`,
-- whose `id` names the row in `texts_fts`.
CREATE TABLE texts (
    id INTEGER PRIMARY KEY,
    blob TEXT NOT NULL UNIQUE,
    heading TEXT,
    body TEXT NOT NULL
);
-- The trigrams of each text's body, so a word of three or more characters
-- finds its texts without reading them. It keeps no copy of the prose, and
-- the two triggers keep it in step with `texts`.
CREATE VIRTUAL TABLE texts_fts USING fts5(
    body, content = 'texts', content_rowid = 'id', tokenize = 'trigram'
);
CREATE TRIGGER texts_stored AFTER INSERT ON texts BEGIN
    INSERT INTO texts_fts (rowid, body) VALUES (new.id, new.body);
END;
CREATE TRIGGER texts_pruned AFTER DELETE ON texts BEGIN
    INSERT INTO texts_fts (texts_fts, rowid, body) VALUES ('delete', old.id, old.body);
END;
CREATE TABLE validations (
    record TEXT NOT NULL,
    schema TEXT NOT NULL,
    code TEXT,
    pointer TEXT,
    reason TEXT,
    failures INTEGER,
    PRIMARY KEY (record, schema)
) WITHOUT ROWID;
CREATE TABLE refs (
    record TEXT NOT NULL,
    schema TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    pointer TEXT NOT NULL,
    target TEXT NOT NULL,
    accepts TEXT,
    local INTEGER NOT NULL,
    PRIMARY KEY (record, schema, ordinal)
) WITHOUT ROWID;
CREATE TABLE links (
    blob TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    destination TEXT NOT NULL,
    PRIMARY KEY (blob, ordinal)
) WITHOUT ROWID;
-- A row with an empty path says the list under `scan` is stored. `repo`,
-- `follow` and `commit` are the mount the pointer holds, or null when it
-- holds none.
CREATE TABLE pointers (
    scan TEXT NOT NULL,
    path TEXT NOT NULL,
    logical TEXT,
    blob TEXT,
    repo TEXT,
    follow TEXT,
    commit_id TEXT,
    PRIMARY KEY (scan, path)
) WITHOUT ROWID;
-- What opening a mounted repository found, under a stamp of the files that
-- decide it: the repository's path, the pinned commit's root tree, and its
-- common git directory and stored `origin` when it has them.
CREATE TABLE probes (
    stamp TEXT PRIMARY KEY, path TEXT, root TEXT, common TEXT, origin TEXT, error_code TEXT
) WITHOUT ROWID;
CREATE TABLE fsmonitor (
    slot TEXT PRIMARY KEY, token TEXT NOT NULL, slot_key TEXT NOT NULL,
    head TEXT, git_stamp TEXT NOT NULL, decision_build TEXT NOT NULL
) WITHOUT ROWID;
-- The working tree's decision one build keeps for one board root, whose
-- rows `decided` holds under `slot`: `key` is the key of the tree they
-- describe, `head` the tree HEAD named, `directories` each directory and
-- submodule the walk saw and `probes` each mount pointer's path and probe
-- digest, each ended by a zero byte.
CREATE TABLE slots (
    slot TEXT PRIMARY KEY,
    key TEXT NOT NULL,
    head TEXT,
    directories BLOB NOT NULL,
    probes BLOB NOT NULL
) WITHOUT ROWID;
-- Each entry of a slot's tree: `entry` is the digest of the entry as
-- deciding reads it, and `reads` each name its decision read
-- (board_tree::reads), each ended by a zero byte.
CREATE TABLE inputs (
    slot TEXT NOT NULL,
    path TEXT NOT NULL,
    entry TEXT NOT NULL,
    reads BLOB NOT NULL,
    PRIMARY KEY (slot, path)
) WITHOUT ROWID;
CREATE TABLE decided (
    key TEXT NOT NULL,
    path TEXT NOT NULL,
    logical TEXT,
    blob TEXT,
    size INTEGER,
    role TEXT,
    typed TEXT NOT NULL,
    schema TEXT,
    kind TEXT NOT NULL,
    code TEXT,
    detail TEXT,
    change TEXT,
    PRIMARY KEY (key, path)
) WITHOUT ROWID;
-- The references each entry of a kept decision makes, under the decision's
-- key: `reached` is a JSON array of them in order, each with its `pointer`
-- (a JSON pointer or a link's destination as written), `link` when it is a
-- Markdown link, the `target` it names, the `location` it resolved to,
-- without its `board` when that is the decided board itself, and the `code`
-- it failed with. A rowid table, as `bodies` is: a WITHOUT ROWID table
-- moves a row past about 4 KiB to overflow pages, which left 30 of its
-- 77 MB unused on the owner's board.
CREATE TABLE resolutions (
    key TEXT NOT NULL,
    path TEXT NOT NULL,
    reached TEXT NOT NULL,
    UNIQUE (key, path)
);
-- Which place each kept decision's rows describe: `place` is `worktree` for
-- the working tree's slot, or a mounted source's route, and `written` counts
-- up within the place, so a run that keeps a new set deletes all but the two
-- newest (docs/architecture/performance/warm/decisions.md).
CREATE TABLE sets (
    key TEXT PRIMARY KEY,
    place TEXT NOT NULL,
    written INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX sets_place ON sets (place, written);
-- The findings each plugin's check last returned, for `board check` alone
-- (docs/plugins.md, Checks): `version` is the plugin's, `digest` a digest
-- of the plugin's code, the Board build, `HEAD`, and the path and blob of
-- every entry of the types the check reads, and
-- `findings` the findings as JSON. `board query` cannot read it.
CREATE TABLE plugin_findings (
    plugin TEXT PRIMARY KEY,
    version TEXT NOT NULL,
    digest TEXT NOT NULL,
    findings TEXT NOT NULL
) WITHOUT ROWID;
-- What the views look entries and references up by, so a query that names a
-- logical path, a blob, a record type or a reference target reads those rows
-- alone.
CREATE INDEX decided_logical ON decided (logical);
CREATE INDEX decided_blob ON decided (blob, role);
CREATE INDEX decided_pointer ON decided (key, path) WHERE kind = 'pointer';
CREATE INDEX blobs_type ON blobs (type);
CREATE INDEX refs_target ON refs (target);
";

/// Each source a run reached: the key its decision is kept under when the
/// index holds it, and the key of a mounted source's pointer list; and the
/// stamp of each probe it used. Every transaction starts with them empty.
pub(crate) const REACHED: &str = "
CREATE TEMP TABLE IF NOT EXISTS reached (
    source TEXT PRIMARY KEY,
    key TEXT,
    scan TEXT
) WITHOUT ROWID;
DELETE FROM temp.reached;
CREATE TEMP TABLE IF NOT EXISTS probed (stamp TEXT PRIMARY KEY) WITHOUT ROWID;
DELETE FROM temp.probed;
";

/// Fills `temp.walked` with every tree a source reaches, and empties
/// `temp.kept`, for a step whose [`Group::kept`] then fills `temp.kept`
/// with the reached objects in its window's range alone. Each step walks
/// again in its own transaction, so it never deletes a fact that became
/// reached after an earlier step. Collecting every object the reached trees
/// hold took about 250 ms on a board of 650,000 tree rows; a range costs
/// one pass over the reached trees' rows with nothing to store for most of
/// them.
pub(crate) const WALKED: &str = "
CREATE TEMP TABLE IF NOT EXISTS kept (object TEXT PRIMARY KEY) WITHOUT ROWID;
DELETE FROM temp.kept;
CREATE TEMP TABLE IF NOT EXISTS walked (tree TEXT PRIMARY KEY) WITHOUT ROWID;
DELETE FROM temp.walked;
WITH RECURSIVE reached (tree) AS (
    SELECT tree FROM main.sources WHERE tree IS NOT NULL
    UNION
    SELECT t.object FROM main.trees AS t JOIN reached ON t.tree = reached.tree
    WHERE t.mode = 16384
)
INSERT INTO temp.walked SELECT tree FROM reached;
";

/// Keeps the reached trees from `?1` to `?2`. A root tree is held by no
/// other tree, so the walk itself names it.
pub(crate) const KEPT_TREES: &str =
    "INSERT OR IGNORE INTO temp.kept SELECT tree FROM temp.walked WHERE tree BETWEEN ?1 AND ?2";

/// Keeps the reached trees, the objects they hold and the working-tree
/// blobs from `?1` to `?2`: what the whole of `KEPT` keeps in that range.
pub(crate) const KEPT_OBJECTS: &[&str] = &[
    KEPT_TREES,
    "INSERT OR IGNORE INTO temp.kept SELECT t.object
     FROM temp.walked AS w CROSS JOIN main.trees AS t ON t.tree = w.tree
     WHERE t.object BETWEEN ?1 AND ?2",
    "INSERT OR IGNORE INTO temp.kept SELECT blob FROM main.worktree WHERE blob BETWEEN ?1 AND ?2",
];

/// [`KEPT_OBJECTS`], and the schemas the rows of `table` from record `?1`
/// to `?2` name, which lie outside that range.
macro_rules! kept_with_schemas {
    ($table:literal) => {
        [
            KEPT_TREES,
            concat!(
                "INSERT OR IGNORE INTO temp.kept SELECT t.object
                 FROM temp.walked AS w CROSS JOIN main.trees AS t ON t.tree = w.tree
                 WHERE t.object BETWEEN ?1 AND ?2
                 OR t.object IN (SELECT schema FROM main.",
                $table,
                " WHERE record BETWEEN ?1 AND ?2)"
            ),
            concat!(
                "INSERT OR IGNORE INTO temp.kept SELECT blob FROM main.worktree
                 WHERE blob BETWEEN ?1 AND ?2
                 OR blob IN (SELECT schema FROM main.",
                $table,
                " WHERE record BETWEEN ?1 AND ?2)"
            ),
        ]
    };
}

/// One step of a prune: the rows of one table group that nothing current
/// reaches. Each step reads a window of at most `?2` of its table's rows
/// after the unit `?1`, in order, and deletes the unreached rows of every
/// unit from the window's first to its last. A unit's rows are deleted
/// together, so a reader never finds a tree, a blob's links, a validation's
/// references or a kept decision in part.
pub(crate) struct Group {
    /// The name `state` records for the step.
    pub name: &'static str,
    /// What a window's rows are divided by: deleting a row of a kept
    /// decision, with its two indexes, or a text, with its trigrams, costs
    /// several times what deleting a tree row does.
    pub share: i64,
    /// The first and last units of the window's rows, and how many rows it
    /// holds.
    pub window: &'static str,
    /// Fill `temp.kept` with what the window can touch, after [`WALKED`],
    /// from the window's first unit `?1` to its last `?2`; empty when its
    /// deletes do not read `temp.kept`.
    pub kept: &'static [&'static str],
    /// Deletes the unreached rows of the units from `?1` to `?2`, in one
    /// statement for each table. Pointer lists also keep the working tree's
    /// list, whose key is `?3`.
    pub deletes: &'static [&'static str],
}

macro_rules! group {
    ($name:literal, $table:literal, $unit:literal, kept: $kept:expr, [$($delete:expr),+ $(,)?]) => {
        group!($name, $table, $unit, share: 1, kept: $kept, [$($delete),+])
    };
    ($name:literal, $table:literal, $unit:literal, share: $share:literal, kept: $kept:expr, [$($delete:expr),+ $(,)?]) => {
        Group {
            name: $name,
            share: $share,
            window: concat!(
                "SELECT min(unit), max(unit), count(*) FROM (SELECT ", $unit,
                " AS unit FROM main.", $table, " WHERE ", $unit, " > ?1 ORDER BY ", $unit,
                " LIMIT ?2)"
            ),
            kept: $kept,
            deletes: &[$($delete),+],
        }
    };
}

/// The fact steps, in order: each tree beneath a source's root, each object
/// those trees hold, and each working-tree blob are kept. A validation and
/// its references go unless both blobs are reached, a decision with its
/// references, set and slot unless this run reached its key, a probe unless
/// this run used it, and a pointer list unless this run reached it or read
/// it as the working tree's. A table deleted with another, such as `links`
/// with `blobs`, has a step of its own for rows the other no longer names.
pub(crate) const GROUPS: [Group; 15] = [
    group!("trees", "trees", "tree", kept: &[KEPT_TREES], [
        "DELETE FROM main.trees WHERE tree BETWEEN ?1 AND ?2 AND tree NOT IN temp.kept",
    ]),
    group!("blobs", "blobs", "blob", kept: KEPT_OBJECTS, [
        "DELETE FROM main.blobs WHERE blob BETWEEN ?1 AND ?2 AND blob NOT IN temp.kept",
        "DELETE FROM main.links WHERE blob BETWEEN ?1 AND ?2 AND blob NOT IN temp.kept",
    ]),
    group!("links", "links", "blob", kept: KEPT_OBJECTS, [
        "DELETE FROM main.links WHERE blob BETWEEN ?1 AND ?2 AND blob NOT IN temp.kept",
    ]),
    group!("bodies", "bodies", "blob", kept: KEPT_OBJECTS, [
        "DELETE FROM main.bodies WHERE blob BETWEEN ?1 AND ?2 AND blob NOT IN temp.kept",
    ]),
    group!("texts", "texts", "blob", share: 2, kept: KEPT_OBJECTS, [
        "DELETE FROM main.texts WHERE blob BETWEEN ?1 AND ?2 AND blob NOT IN temp.kept",
    ]),
    group!("validations", "validations", "record", kept: &kept_with_schemas!("validations"), [
        "DELETE FROM main.refs
         WHERE record BETWEEN ?1 AND ?2 AND (record NOT IN temp.kept OR schema NOT IN temp.kept)",
        "DELETE FROM main.validations
         WHERE record BETWEEN ?1 AND ?2 AND (record NOT IN temp.kept OR schema NOT IN temp.kept)",
    ]),
    group!("refs", "refs", "record", kept: &kept_with_schemas!("refs"), [
        "DELETE FROM main.refs
         WHERE record BETWEEN ?1 AND ?2 AND (record NOT IN temp.kept OR schema NOT IN temp.kept)",
    ]),
    group!("decided", "decided", "key", share: 4, kept: &[], [
        concat!("DELETE FROM main.resolutions WHERE key BETWEEN ?1 AND ?2 AND key NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
        concat!("DELETE FROM main.decided WHERE key BETWEEN ?1 AND ?2 AND key NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
        concat!("DELETE FROM main.sets WHERE key BETWEEN ?1 AND ?2 AND key NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
    ]),
    group!("resolutions", "resolutions", "key", share: 4, kept: &[], [
        concat!("DELETE FROM main.resolutions WHERE key BETWEEN ?1 AND ?2 AND key NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
    ]),
    group!("sets", "sets", "key", kept: &[], [
        concat!("DELETE FROM main.sets WHERE key BETWEEN ?1 AND ?2 AND key NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
    ]),
    group!("probes", "probes", "stamp", kept: &[], [
        "DELETE FROM main.probes WHERE stamp BETWEEN ?1 AND ?2 AND stamp NOT IN temp.probed",
    ]),
    group!("slots", "slots", "slot", kept: &[], [
        concat!("DELETE FROM main.inputs WHERE slot BETWEEN ?1 AND ?2 AND slot NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
        concat!("DELETE FROM main.fsmonitor WHERE slot BETWEEN ?1 AND ?2 AND slot NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
        concat!("DELETE FROM main.slots WHERE slot BETWEEN ?1 AND ?2 AND slot NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
    ]),
    group!("inputs", "inputs", "slot", kept: &[], [
        concat!("DELETE FROM main.inputs WHERE slot BETWEEN ?1 AND ?2 AND slot NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
    ]),
    group!("fsmonitor", "fsmonitor", "slot", kept: &[], [
        concat!("DELETE FROM main.fsmonitor WHERE slot BETWEEN ?1 AND ?2 AND slot NOT IN ",
            "(SELECT key FROM temp.reached WHERE key IS NOT NULL)"),
    ]),
    group!("pointers", "pointers", "scan", kept: &[], [
        "DELETE FROM main.pointers WHERE scan BETWEEN ?1 AND ?2
         AND scan NOT IN (SELECT scan FROM temp.reached WHERE scan IS NOT NULL)
         AND scan IS NOT ?3",
    ]),
];

/// The bytes of the bodies of the blobs from `?1` to `?2` that the bodies
/// step is about to delete.
pub(crate) const UNKEPT_BODY_BYTES: &str = "SELECT coalesce(sum(octet_length(body)), 0)
     FROM main.bodies WHERE blob BETWEEN ?1 AND ?2 AND blob NOT IN temp.kept";

/// Adds `?1` to the bytes of the bodies deleted since `bodies_fts` was last
/// merged, and returns the new total.
pub(crate) const UNMERGED: &str = "INSERT INTO main.state (key, value)
     VALUES ('unmerged_body_bytes', ?1)
     ON CONFLICT (key) DO UPDATE SET value = CAST(value AS INTEGER) + ?1
     RETURNING CAST(value AS INTEGER)";

/// Merges segments of `bodies_fts`, writing at most `?1` pages, towards one
/// segment: FTS5's merge with a negative count merges every level, as its
/// `optimize` does, a bounded piece at a time. The trigger that deletes a
/// body's trigrams writes a delete marker beside them, so their pages stay
/// in use until a merge drops both; a body has no size cap, so they can be
/// most of the file. A whole merge rewrites the table, about 3 s on a board
/// of 61,000 bodies, so a prune merges only once the bodies deleted since
/// the last merge reach [`MERGE_SHARE`] of the file, and each step merges a
/// piece.
pub(crate) const MERGE_BODIES_FTS: &str =
    "INSERT INTO main.bodies_fts (bodies_fts, rank) VALUES ('merge', -?1)";

/// Marks `bodies_fts` merged.
pub(crate) const MERGED: &str = "UPDATE main.state SET value = 0 WHERE key = 'unmerged_body_bytes'";

/// A prune merges `bodies_fts` once the bytes of the bodies deleted since
/// the last merge reach the file's size divided by this. Each deleted byte
/// leaves about two bytes of trigrams, so they stay under a fifth of the
/// file.
pub(crate) const MERGE_SHARE: i64 = 10;

/// Counts a prune in `state`, so a run can tell when another process has
/// pruned since it built its views.
pub(crate) const COUNTED: &str = "INSERT INTO main.state (key, value) VALUES ('prunes', 1)
     ON CONFLICT (key) DO UPDATE SET value = value + 1";

/// How many prunes the index has counted.
pub(crate) const PRUNES: &str =
    "SELECT CAST(coalesce(max(value), 0) AS INTEGER) FROM main.state WHERE key = 'prunes'";

/// Fills `temp.kept` with every object a source or the working tree
/// reaches, as one prune did before it ran in steps. Tests compare each
/// step's range against it.
#[cfg(test)]
pub(crate) const KEPT: &str = "
CREATE TEMP TABLE IF NOT EXISTS kept (object TEXT PRIMARY KEY) WITHOUT ROWID;
DELETE FROM temp.kept;
WITH RECURSIVE reached (tree) AS (
    SELECT tree FROM main.sources WHERE tree IS NOT NULL
    UNION
    SELECT t.object FROM main.trees AS t JOIN reached ON t.tree = reached.tree
    WHERE t.mode = 16384
)
INSERT INTO temp.kept
SELECT tree FROM reached
UNION SELECT object FROM main.trees WHERE tree IN (SELECT tree FROM reached)
UNION SELECT blob FROM main.worktree WHERE blob IS NOT NULL;
";

/// What one run decides about each entry, the view agents query, and each
/// fact table filtered to what the current entries reach. `held` is each
/// reached source's rows the index keeps, and `resolved` is every entry:
/// `held` in source order, then `fresh`, the rows decided this run and not
/// kept. All live on
/// the connection that made them. An unqualified name finds a temporary
/// view before a table, so a query sees the same rows warm as cold. A body shows only while an entry holds its
/// blob as a record: the cache keeps it after the same bytes move to a path
/// where they are not one. `main.<table>` is the whole cache, which keeps
/// facts about content no longer in the tree so branches share them, until a
/// prune deletes what nothing current reaches.
///
/// SQLite runs a UNION ALL view again inside each statement that reads it,
/// and pushes a filter into each arm only when the filtered column comes
/// from that arm. So `entries` joins `blobs` inside each arm, and each fact
/// table tests its rows against each arm with EXISTS, so that a filter on a
/// logical path, a blob or a type reads an index instead of every entry.
/// `ANALYZE` tells the planner `reached` holds a few rows, so it starts from
/// whichever index a filter names; it runs after the run has reached its
/// sources, as [`crate::store::Decided::view`] runs this.
pub(crate) const RESOLVED: &str = "
CREATE TEMP TABLE IF NOT EXISTS fresh (
    source TEXT NOT NULL,
    path TEXT NOT NULL,
    logical TEXT,
    blob TEXT,
    size INTEGER,
    role TEXT,
    typed TEXT NOT NULL,
    schema TEXT,
    kind TEXT NOT NULL,
    code TEXT,
    change TEXT NOT NULL,
    PRIMARY KEY (source, path)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS temp.fresh_logical ON fresh (logical);
CREATE INDEX IF NOT EXISTS temp.fresh_blob ON fresh (blob, role);
CREATE INDEX IF NOT EXISTS temp.reached_key ON reached (key);
DELETE FROM temp.fresh;
ANALYZE temp.reached;
CREATE TEMP VIEW IF NOT EXISTS held AS
SELECT r.source, d.path, d.logical, d.blob, d.size, d.role, d.typed, d.schema, d.kind, d.code,
    d.change
FROM temp.reached AS r JOIN main.decided AS d ON d.key = r.key;
CREATE TEMP VIEW IF NOT EXISTS resolved AS
SELECT d.source, d.path, d.logical, d.blob, d.size, d.role, d.typed, d.schema, d.kind, d.code,
    coalesce(d.change, 'committed') AS change
FROM temp.held AS d
UNION ALL
SELECT * FROM temp.fresh;
CREATE TEMP VIEW IF NOT EXISTS decided AS
SELECT key, path, logical, blob, size, role, schema, kind, code
FROM main.decided WHERE key IN (SELECT key FROM temp.reached);
CREATE TEMP VIEW IF NOT EXISTS resolutions AS
SELECT * FROM main.resolutions WHERE key IN (SELECT key FROM temp.reached);
CREATE TEMP VIEW IF NOT EXISTS pointers AS
SELECT * FROM main.pointers WHERE scan IN (SELECT scan FROM temp.reached);
CREATE TEMP VIEW IF NOT EXISTS entries AS
SELECT
    d.source,
    d.path,
    d.logical,
    d.blob,
    d.size,
    d.kind,
    b.type,
    CASE WHEN d.code IS NULL THEN 'ok' ELSE 'degraded' END AS status,
    d.code,
    coalesce(d.change, 'committed') AS change,
    d.role,
    d.schema
FROM temp.held AS d
LEFT JOIN main.blobs AS b ON b.blob = d.blob AND b.role = d.role AND b.typed = d.typed
UNION ALL
SELECT
    f.source,
    f.path,
    f.logical,
    f.blob,
    f.size,
    f.kind,
    b.type,
    CASE WHEN f.code IS NULL THEN 'ok' ELSE 'degraded' END AS status,
    f.code,
    f.change,
    f.role,
    f.schema
FROM temp.fresh AS f
LEFT JOIN main.blobs AS b ON b.blob = f.blob AND b.role = f.role AND b.typed = f.typed;
CREATE TEMP VIEW IF NOT EXISTS blobs AS
SELECT * FROM main.blobs AS o
WHERE EXISTS (
    SELECT 1 FROM temp.held AS d WHERE d.blob = o.blob AND d.role = o.role AND d.typed = o.typed
) OR EXISTS (
    SELECT 1 FROM temp.fresh AS f WHERE f.blob = o.blob AND f.role = o.role AND f.typed = o.typed
);
CREATE TEMP VIEW IF NOT EXISTS bodies AS
SELECT * FROM main.bodies AS o
WHERE EXISTS (SELECT 1 FROM temp.held AS d WHERE d.blob = o.blob AND d.kind = 'record')
   OR EXISTS (SELECT 1 FROM temp.fresh AS f WHERE f.blob = o.blob AND f.kind = 'record');
CREATE TEMP VIEW IF NOT EXISTS texts AS
SELECT * FROM main.texts AS o
WHERE EXISTS (SELECT 1 FROM temp.held AS d WHERE d.blob = o.blob AND d.role IN ('markdown', 'json'))
   OR EXISTS (SELECT 1 FROM temp.fresh AS f WHERE f.blob = o.blob AND f.role IN ('markdown', 'json'));
CREATE TEMP VIEW IF NOT EXISTS records AS
SELECT e.source, e.path, e.logical, e.blob, e.type, e.status, e.code,
    CASE WHEN b.body GLOB '{' || char(10) || '  \"$type\": *' THEN b.body
    WHEN json_extract(b.body, '$.\"$type\"') IS NOT NULL THEN b.body
    ELSE json_insert(b.body, '$.\"$type\"', e.type) END AS body
FROM temp.entries AS e
LEFT JOIN main.bodies AS b ON b.blob = e.blob
WHERE e.kind = 'record';
CREATE TEMP VIEW IF NOT EXISTS validations AS
SELECT * FROM main.validations AS o
WHERE EXISTS (SELECT 1 FROM temp.held AS d WHERE d.blob = o.record AND d.schema = o.schema)
   OR EXISTS (SELECT 1 FROM temp.fresh AS f WHERE f.blob = o.record AND f.schema = o.schema);
CREATE TEMP VIEW IF NOT EXISTS refs AS
SELECT * FROM main.refs AS o
WHERE EXISTS (SELECT 1 FROM temp.held AS d WHERE d.blob = o.record AND d.schema = o.schema)
   OR EXISTS (SELECT 1 FROM temp.fresh AS f WHERE f.blob = o.record AND f.schema = o.schema);
CREATE TEMP VIEW IF NOT EXISTS links AS
SELECT * FROM main.links AS o
WHERE EXISTS (SELECT 1 FROM temp.held AS d WHERE d.blob = o.blob AND d.role = 'markdown')
   OR EXISTS (SELECT 1 FROM temp.fresh AS f WHERE f.blob = o.blob AND f.role = 'markdown');
CREATE TEMP VIEW IF NOT EXISTS trees AS
WITH RECURSIVE reached (tree) AS (
    SELECT tree FROM main.sources WHERE tree IS NOT NULL
    UNION
    SELECT t.object FROM main.trees AS t JOIN reached ON t.tree = reached.tree
    WHERE t.mode = 16384
)
SELECT * FROM main.trees WHERE tree IN (SELECT tree FROM reached);
";
