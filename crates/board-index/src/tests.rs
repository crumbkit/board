use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use board_model::{Code, Kind, ObjectId, Reading, Role, Source, canonical_json};
use board_tree::MountPoint;
use rusqlite::Connection;

use super::*;
use crate::store::{MountRow, SourceRow};

mod cache;
mod findings;
mod format;
mod glob;
mod kept;
mod prune;
mod resolutions;
mod sets;
mod texts;
mod time;
mod views;
mod worktree;

const ROOT: &str = "/boards/one";

fn blob(byte: u8) -> ObjectId {
    ObjectId::Sha1([byte; 20])
}

/// What checking `record` against `schema` found, read as a batch of one.
fn validation(
    writer: &Writer,
    record: ObjectId,
    schema: ObjectId,
) -> Result<Option<ValidationFact>, IndexError> {
    let found = writer.validations(&[(record, schema)])?;
    Ok(found.into_values().next())
}

fn record() -> BlobFact {
    BlobFact {
        kind: Kind::Record,
        record_type: Some("test/task/v1".parse().unwrap()),
        code: None,
        reason: None,
        links: Vec::new(),
    }
}

/// A Markdown file with two links.
fn markdown() -> BlobFact {
    BlobFact {
        kind: Kind::File,
        record_type: None,
        code: None,
        reason: None,
        links: vec!["b.md#intro".to_owned(), "/tasks/a.json".to_owned()],
    }
}

/// A file that does not parse, with the parser's message.
fn unparsed() -> BlobFact {
    BlobFact {
        kind: Kind::Json,
        record_type: None,
        code: Some(Code::JsonParse),
        reason: Some("json does not parse: EOF at line 1 column 1".to_owned()),
        links: Vec::new(),
    }
}

/// The view of an index on disk holding one blob fact.
fn filled(cache: &Path) -> View {
    let writer = Index::open(Some(cache), Path::new(ROOT))
        .unwrap()
        .write()
        .unwrap();
    writer
        .put_blob(blob(1), &Reading::untyped(Role::Json), &record())
        .unwrap();
    writer.decide(Vec::new()).unwrap().view().unwrap()
}

fn has_fact(index: Index) -> bool {
    let writer = index.deferred().unwrap();
    writer
        .blob(blob(1), &Reading::untyped(Role::Json))
        .unwrap()
        .is_some()
}

#[test]
fn a_markdown_files_links_come_back_in_order_with_its_fact() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    writer
        .put_blob(blob(1), &Reading::untyped(Role::Markdown), &markdown())
        .unwrap();
    let mut empty = markdown();
    empty.links.clear();
    writer
        .put_blob(blob(2), &Reading::untyped(Role::Markdown), &empty)
        .unwrap();
    assert_eq!(
        writer
            .blob(blob(1), &Reading::untyped(Role::Markdown))
            .unwrap(),
        Some(markdown())
    );
    assert_eq!(
        writer
            .blob(blob(2), &Reading::untyped(Role::Markdown))
            .unwrap(),
        Some(empty)
    );
    assert_eq!(
        writer
            .blob(blob(3), &Reading::untyped(Role::Markdown))
            .unwrap(),
        None
    );
}

#[test]
fn a_file_s_text_is_stored_once_by_its_blob() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    let text = |heading: Option<&str>, body: &str| board_model::Text {
        heading: heading.map(str::to_owned),
        body: body.to_owned(),
    };
    writer
        .put_text(blob(1), &text(Some("Plan"), "# Plan\nprose"))
        .unwrap();
    writer.put_text(blob(1), &text(None, "other")).unwrap();
    writer.put_text(blob(2), &text(None, "prose")).unwrap();
    let rows: Vec<(String, Option<String>, String)> = writer
        .connection()
        .prepare("SELECT blob, heading, body FROM main.texts ORDER BY blob")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        [
            (
                blob(1).to_string(),
                Some("Plan".to_owned()),
                "# Plan\nprose".to_owned()
            ),
            (blob(2).to_string(), None, "prose".to_owned()),
        ]
    );
}

#[test]
fn an_index_of_the_previous_format_without_texts_is_deleted_and_rebuilt_with_them_and_their_index()
{
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let file = location(cache.path(), Path::new(ROOT));
    let previous = (INDEX_VERSION - 1).to_string();
    let old = Connection::open(&file).unwrap();
    old.execute_batch("DROP TABLE texts").unwrap();
    old.execute(
        "UPDATE state SET value = ?1 WHERE key = 'index_version'",
        [&previous],
    )
    .unwrap();
    drop(old);
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let tables: i64 = index
        .connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('texts', 'texts_fts')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 2);
    assert!(!has_fact(index));
}

#[test]
fn a_tree_keeps_names_that_show_alike_apart_and_exact_and_its_files_show_them_lossily() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    let names: [&[u8]; 4] = [b"x", b"x.json", b"\xff.md", b"\xfe.md"];
    let rows: Vec<_> = names
        .iter()
        .map(|name| board_tree::TreeRow {
            name: name.to_vec(),
            mode: 0o100_644,
            object: blob(1),
            size: None,
            segment: None,
            code: None,
        })
        .collect();
    writer
        .put_tree(&board_tree::TreeRows { id: blob(9), rows })
        .unwrap();
    let mut stored: Vec<_> = writer.tree(blob(9)).unwrap().unwrap();
    stored.sort_by(|a, b| a.name.cmp(&b.name));
    let mut expected = names.map(<[u8]>::to_vec);
    expected.sort();
    assert_eq!(
        stored.into_iter().map(|row| row.name).collect::<Vec<_>>(),
        expected
    );
    let files = writer.files(blob(9)).unwrap();
    let shown: BTreeSet<_> = files.keys().map(String::as_str).collect();
    assert_eq!(shown, BTreeSet::from(["x", "x.json", "\u{fffd}.md"]));
}

#[test]
fn a_writer_counts_each_blob_lookup_whether_or_not_the_index_holds_the_blob() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    writer
        .put_blob(blob(1), &Reading::untyped(Role::Json), &record())
        .unwrap();
    assert_eq!(writer.blobs_read(), 0);
    assert!(
        writer
            .blob(blob(1), &Reading::untyped(Role::Json))
            .unwrap()
            .is_some()
    );
    assert!(
        writer
            .blob(blob(2), &Reading::untyped(Role::Json))
            .unwrap()
            .is_none()
    );
    assert_eq!(writer.blobs_read(), 2);
}

#[test]
fn a_writer_counts_each_validation_lookup_whether_or_not_the_index_holds_it() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    writer
        .put_validation(blob(1), blob(2), &ValidationFact::Valid(Vec::new()))
        .unwrap();
    assert_eq!(writer.validations_read(), 0);
    assert!(validation(&writer, blob(1), blob(2)).unwrap().is_some());
    assert!(validation(&writer, blob(3), blob(2)).unwrap().is_none());
    assert_eq!(writer.validations_read(), 2);
}

#[test]
fn a_stored_tree_reads_back_and_one_never_stored_is_none() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    let rows = vec![board_tree::TreeRow {
        name: "a.json".into(),
        mode: 0o100_644,
        object: blob(2),
        size: Some(2),
        segment: Some("a".into()),
        code: None,
    }];
    writer
        .put_tree(&board_tree::TreeRows {
            id: blob(1),
            rows: rows.clone(),
        })
        .unwrap();
    assert_eq!(writer.tree(blob(1)).unwrap(), Some(rows));
    assert_eq!(writer.tree(blob(3)).unwrap(), None);
}

/// Writes one blob fact to a new index file, then decides when `decided`
/// or drops the writer otherwise. Returns whether the file then holds it.
fn kept_after(decided: bool) -> bool {
    let cache = tempfile::tempdir().unwrap();
    let open = || Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let writer = open().write().unwrap();
    writer
        .put_blob(blob(1), &Reading::untyped(Role::Json), &record())
        .unwrap();
    if decided {
        drop(writer.decide(Vec::new()).unwrap());
    } else {
        drop(writer);
    }
    has_fact(open())
}

#[test]
fn a_writer_dropped_before_it_decides_rolls_back_what_it_wrote() {
    assert!(!kept_after(false));
}

#[test]
fn a_writer_that_decides_commits_what_it_wrote() {
    assert!(kept_after(true));
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test writes garbage where the index lives"
)]
fn overwrite(file: &Path, bytes: &[u8]) {
    std::fs::write(file, bytes).unwrap();
}

#[test]
fn each_board_has_its_own_index_file_under_the_cache() {
    let cache = Path::new("/cache");
    let one = location(cache, Path::new("/boards/one"));
    let two = location(cache, Path::new("/boards/two"));
    assert_ne!(one, two);
    assert!(one.starts_with("/cache/board"));
    assert_eq!(
        one.file_name().unwrap().to_str().unwrap(),
        format!("index-{INDEX_VERSION}.sqlite"),
        "the name carries the format"
    );
    assert_eq!(
        one.parent().unwrap().file_name().unwrap().len(),
        64,
        "the directory is a SHA-256 in hex"
    );
}

#[test]
fn a_blob_that_fails_keeps_its_reason_and_one_that_parses_has_none() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    writer
        .put_blob(blob(1), &Reading::untyped(Role::Json), &record())
        .unwrap();
    writer
        .put_blob(blob(7), &Reading::untyped(Role::Json), &unparsed())
        .unwrap();
    assert_eq!(
        writer.blob(blob(7), &Reading::untyped(Role::Json)).unwrap(),
        Some(unparsed())
    );
    assert_eq!(
        writer.blob(blob(1), &Reading::untyped(Role::Json)).unwrap(),
        Some(record())
    );
}

#[test]
fn an_index_reopens_with_the_facts_it_was_given() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    assert_eq!(
        index.storage(),
        &Storage::File(location(cache.path(), Path::new(ROOT)))
    );
    let writer = index.write().unwrap();
    assert_eq!(
        writer.blob(blob(1), &Reading::untyped(Role::Json)).unwrap(),
        Some(record())
    );
    assert_eq!(
        writer
            .blob(blob(1), &Reading::untyped(Role::Schema))
            .unwrap(),
        None
    );
}

#[test]
fn an_index_that_falls_back_is_empty_and_in_memory_and_leaves_the_file() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let index = Index::fall_back().unwrap();
    assert_eq!(index.storage(), &Storage::Memory(Fallback::Busy));
    assert!(!has_fact(index));
    let file = location(cache.path(), Path::new(ROOT));
    assert_eq!(holds(&file), (1, INDEX_VERSION.to_string()));
}

#[test]
fn a_new_index_file_has_16_kib_pages_and_keeps_each_body_once_in_a_rowid_table() {
    let cache = tempfile::tempdir().unwrap();
    let writer = Index::open(Some(cache.path()), Path::new(ROOT))
        .unwrap()
        .write()
        .unwrap();
    writer
        .put_body(blob(1), &canonical_json(&serde_json::json!({"a": 1})))
        .unwrap();
    writer
        .put_body(blob(1), &canonical_json(&serde_json::json!({"a": 1})))
        .unwrap();
    drop(writer.decide(Vec::new()).unwrap());
    let file = Connection::open(location(cache.path(), Path::new(ROOT))).unwrap();
    let page_size: i64 = file
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    assert_eq!(page_size, 16_384);
    let rows: Vec<(i64, String)> = file
        .prepare("SELECT rowid, blob FROM bodies")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(rows, [(1, blob(1).to_string())]);
}

#[test]
fn a_corrupt_index_is_deleted_and_rebuilt() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let file = location(cache.path(), Path::new(ROOT));
    overwrite(
        &file,
        b"this is not a database, and it is long enough to be read",
    );
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    assert_eq!(index.storage(), &Storage::File(file));
    assert!(!has_fact(index));
}

#[test]
fn an_index_whose_format_differs_from_its_name_is_deleted_and_rebuilt() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let file = location(cache.path(), Path::new(ROOT));
    Connection::open(&file)
        .unwrap()
        .execute(
            "UPDATE state SET value = '0' WHERE key = 'index_version'",
            [],
        )
        .unwrap();
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    assert_eq!(index.storage(), &Storage::File(file));
    assert!(!has_fact(index));
}

/// Leaves the filled index's fact only in a file called `name` beside it,
/// of format `version`, and returns a connection holding that file open,
/// as the build that uses it would.
fn beside(cache: &Path, name: &str, version: &str) -> (PathBuf, Connection) {
    drop(filled(cache));
    let file = location(cache, Path::new(ROOT));
    let other = file.with_file_name(name);
    if other != file {
        let connection = Connection::open(&file).unwrap();
        connection
            .execute("VACUUM INTO ?1", [other.to_str().unwrap()])
            .unwrap();
        connection.execute("DELETE FROM blobs", []).unwrap();
    }
    let holder = Connection::open(&other).unwrap();
    holder
        .execute(
            "UPDATE state SET value = ?1 WHERE key = 'index_version'",
            [version],
        )
        .unwrap();
    (other, holder)
}

/// The facts and format of the file at `path`, read afresh.
fn holds(path: &Path) -> (i64, String) {
    Connection::open(path)
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM blobs),
                    (SELECT value FROM state WHERE key = 'index_version')",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

#[test]
fn an_index_of_this_format_is_reused_while_another_build_has_it_open() {
    let cache = tempfile::tempdir().unwrap();
    let file = location(cache.path(), Path::new(ROOT));
    let name = file.file_name().unwrap().to_str().unwrap();
    let (other, _holder) = beside(cache.path(), name, &INDEX_VERSION.to_string());
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    assert_eq!(index.storage(), &Storage::File(file));
    assert!(has_fact(index), "it opened the same file");
    assert_eq!(holds(&other), (1, INDEX_VERSION.to_string()));
}

#[test]
fn an_index_another_process_holds_past_the_wait_is_replaced_by_one_in_memory() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let holder = Connection::open(location(cache.path(), Path::new(ROOT))).unwrap();
    holder
        .execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE")
        .unwrap();
    let started = Instant::now();
    let wait = Duration::from_millis(200);
    let index = Index::open_waiting(Some(cache.path()), Path::new(ROOT), wait).unwrap();
    assert!(started.elapsed() >= wait, "it waits before giving up");
    assert_eq!(index.storage(), &Storage::Memory(Fallback::Busy));
    assert!(!has_fact(index), "the index in memory starts empty");
}

/// Holds the write lock of the index in `cache` from another connection
/// for `hold`, on a thread that commits once the hold is over. Returns once
/// the lock is held.
fn hold_lock(cache: &Path, hold: Duration) -> std::thread::JoinHandle<()> {
    let holder = Connection::open(location(cache, Path::new(ROOT))).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(hold);
        holder.execute_batch("COMMIT").unwrap();
    })
}

#[test]
fn a_write_waiting_past_the_short_wait_takes_the_lock_once_it_is_free_and_says_how_long_it_waited()
{
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let hold = Duration::from_millis(400);
    let released = hold_lock(cache.path(), hold);
    let started = Instant::now();
    let (writer, waited) = index.write_waiting(Duration::from_secs(20));
    let elapsed = started.elapsed();
    let writer = writer.unwrap();
    released.join().unwrap();
    assert!(waited >= Duration::from_millis(300), "it waited {waited:?}");
    assert!(waited <= elapsed, "it waited {waited:?} of {elapsed:?}");
    assert!(matches!(writer.storage(), Storage::File(_)));
    writer
        .put_blob(blob(2), &Reading::untyped(Role::Json), &record())
        .unwrap();
    writer.decide(Vec::new()).unwrap();
}

#[test]
fn a_write_waiting_gives_up_busy_at_its_limit_and_says_how_long_it_waited() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let released = hold_lock(cache.path(), Duration::from_secs(2));
    let limit = Duration::from_millis(300);
    let (writer, waited) = index.write_waiting(limit);
    assert!(matches!(writer, Err(IndexError::Busy { .. })));
    assert!(waited >= limit, "it waited {waited:?}");
    assert!(waited < Duration::from_secs(2), "it waited {waited:?}");
    released.join().unwrap();
}

#[test]
fn a_write_waiting_on_a_free_index_waits_for_nothing_and_its_writer_waits_the_short_wait_again() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let (writer, waited) = index.write_waiting(Duration::from_secs(90));
    let writer = writer.unwrap();
    assert!(waited < Duration::from_secs(1), "it waited {waited:?}");
    let timeout: i64 = writer
        .connection()
        .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
        .unwrap();
    assert_eq!(
        timeout,
        i64::try_from(crate::open::BUSY_WAIT.as_millis()).unwrap()
    );
}

#[test]
fn an_index_another_process_is_writing_is_used_without_waiting_for_it() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let holder = Connection::open(location(cache.path(), Path::new(ROOT))).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    assert!(
        matches!(index.storage(), Storage::File(_)),
        "a reader shares the file with one writer"
    );
    assert!(has_fact(index));
}

#[test]
fn an_index_another_process_has_released_is_used() {
    let cache = tempfile::tempdir().unwrap();
    drop(filled(cache.path()));
    let holder = Connection::open(location(cache.path(), Path::new(ROOT))).unwrap();
    holder.execute_batch("BEGIN EXCLUSIVE; COMMIT").unwrap();
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    assert!(matches!(index.storage(), Storage::File(_)));
    assert!(has_fact(index));
}

#[test]
fn with_no_cache_the_index_is_in_memory() {
    let index = Index::open(None, Path::new(ROOT)).unwrap();
    assert_eq!(index.storage(), &Storage::Memory(Fallback::NoCache));
}

/// One source and one mount, the mount resolved to `target` or failed.
fn mounting(target: Result<ObjectId, Code>) -> (Source, Vec<MountPoint>) {
    let source = Source::Commit(blob(2));
    let mount = MountPoint {
        source: source.clone(),
        path: "vendor/other".into(),
        target,
    };
    (source, vec![mount])
}

/// Stores the sources and mounts `first`, then sets `then` in a deferred
/// transaction. Returns whether it wrote, and what the index then holds.
fn remount(
    first: Result<ObjectId, Code>,
    then: Result<ObjectId, Code>,
) -> (bool, (BTreeSet<SourceRow>, BTreeSet<MountRow>)) {
    let index = Index::open(None, Path::new(ROOT)).unwrap();
    let repository = Path::new(ROOT);
    let (source, mounts) = mounting(first);
    let writer = index.write().unwrap();
    writer
        .set_mounts(&[(source, Some(blob(3)), repository)], &mounts)
        .unwrap();
    let index = writer.decide(Vec::new()).unwrap().index;
    let (source, mounts) = mounting(then);
    let writer = index.deferred().unwrap();
    writer
        .set_mounts(&[(source, Some(blob(3)), repository)], &mounts)
        .unwrap();
    (writer.wrote().unwrap(), writer.mounted().unwrap())
}

#[test]
fn setting_the_sources_and_mounts_the_index_holds_writes_nothing() {
    let (wrote, (sources, mounts)) = remount(Ok(blob(4)), Ok(blob(4)));
    assert!(!wrote);
    assert_eq!(sources.len(), 1);
    assert_eq!(
        mounts
            .into_iter()
            .map(|row| (row.2, row.3))
            .collect::<Vec<_>>(),
        [(Some(blob(4).to_string()), None)]
    );
}

#[test]
fn setting_other_sources_or_mounts_writes_them() {
    let (wrote, (sources, mounts)) = remount(Ok(blob(4)), Err(Code::MountInvalid));
    assert!(wrote);
    assert_eq!(sources.len(), 1);
    assert_eq!(
        mounts
            .into_iter()
            .map(|row| (row.2, row.3))
            .collect::<Vec<_>>(),
        [(None, Some(Code::MountInvalid.as_str().to_owned()))]
    );
}

#[test]
fn a_validation_stores_its_outcome_and_the_references_it_found_in_order() {
    type Row = (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
    );
    let cache = tempfile::tempdir().unwrap();
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let writer = index.write().unwrap();
    let valid = ValidationFact::Valid(vec![
        RefFact {
            pointer: "/owner".to_owned(),
            target: "/people/ada".parse().unwrap(),
            accepts: Some(vec!["test/person/v1".parse().unwrap()]),
            local: false,
        },
        RefFact {
            pointer: "/blocks".to_owned(),
            target: "/tasks/b".parse().unwrap(),
            accepts: None,
            local: true,
        },
    ]);
    let invalid = ValidationFact::Invalid {
        code: Code::RecordInvalid,
        pointer: "/due".to_owned(),
        reason: "5 is not of type \"string\"".to_owned(),
        failures: 2,
    };
    assert_eq!(validation(&writer, blob(1), blob(2)).unwrap(), None);
    writer.put_validation(blob(1), blob(2), &valid).unwrap();
    writer.put_validation(blob(3), blob(2), &invalid).unwrap();
    assert_eq!(validation(&writer, blob(1), blob(2)).unwrap(), Some(valid));
    assert_eq!(
        validation(&writer, blob(3), blob(2)).unwrap(),
        Some(invalid)
    );
    assert_eq!(validation(&writer, blob(1), blob(4)).unwrap(), None);
    writer.decide(Vec::new()).unwrap();
    let file = Connection::open(location(cache.path(), Path::new(ROOT))).unwrap();
    let rows: Vec<Row> = file
        .prepare("SELECT record, code, pointer, reason, failures FROM validations ORDER BY record")
        .unwrap()
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        [
            (blob(1).to_string(), None, None, None, None),
            (
                blob(3).to_string(),
                Some("board::record::invalid".to_owned()),
                Some("/due".to_owned()),
                Some("5 is not of type \"string\"".to_owned()),
                Some(2)
            ),
        ]
    );
    let accepts: String = file
        .query_row("SELECT accepts FROM refs WHERE ordinal = 0", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(accepts, r#"["test/person/v1"]"#, "agents read it as JSON");
}

#[test]
fn a_query_cannot_write_and_leaves_the_index_writable() {
    let cache = tempfile::tempdir().unwrap();
    let view = filled(cache.path());
    let refused = view
        .query("DELETE FROM main.blobs", 10, None, LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    let admitted = view
        .query("SELECT count(*) AS n FROM main.blobs", 10, None, LIMIT)
        .unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(1)]]);
    // A pragma function passes the readonly check, so only `query_only` stops
    // this one writing the statistics it gathers.
    let refused = view
        .query("SELECT count(*) FROM pragma_optimize(-1)", 10, None, LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    let writer = view.index.into_inner().write().unwrap();
    writer
        .put_blob(blob(2), &Reading::untyped(Role::Json), &record())
        .unwrap();
    writer.decide(Vec::new()).unwrap();
}

#[test]
fn a_query_keeps_the_rows_within_its_budget() {
    let cache = tempfile::tempdir().unwrap();
    let view = filled(cache.path());
    let kept = |bytes| {
        let budget = crate::Budget {
            bytes,
            row: 1,
            value: |_| 1,
        };
        let rows = view
            .query(
                "SELECT * FROM (VALUES (1), (2), (3))",
                10,
                Some(budget),
                LIMIT,
            )
            .unwrap();
        (rows.rows.len(), rows.truncated, rows.over_budget)
    };
    assert_eq!(kept(6), (3, false, false), "6 bytes fit 3 rows of 2");
    assert_eq!(kept(5), (2, true, true), "5 bytes fit 2");
}

thread_local! {
    /// How many values the budget below has counted on this thread.
    static COUNTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn a_query_refuses_a_first_row_past_its_budget_as_soon_as_it_is_counted() {
    let cache = tempfile::tempdir().unwrap();
    let view = filled(cache.path());
    let budget = |bytes| crate::Budget {
        bytes,
        row: 0,
        value: |_| {
            COUNTED.set(COUNTED.get() + 1);
            1
        },
    };
    COUNTED.set(0);
    let refused = view
        .query("SELECT 1, 2, 3", 10, Some(budget(1)), LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::OutputOverBudget);
    assert_eq!(COUNTED.get(), 2, "it stops at the value past the budget");
    COUNTED.set(0);
    let admitted = view
        .query("SELECT 1, 2, 3", 10, Some(budget(3)), LIMIT)
        .unwrap();
    assert_eq!(admitted.rows.len(), 1);
    assert_eq!(COUNTED.get(), 3);
}

#[test]
fn a_failure_of_the_database_is_the_indexs_and_any_other_is_the_querys() {
    let failure = |code| rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None);
    for code in [
        rusqlite::ffi::SQLITE_BUSY,
        rusqlite::ffi::SQLITE_LOCKED,
        rusqlite::ffi::SQLITE_IOERR,
        rusqlite::ffi::SQLITE_CORRUPT,
        rusqlite::ffi::SQLITE_NOTADB,
        rusqlite::ffi::SQLITE_NOMEM,
        rusqlite::ffi::SQLITE_CANTOPEN,
    ] {
        assert_eq!(
            crate::query::blame(failure(code), &crate::query::Timed::new(LIMIT)).code(),
            Code::IndexFailed,
            "{code}"
        );
    }
    for code in [rusqlite::ffi::SQLITE_ERROR, rusqlite::ffi::SQLITE_READONLY] {
        assert_eq!(
            crate::query::blame(failure(code), &crate::query::Timed::new(LIMIT)).code(),
            Code::QueryInvalid,
            "{code}"
        );
    }
    assert_eq!(
        crate::query::blame(
            rusqlite::Error::MultipleStatement,
            &crate::query::Timed::new(LIMIT)
        )
        .code(),
        Code::QueryInvalid
    );
}

fn journal_mode(view: &View) -> String {
    view.connection()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_view_reads_the_index_file_through_a_memory_map() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let mapped: i64 = index
        .connection()
        .query_row("PRAGMA mmap_size", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mapped, 1 << 30);
}

#[test]
fn a_query_cannot_run_a_pragma_but_can_call_a_pragma_function() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let refused = index
        .query("PRAGMA journal_mode=delete", 10, None, LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    assert_eq!(journal_mode(&index), "wal");
    let admitted = index
        .query(
            "SELECT name FROM pragma_table_info('blobs') LIMIT 1",
            10,
            None,
            LIMIT,
        )
        .unwrap();
    assert_eq!(admitted.rows.len(), 1);
    assert_eq!(journal_mode(&index), "wal");
    // The readonly check passes this statement, so only the authorizer stops
    // it changing the connection.
    let refused = index
        .query("PRAGMA writable_schema=1", 10, None, LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    let writable: i64 = index
        .connection()
        .query_row("PRAGMA writable_schema", [], |row| row.get(0))
        .unwrap();
    assert_eq!(writable, 0);
}

#[test]
fn a_pragma_function_given_a_name_that_is_not_utf8_returns_no_rows() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let admitted = index
        .query(
            "SELECT count(*) FROM pragma_table_info(CAST(x'ff' AS TEXT))",
            10,
            None,
            LIMIT,
        )
        .unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(0)]]);
}

#[test]
fn a_query_cannot_attach_or_detach_a_database_and_one_that_reads_runs() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let target = cache.path().join("x.sqlite");
    let sql = format!("ATTACH '{}' AS x", target.display());
    let refused = index.query(&sql, 10, None, LIMIT).unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    assert!(!target.exists(), "no file is created");
    let refused = index
        .query("DETACH DATABASE temp", 10, None, LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    let admitted = index.query("SELECT 7", 10, None, LIMIT).unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(7)]]);
}

/// The names of the databases open on the connection under `index`.
fn databases(index: &View) -> Vec<String> {
    let connection = index.connection();
    let mut statement = connection
        .prepare("SELECT name FROM pragma_database_list")
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn a_query_cannot_attach_a_file_named_by_an_expression_and_one_that_reads_runs() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let before = databases(&index);
    for (name, sql) in [
        ("concatenated", "ATTACH '{}'||'' AS a"),
        ("selected", "ATTACH (SELECT '{}') AS b"),
    ] {
        let target = cache.path().join(name);
        let sql = sql.replace("{}", &target.display().to_string());
        let refused = index.query(&sql, 10, None, LIMIT).unwrap_err();
        assert_eq!(refused.code(), Code::QueryInvalid, "{sql}");
        assert!(!target.exists(), "no file is created by {sql}");
    }
    assert_eq!(databases(&index), before);
    let admitted = index.query("SELECT 7", 10, None, LIMIT).unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(7)]]);
}

/// Only the authorizer protects `extra`: a DETACH passes the readonly check
/// and SQLite itself allows it, unlike a DETACH of `temp` or `main`.
#[test]
fn a_query_cannot_detach_a_database_by_name_or_by_expression() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    index
        .connection()
        .execute_batch("ATTACH ':memory:' AS extra")
        .unwrap();
    for sql in ["DETACH DATABASE extra", "DETACH 'extra'||''"] {
        let refused = index.query(sql, 10, None, LIMIT).unwrap_err();
        assert_eq!(refused.code(), Code::QueryInvalid, "{sql}");
        assert!(
            databases(&index).contains(&"extra".to_owned()),
            "{sql} leaves the database attached"
        );
    }
}

/// `EXPLAIN` runs nothing, so `query_only` never stops it, and the authorizer
/// allows a DELETE. It reports the readonly state of the statement it explains.
#[test]
fn a_query_cannot_explain_a_write_and_can_explain_a_read() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let refused = index
        .query("EXPLAIN DELETE FROM main.blobs", 10, None, LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    let admitted = index
        .query("EXPLAIN SELECT count(*) FROM main.blobs", 1, None, LIMIT)
        .unwrap();
    assert_eq!(admitted.rows.len(), 1);
}

/// Each statement raises authorizer actions that are not ATTACH or DETACH,
/// so none of them may reach the authorizer as an action it cannot name.
#[test]
fn the_statements_agents_write_are_all_authorized() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    for (sql, expected) in [
        (
            "SELECT count(*) FROM json_each('[1,2,3]')",
            serde_json::json!(3),
        ),
        (
            "SELECT json_extract('{\"a\":4}', '$.a')",
            serde_json::json!(4),
        ),
        (
            "SELECT count(*) FROM pragma_table_info('state')",
            serde_json::json!(2),
        ),
        (
            "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 3) \
             SELECT sum(n) FROM c",
            serde_json::json!(6),
        ),
        (
            "WITH a(n) AS (SELECT 5) SELECT n FROM a",
            serde_json::json!(5),
        ),
        (
            "SELECT count(*) FROM (SELECT 1 UNION SELECT 2)",
            serde_json::json!(2),
        ),
        (
            "SELECT max(x) OVER () FROM (SELECT 8 AS x)",
            serde_json::json!(8),
        ),
        ("SELECT count(*) FROM entries", serde_json::json!(0)),
        ("SELECT count(*) FROM main.blobs", serde_json::json!(1)),
    ] {
        let admitted = index.query(sql, 10, None, LIMIT).unwrap();
        assert_eq!(admitted.rows, [vec![expected]], "{sql}");
    }
}

#[test]
fn a_statement_that_cannot_compile_on_a_broken_index_is_the_index_failing() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    index
        .connection()
        .execute_batch("DROP TABLE main.state")
        .unwrap();
    let refused = index
        .query("SELECT 1 FROM nowhere", 10, None, LIMIT)
        .unwrap_err();
    assert_eq!(refused.code(), Code::IndexFailed, "{refused:?}");
}

/// The time limit the tests give a query unless a test is about the limit.
const LIMIT: Time = Time::wall(Duration::from_secs(1));

#[test]
fn a_statement_past_a_short_limit_is_stopped_naming_it_and_the_same_statement_under_a_longer_limit_returns_its_rows()
 {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    // Many thousands of times the steps between checks of the clock, so it
    // runs well past a millisecond and well within a minute.
    let slow = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 2000000) \
                SELECT count(*) FROM c";
    let refused = index
        .query(slow, 10, None, Time::wall(Duration::from_millis(1)))
        .unwrap_err();
    assert_eq!(refused.code(), Code::QueryTimeout);
    assert_eq!(
        refused.to_string(),
        "the query ran longer than 1ms of wall-clock time, its wall-clock limit"
    );
    let admitted = index
        .query(slow, 10, None, Time::wall(Duration::from_secs(60)))
        .unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(2_000_000)]]);
}

#[test]
fn a_query_that_runs_too_long_is_stopped_and_a_bounded_one_finishes() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let unbounded = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c) \
                     SELECT count(*) FROM c";
    let refused = index.query(unbounded, 10, None, LIMIT).unwrap_err();
    assert_eq!(refused.code(), Code::QueryTimeout);
    // Many times the steps between checks of the clock, and still well
    // within the time limit.
    let bounded = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < 10000) \
                   SELECT count(*) FROM c";
    // The stopped query's limit has passed, so a statement outside any query
    // finishes only if that query took its clock away.
    let after: i64 = index
        .connection()
        .query_row(bounded, [], |row| row.get(0))
        .unwrap();
    assert_eq!(after, 10000);
    let admitted = index.query(bounded, 10, None, LIMIT).unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(10000)]]);
    assert_eq!(journal_mode(&index), "wal");
    assert!(
        has_fact(index.index.into_inner()),
        "the index is still writable"
    );
}

#[test]
fn a_query_cannot_vacuum_into_a_file() {
    let cache = tempfile::tempdir().unwrap();
    let index = filled(cache.path());
    let target = cache.path().join("v.sqlite");
    let sql = format!("VACUUM INTO '{}'", target.display());
    let refused = index.query(&sql, 10, None, LIMIT).unwrap_err();
    assert_eq!(refused.code(), Code::QueryInvalid);
    assert!(!target.exists(), "no file is created");
    let admitted = index
        .query("SELECT count(*) AS n FROM main.blobs", 10, None, LIMIT)
        .unwrap();
    assert_eq!(admitted.rows, [vec![serde_json::json!(1)]]);
}

#[test]
fn a_validation_reads_back_with_none_one_or_many_references_in_order_and_only_its_own() {
    let reference = |n: usize| RefFact {
        pointer: format!("/blocks/{n}"),
        target: format!("/tasks/{n}").parse().unwrap(),
        accepts: None,
        local: n == 1,
    };
    let none = ValidationFact::Valid(Vec::new());
    let one = ValidationFact::Valid(vec![reference(0)]);
    let many = ValidationFact::Valid((0..3).map(reference).collect());
    let cache = tempfile::tempdir().unwrap();
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let writer = index.write().unwrap();
    writer.put_validation(blob(1), blob(9), &none).unwrap();
    writer.put_validation(blob(1), blob(8), &many).unwrap();
    writer.put_validation(blob(2), blob(9), &one).unwrap();
    writer.put_validation(blob(3), blob(9), &many).unwrap();
    assert_eq!(validation(&writer, blob(1), blob(9)).unwrap(), Some(none));
    assert_eq!(validation(&writer, blob(2), blob(9)).unwrap(), Some(one));
    assert_eq!(
        validation(&writer, blob(3), blob(9)).unwrap(),
        Some(many.clone())
    );
    assert_eq!(validation(&writer, blob(1), blob(8)).unwrap(), Some(many));
    assert_eq!(validation(&writer, blob(2), blob(8)).unwrap(), None);
}

#[test]
fn an_index_keeps_temporary_tables_in_memory_when_created_reopened_or_held_in_memory() {
    let cache = tempfile::tempdir().unwrap();
    // `SQLite` reads 2 as MEMORY; the default, 0, keeps them in a file.
    let temp_store = |index: Index| -> i64 {
        (index.connection)
            .query_row("PRAGMA temp_store", [], |row| row.get(0))
            .unwrap()
    };
    let open = || Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    assert_eq!(temp_store(open()), 2, "created");
    assert_eq!(temp_store(open()), 2, "reopened");
    assert_eq!(temp_store(Index::fall_back().unwrap()), 2, "in memory");
}

/// A blob id from `number`, so a test can name more than 256.
fn numbered(number: u32) -> ObjectId {
    let mut bytes = [0; 20];
    bytes[..4].copy_from_slice(&number.to_be_bytes());
    ObjectId::Sha1(bytes)
}

#[test]
fn validations_read_in_batches_are_what_one_lookup_each_reads() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    let schema = blob(200);
    let reference = |at: u32| RefFact {
        pointer: format!("/see/{at}"),
        target: format!("/tasks/t{at}").parse().unwrap(),
        accepts: at
            .is_multiple_of(2)
            .then(|| vec!["test/task/v1".parse().unwrap()]),
        local: at.is_multiple_of(3),
    };
    // Every third record is invalid, every third valid with two
    // references, every third never checked.
    let mut pairs = Vec::new();
    for at in 0..1_000 {
        let record = numbered(at);
        pairs.push((record, schema));
        let fact = match at % 3 {
            0 => ValidationFact::Invalid {
                code: Code::RecordInvalid,
                pointer: format!("/n/{at}"),
                reason: "wrong".to_owned(),
                failures: u64::from(at % 7),
            },
            1 => ValidationFact::Valid(vec![reference(at), reference(at + 1)]),
            _ => continue,
        };
        writer.put_validation(record, schema, &fact).unwrap();
    }
    // A pair asked twice, and one under another schema, read as one each.
    pairs.push((numbered(1), schema));
    pairs.push((numbered(1), blob(201)));
    let batched = writer.validations(&pairs).unwrap();
    assert_eq!(writer.validations_read(), pairs.len());
    let mut held = 0;
    for (record, schema) in &pairs {
        let one = validation(&writer, *record, *schema).unwrap();
        held += usize::from(one.is_some());
        assert_eq!(batched.get(&(*record, *schema)), one.as_ref(), "{record}");
    }
    assert_eq!(batched.len(), 667);
    assert_eq!(held, 668, "the pair asked twice counts twice");
}

#[test]
fn an_index_opened_on_a_file_or_in_memory_plans_each_statement_once_whatever_it_binds() {
    use rusqlite::config::DbConfig;
    let cache = tempfile::tempdir().unwrap();
    let file = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let memory = Index::fall_back().unwrap();
    for index in [file, memory] {
        let stable = index
            .connection
            .db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG);
        assert!(stable.unwrap(), "{:?}", index.storage());
    }
    let plain = Connection::open_in_memory().unwrap();
    let default = plain.db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG);
    assert!(
        !default.unwrap(),
        "SQLite's default replans on a new binding"
    );
}
