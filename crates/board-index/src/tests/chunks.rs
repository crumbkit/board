//! The working tree's rows packed into chunks, which a warm run loads in
//! place of the `worktree` table.

use board_model::Stat;
use board_tree::{Entry, Status};

use super::*;

/// A file at `path` holding `blob(byte)`.
fn file(path: &str, byte: u8) -> Entry {
    Entry {
        path: path.into(),
        logical: None,
        blob: Some(blob(byte)),
        status: Status::Ok,
        stat: Some(Stat {
            size: 1,
            modified_ns: 7,
            changed_ns: -3,
            inode: u64::MAX,
            mode: 0o100_644,
        }),
        size: Some(1),
        link: None,
    }
}

/// `count` files in four folders, each holding `byte`, each record with the
/// logical path its path gives.
fn files(count: usize, byte: u8) -> Vec<Entry> {
    let mut entries: Vec<Entry> = (0..count)
        .map(|at| {
            let path = format!("{}/{at:05}.json", ["a", "b", "notes", "tasks"][at % 4]);
            let logical = format!("/{}", path.trim_end_matches(".json"));
            Entry {
                logical: logical.parse().ok(),
                ..file(&path, byte)
            }
        })
        .collect();
    entries.sort_by(|entry, other| entry.path.cmp(&other.path));
    entries
}

/// Syncs `entries` as one refresh of the index `writer` holds.
fn refresh(writer: &Writer, entries: &[Entry]) {
    let worktree = writer.worktree().unwrap();
    writer.sync_worktree(worktree, entries).unwrap();
}

/// Each chunk's first path and bytes, in order.
fn chunks(writer: &Writer) -> Vec<(String, Vec<u8>)> {
    writer
        .connection()
        .prepare("SELECT first, rows FROM main.worktree_chunks ORDER BY first")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_packed_rows_hold_what_the_worktree_table_holds_after_each_refresh() {
    let writer = Index::open(None, Path::new(ROOT)).unwrap().write().unwrap();
    let mut entries = files(1_000, 1);
    let mut odd = file("notes/odd.md", 2);
    odd.logical = "/elsewhere".parse().ok();
    odd.status = Status::Degraded(Code::JsonParse);
    odd.stat = None;
    entries.extend([
        odd,
        Entry {
            blob: None,
            ..file("z", 3)
        },
    ]);
    let mut refreshes = vec![entries.clone()];
    entries[10].blob = Some(blob(4));
    refreshes.push(entries.clone());
    entries.retain(|entry| !entry.path.starts_with("b/"));
    refreshes.push(entries.clone());
    entries.extend(
        files(2_000, 5)
            .into_iter()
            .filter(|e| e.path.starts_with("a/0")),
    );
    entries.sort_by(|entry, other| entry.path.cmp(&other.path));
    entries.dedup_by(|later, earlier| later.path == earlier.path);
    refreshes.push(entries);
    refreshes.push(Vec::new());
    for (at, entries) in refreshes.iter().enumerate() {
        refresh(&writer, entries);
        let packed = writer.packed_rows().unwrap();
        assert_eq!(packed, Some(writer.table_rows().unwrap()), "refresh {at}");
        let held = packed.map_or(0, |(_, rows)| rows.len());
        assert_eq!(held, entries.len(), "refresh {at}");
    }
}

#[test]
fn a_put_rewrites_only_the_chunk_holding_its_path() {
    let writer = Index::open(None, Path::new(ROOT)).unwrap().write().unwrap();
    let mut entries = files(1_000, 1);
    refresh(&writer, &entries);
    let before = chunks(&writer);
    assert!(before.len() >= 4, "1,000 rows make several chunks");
    entries[500].blob = Some(blob(2));
    refresh(&writer, &entries);
    let after = chunks(&writer);
    let differ = (before.iter().zip(&after)).filter(|(old, new)| old != new);
    assert_eq!(before.len(), after.len());
    assert_eq!(differ.count(), 1, "only the chunk holding the path changed");
    assert!(writer.packed_rows().unwrap().is_some());
}

/// A chunk that does not decode, and a missing one, each make the load read
/// the table, and the next refresh packs every row again.
#[test]
fn a_corrupt_or_missing_chunk_loads_the_table_and_is_packed_again() {
    for damage in [
        "UPDATE main.worktree_chunks SET rows = x'05ff' WHERE first = ''",
        "DELETE FROM main.worktree_chunks WHERE first = (SELECT max(first) FROM main.worktree_chunks)",
    ] {
        let writer = Index::open(None, Path::new(ROOT)).unwrap().write().unwrap();
        let entries = files(1_000, 1);
        refresh(&writer, &entries);
        let packed = chunks(&writer);
        writer.connection().execute(damage, []).unwrap();
        assert_eq!(writer.packed_rows().unwrap(), None, "{damage}");
        let mut worktree = writer.worktree().unwrap();
        let first = &entries[0];
        assert_eq!(
            worktree.known(&first.path, first.stat.as_ref().unwrap()),
            first.blob
        );
        writer.sync_worktree(worktree, &entries).unwrap();
        assert_eq!(chunks(&writer), packed, "{damage}");
    }
}
