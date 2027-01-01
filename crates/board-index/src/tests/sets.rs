//! Sets of decided rows: a run that keeps a set for a place deletes every
//! set of that place but the one written just before it, with its
//! references, and counts a prune.

use board_model::{Board, Change, Digest, LogicalPath};

use super::*;
use crate::resolutions::Reached;
use crate::sets::Place;

fn key(name: &str) -> Digest {
    Digest::of(name.as_bytes())
}

fn route(path: &str) -> LogicalPath {
    path.parse().unwrap()
}

/// One committed entry at `path`.
fn entry(path: &str) -> Resolved {
    Resolved {
        source: Source::Commit(blob(1)),
        path: path.to_owned(),
        logical: None,
        blob: Some(blob(2)),
        size: None,
        role: Some(Role::Json),
        typed: None,
        schema: None,
        kind: Kind::Json,
        code: None,
        change: Change::Committed,
    }
}

/// Keeps a set of two rows, with one reference, under `name` for `place`.
fn keep(writer: &Writer, name: &str, place: Place<'_>) {
    let rows = [entry("a.json"), entry("b.json")];
    writer
        .put_decision(&key(name), place, rows.iter().map(|row| (row, None)))
        .unwrap();
    let reached = Reached {
        pointer: "/see".to_owned(),
        link: false,
        target: route("/a"),
        location: None,
        code: None,
    };
    let own = Board {
        repository: ROOT.into(),
        source: Source::Commit(blob(1)),
    };
    writer
        .put_references(&key(name), &own, [("a.json", &reached)])
        .unwrap();
}

/// Keeps each of `names` for `place`, each in a run of its own.
fn kept_in_turn(index: Index, place: Place<'_>, names: &[&str]) -> Index {
    names.iter().fold(index, |index, name| {
        let writer = index.write().unwrap();
        keep(&writer, name, place);
        writer.decide(Vec::new()).unwrap().index
    })
}

/// The keys `table` holds rows under, as `names` names them, in order.
fn held(index: &Index, table: &str, names: &[&str]) -> Vec<String> {
    let sql = format!("SELECT DISTINCT key FROM main.{table}");
    let keys: Vec<String> = (index.connection.prepare(&sql).unwrap())
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (names.iter())
        .filter(|name| keys.contains(&key(name).hex()))
        .map(|name| (*name).to_owned())
        .collect()
}

fn prunes(index: &Index) -> i64 {
    index
        .connection
        .query_row(crate::schema::PRUNES, [], |row| row.get(0))
        .unwrap()
}

const NAMES: [&str; 5] = ["a", "b", "c", "x", "y"];

#[test]
fn a_third_set_for_one_place_deletes_the_first_with_its_references_and_counts_a_prune() {
    let vendor = route("/vendor");
    let other = route("/other");
    let index = Index::open(None, Path::new(ROOT)).unwrap();
    let index = kept_in_turn(index, Place::Mount(&other), &["x"]);
    let index = kept_in_turn(index, Place::WorkingTree, &["y"]);
    let index = kept_in_turn(index, Place::Mount(&vendor), &["a", "b"]);
    assert_eq!(held(&index, "decided", &NAMES), ["a", "b", "x", "y"]);
    assert_eq!(prunes(&index), 0, "two sets delete nothing");
    let index = kept_in_turn(index, Place::Mount(&vendor), &["c"]);
    assert_eq!(held(&index, "decided", &NAMES), ["b", "c", "x", "y"]);
    assert_eq!(held(&index, "resolutions", &NAMES), ["b", "c", "x", "y"]);
    assert_eq!(held(&index, "sets", &NAMES), ["b", "c", "x", "y"]);
    assert_eq!(prunes(&index), 1);
}

#[test]
fn keeping_a_set_again_keeps_the_place_at_two_sets_and_deletes_the_older_one() {
    let vendor = route("/vendor");
    let index = Index::open(None, Path::new(ROOT)).unwrap();
    // Two builds alternate; a third set arrives, then the first build again.
    let index = kept_in_turn(index, Place::Mount(&vendor), &["a", "b", "a", "c", "b"]);
    assert_eq!(held(&index, "decided", &NAMES), ["b", "c"]);
}

#[test]
fn a_working_tree_slot_superseded_by_another_builds_loses_its_inputs_and_slot_row() {
    let index = Index::open(None, Path::new(ROOT)).unwrap();
    let writer = index.write().unwrap();
    let slot = Slot {
        key: "tree".to_owned(),
        head: None,
        directories: Vec::new(),
        probes: Vec::new(),
    };
    for name in ["a", "b", "c"] {
        keep(&writer, name, Place::WorkingTree);
        writer.put_slot(&key(name), &slot, false).unwrap();
        let input = Input {
            path: "a.json".to_owned(),
            entry: "e".to_owned(),
            reads: Vec::new(),
        };
        writer.put_inputs(&key(name), [&input]).unwrap();
        writer
            .put_fsmonitor(
                &key(name),
                &(
                    "tok".to_owned(),
                    "tree".to_owned(),
                    None,
                    "stamp".to_owned(),
                    "build".to_owned(),
                ),
            )
            .unwrap();
    }
    let index = writer.decide(Vec::new()).unwrap().index;
    let slots = |table: &str, column: &str| -> Vec<String> {
        let sql = format!("SELECT {column} FROM main.{table} ORDER BY {column}");
        (index.connection.prepare(&sql).unwrap())
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let mut newest = vec![key("b").hex(), key("c").hex()];
    newest.sort();
    assert_eq!(slots("slots", "slot"), newest);
    assert_eq!(slots("inputs", "slot"), newest);
    assert_eq!(slots("fsmonitor", "slot"), newest);
}

#[test]
fn prune_deletes_orphaned_fsmonitor_rows_without_a_slot_row() {
    let index = Index::open(None, Path::new(ROOT)).unwrap();
    let writer = index.write().unwrap();
    let [kept_slot, orphan_slot] = [key("kept"), key("orphan")];
    let state = (
        "tok".to_owned(),
        "tree".to_owned(),
        None,
        "stamp".to_owned(),
        "build".to_owned(),
    );
    writer.put_fsmonitor(&kept_slot, &state).unwrap();
    writer.put_fsmonitor(&orphan_slot, &state).unwrap();
    writer
        .reach(&Source::WorkingTree, Some(&kept_slot), None)
        .unwrap();
    writer.prune().unwrap();
    assert!(writer.fsmonitor(&kept_slot).unwrap().is_some());
    assert!(writer.fsmonitor(&orphan_slot).unwrap().is_none());
}

/// A reader that began reading before a writer superseded a set still
/// reads every row of it until its read ends.
#[test]
fn a_reader_inside_a_read_transaction_still_sees_a_set_another_handle_deletes() {
    let cache = tempfile::tempdir().unwrap();
    let vendor = route("/vendor");
    let open = || Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let index = kept_in_turn(open(), Place::Mount(&vendor), &["a", "b"]);
    let count = |index: &Index| -> i64 {
        index
            .connection
            .query_row(
                "SELECT count(*) FROM main.decided WHERE key = ?1",
                [key("a").hex()],
                |row| row.get(0),
            )
            .unwrap()
    };
    index.connection.execute_batch("BEGIN").unwrap();
    assert_eq!(count(&index), 2);
    let writer = kept_in_turn(open(), Place::Mount(&vendor), &["c"]);
    assert_eq!(count(&writer), 0, "the writer deleted it");
    assert_eq!(count(&index), 2, "the reader's snapshot still holds it");
    index.connection.execute_batch("COMMIT").unwrap();
    assert_eq!(count(&index), 0);
}

/// Two handles keep sets for one place in turn, as two processes deciding
/// one mount at two commits would; the write lock serialises them.
#[test]
fn two_handles_keeping_sets_for_one_place_in_turn_leave_the_two_newest() {
    let cache = tempfile::tempdir().unwrap();
    let vendor = route("/vendor");
    let open = || Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let (mut first, mut second) = (Some(open()), Some(open()));
    for (turn, name) in ["a", "b", "c", "x", "y"].into_iter().enumerate() {
        let handle = if turn % 2 == 0 {
            &mut first
        } else {
            &mut second
        };
        let index = handle.take().unwrap();
        *handle = Some(kept_in_turn(index, Place::Mount(&vendor), &[name]));
    }
    let index = first.unwrap();
    assert_eq!(held(&index, "decided", &NAMES), ["x", "y"]);
}
