//! Facts a run puts before it holds the write lock: kept in memory, read
//! back by the run, and committed in short batches from a second connection
//! once there are more than a threshold of them (docs/architecture/index.md,
//! Facts in batches).

use std::cell::Cell;
use std::collections::HashMap;

use board_model::{Digest, Stat};
use board_tree::{
    Directories, DirectoryListing, Entry, Held, Item, ItemType, Probed, Status, TreeRow, TreeRows,
};

use super::*;
use crate::Batching;

/// A blob fact's blob, one for each `n`.
fn numbered(n: u32) -> ObjectId {
    let mut bytes = [0; 20];
    bytes[..4].copy_from_slice(&n.to_be_bytes());
    ObjectId::Sha1(bytes)
}

/// The index file in `cache`, opened to batch as `batching` says.
fn open(cache: &Path, batching: Batching) -> Index {
    Index::open(Some(cache), Path::new(ROOT))
        .unwrap()
        .batching(batching)
}

/// How many blob facts another connection sees in the index file in
/// `cache`.
fn seen(cache: &Path) -> i64 {
    let other = Connection::open(location(cache, Path::new(ROOT))).unwrap();
    other
        .query_row("SELECT count(*) FROM blobs", [], |row| row.get(0))
        .unwrap()
}

/// Puts the blob facts `numbered(0)` to `numbered(count - 1)`.
fn put_numbered(writer: &Writer, count: u32) {
    for n in 0..count {
        writer
            .put_blob(numbered(n), &Reading::untyped(Role::Json), &record())
            .unwrap();
    }
}

thread_local! {
    static NOW: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// A clock that moves 10 ms on at each reading.
fn ticking() -> Duration {
    NOW.with(|now| {
        now.set(now.get() + Duration::from_millis(10));
        now.get()
    })
}

impl Writer {
    /// Times batches by `clock` in place of the process's.
    fn clock(&mut self, clock: fn() -> Duration) {
        self.batch.get_mut().clock = clock;
    }
}

#[test]
fn a_run_of_up_to_two_thousand_rows_writes_them_in_its_own_transaction_at_its_end() {
    let cache = tempfile::tempdir().unwrap();
    let writer = open(cache.path(), Batching::DEFAULT).deferred().unwrap();
    assert_eq!(Batching::DEFAULT.rows, 2_000);
    put_numbered(&writer, 2_000);
    assert_eq!(seen(cache.path()), 0, "no other connection sees them yet");
    assert_eq!(writer.batches(), Vec::<Duration>::new());
    assert!(writer.wrote().unwrap(), "it has put rows to commit");
    writer.decide(Vec::new()).unwrap();
    assert_eq!(seen(cache.path()), 2_000);
}

#[test]
fn past_two_thousand_rows_other_connections_see_batches_of_at_most_100_ms_before_the_run_ends() {
    let cache = tempfile::tempdir().unwrap();
    let mut writer = open(cache.path(), Batching::DEFAULT).deferred().unwrap();
    assert_eq!(Batching::DEFAULT.limit, Duration::from_millis(100));
    // Each row takes 10 ms by this clock, so a batch holds ten rows.
    writer.clock(ticking);
    put_numbered(&writer, 2_101);
    assert_eq!(
        seen(cache.path()),
        2_001,
        "the first 2,001 rows are committed"
    );
    let batches = writer.batches();
    assert_eq!(batches.len(), 201);
    assert!(
        batches
            .iter()
            .all(|batch| *batch <= Duration::from_millis(100)),
        "{batches:?}"
    );
    writer.decide(Vec::new()).unwrap();
    assert_eq!(
        seen(cache.path()),
        2_101,
        "the rest are committed at the end"
    );
}

#[test]
fn a_run_that_committed_batches_is_busy_at_its_first_changing_write_and_a_run_that_did_not_is_not()
{
    for batched in [true, false] {
        let cache = tempfile::tempdir().unwrap();
        drop(filled(cache.path()));
        let rows = if batched { 0 } else { Batching::DEFAULT.rows };
        let batching = Batching {
            rows,
            ..Batching::DEFAULT
        };
        let writer = open(cache.path(), batching).deferred().unwrap();
        // The run reads, so it has a snapshot the batches move past.
        writer.worktree().unwrap();
        put_numbered(&writer, 3);
        let pruned = writer.prune();
        assert_eq!(
            matches!(pruned, Err(IndexError::Busy { .. })),
            batched,
            "batched {batched}: {pruned:?}"
        );
        assert_eq!(seen(cache.path()), if batched { 4 } else { 1 });
    }
}

#[test]
fn a_run_holding_the_write_lock_puts_its_rows_into_its_own_transaction() {
    let cache = tempfile::tempdir().unwrap();
    let batching = Batching {
        rows: 0,
        ..Batching::DEFAULT
    };
    let writer = open(cache.path(), batching).write().unwrap();
    put_numbered(&writer, 3);
    assert_eq!(writer.batches(), Vec::<Duration>::new());
    assert_eq!(seen(cache.path()), 0);
    writer.decide(Vec::new()).unwrap();
    assert_eq!(seen(cache.path()), 3);
}

#[test]
fn an_index_in_memory_never_batches() {
    let batching = Batching {
        rows: 0,
        ..Batching::DEFAULT
    };
    let writer = Index::fall_back()
        .unwrap()
        .batching(batching)
        .deferred()
        .unwrap();
    put_numbered(&writer, 3);
    assert_eq!(writer.batches(), Vec::<Duration>::new());
    assert!(
        writer
            .blob(numbered(2), &Reading::untyped(Role::Json))
            .unwrap()
            .is_some()
    );
}

/// What a run put of each kind of fact, to read back before it decides.
struct Put {
    markdown: Reading,
    reference: RefFact,
    root: ObjectId,
    inner: Vec<TreeRow>,
    scan: Digest,
    held: Held,
    stamp: Digest,
    probed: Probed,
    stat: Stat,
    directories: Directories,
}

fn tree_row(name: &str, mode: u32, object: ObjectId) -> TreeRow {
    TreeRow {
        name: name.into(),
        mode,
        object,
        size: None,
        segment: None,
        code: None,
    }
}

/// Puts one fact of each kind through `writer`.
fn put_each(writer: &Writer) -> Put {
    let markdown = Reading::untyped(Role::Markdown);
    writer
        .put_blob(blob(1), &markdown, &super::markdown())
        .unwrap();
    let reference = RefFact {
        pointer: "/parent".to_owned(),
        target: "/tasks/a".parse().unwrap(),
        accepts: None,
        local: true,
    };
    writer
        .put_validation(
            blob(2),
            blob(3),
            &ValidationFact::Valid(vec![reference.clone()]),
        )
        .unwrap();
    let inner = vec![tree_row("a.md", 0o100_644, blob(1))];
    writer
        .put_tree(&TreeRows {
            id: blob(5),
            rows: inner.clone(),
        })
        .unwrap();
    let root = blob(4);
    writer
        .put_tree(&TreeRows {
            id: root,
            rows: vec![
                tree_row("d", 0o40_000, blob(5)),
                tree_row("b.json", 0o100_644, blob(2)),
            ],
        })
        .unwrap();
    let scan = Digest::of(b"scan");
    let held = Held {
        path: "boards/x.json".to_owned(),
        logical: "/boards/x".parse().unwrap(),
        blob: blob(6),
        mount: None,
    };
    writer
        .put_pointers(&scan, std::slice::from_ref(&held))
        .unwrap();
    let stamp = Digest::of(b"stamp");
    let probed = Probed {
        path: "/repositories/x".into(),
        root: blob(7),
        common: None,
        origin: Some("origin".to_owned()),
    };
    writer.put_probe(&stamp, &probed).unwrap();
    let stat = Stat {
        size: 3,
        modified_ns: 0,
        changed_ns: 0,
        inode: 1,
        mode: 0o100_644,
    };
    let worktree = writer.worktree().unwrap();
    let entry = Entry {
        path: "tasks/a.md".to_owned(),
        logical: Some("/tasks/a.md".parse().unwrap()),
        blob: Some(blob(1)),
        status: Status::Ok,
        stat: Some(stat),
        size: Some(3),
        link: None,
    };
    writer.sync_worktree(worktree, &[entry]).unwrap();
    let listing = DirectoryListing {
        stat,
        listed_ns: 2_000_000_000,
        items: vec![Item {
            name: b"a.md".to_vec(),
            file_type: Some(ItemType::File),
        }],
    };
    let directories = Directories::from([("tasks".into(), listing)]);
    writer
        .sync_directories(&Directories::new(), &directories)
        .unwrap();
    Put {
        markdown,
        reference,
        root,
        inner,
        scan,
        held,
        stamp,
        probed,
        stat,
        directories,
    }
}

#[test]
fn every_writer_read_sees_the_facts_the_run_put_whether_buffered_or_committed_in_batches() {
    for rows in [Batching::DEFAULT.rows, 0] {
        let cache = tempfile::tempdir().unwrap();
        let batching = Batching {
            rows,
            ..Batching::DEFAULT
        };
        let writer = open(cache.path(), batching).deferred().unwrap();
        let put = put_each(&writer);
        let batched = rows == 0;
        assert_eq!(seen(cache.path()), i64::from(batched), "batched {batched}");
        assert_eq!(writer.batches().is_empty(), !batched);
        assert_eq!(
            writer.blob(blob(1), &put.markdown).unwrap(),
            Some(markdown())
        );
        assert_eq!(
            writer.validation(blob(2), blob(3)).unwrap(),
            Some(ValidationFact::Valid(vec![put.reference.clone()]))
        );
        assert!(writer.has_tree(put.root).unwrap());
        assert_eq!(writer.tree(blob(5)).unwrap(), Some(put.inner.clone()));
        assert_eq!(
            writer.files(put.root).unwrap(),
            HashMap::from([
                ("d/a.md".to_owned(), Some(blob(1))),
                ("b.json".to_owned(), Some(blob(2))),
            ])
        );
        assert_eq!(
            writer.pointers(&put.scan).unwrap(),
            Some(vec![put.held.clone()])
        );
        assert_eq!(writer.probe(&put.stamp).unwrap(), Some(put.probed.clone()));
        let mut worktree = writer.worktree().unwrap();
        assert_eq!(
            worktree.known("tasks/a.md", &put.stat),
            Some(blob(1)),
            "batched {batched}: the stored row and refresh time are read back"
        );
        assert_eq!(
            worktree.take_facts().get(blob(1), &put.markdown),
            Some(&markdown())
        );
        assert_eq!(writer.directories().unwrap(), put.directories);
        // After batches its snapshot is stale, and the refresh time, which
        // only its own transaction writes, makes it busy, so it goes again.
        let decided = writer.decide(Vec::new());
        assert_eq!(
            matches!(decided, Err(IndexError::Busy { .. })),
            batched,
            "{decided:?}"
        );
        let reader = open(cache.path(), Batching::DEFAULT).deferred().unwrap();
        assert_eq!(
            reader.files(put.root).unwrap().len(),
            2,
            "batched {batched}: everything was committed"
        );
        assert_eq!(reader.directories().unwrap(), put.directories);
    }
}
