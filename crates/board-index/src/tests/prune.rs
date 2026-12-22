//! Pruning: what a prune keeps and deletes, and when a writer prunes.

use board_model::{Change, canonical_json};
use board_tree::{Entry, Status, TreeRow, TreeRows};
use rusqlite::OptionalExtension as _;

use super::*;
use crate::prune::Limits;

const TREE_MODE: u32 = 0o40_000;
const FILE_MODE: u32 = 0o100_644;

fn row(name: &str, mode: u32, object: ObjectId) -> TreeRow {
    TreeRow {
        name: name.into(),
        mode,
        object,
        size: None,
        segment: Some(name.into()),
        code: None,
    }
}

fn valid(target: &str) -> ValidationFact {
    ValidationFact::Valid(vec![RefFact {
        pointer: "/see".into(),
        target: target.parse().unwrap(),
        accepts: None,
        local: false,
    }])
}

/// Stores facts about a source whose root tree is `blob(10)` with a subtree
/// `blob(11)`, about a working-tree file of blob 4, and, when `unreachable`,
/// about a tree and blobs that nothing reaches: tree 12 with blob 3, and
/// blob 5. Returns how many rows the unreachable facts add.
fn stored(writer: &Writer, unreachable: bool) -> usize {
    let repository = Path::new(ROOT);
    writer
        .set_mounts(&[(Source::WorkingTree, Some(blob(10)), repository)], &[])
        .unwrap();
    let trees = [
        (
            10,
            vec![
                row("sub", TREE_MODE, blob(11)),
                row("a.json", FILE_MODE, blob(1)),
            ],
        ),
        (11, vec![row("b.json", FILE_MODE, blob(2))]),
    ];
    for (id, rows) in trees {
        writer.put_tree(&TreeRows { id: blob(id), rows }).unwrap();
    }
    let file = Entry {
        path: "w.json".into(),
        logical: None,
        blob: Some(blob(4)),
        status: Status::Ok,
        stat: None,
        size: None,
        link: None,
    };
    let worktree = writer.worktree().unwrap();
    writer.sync_worktree(worktree, &[file]).unwrap();
    for reached in [1, 2, 4] {
        writer
            .put_blob(blob(reached), &Reading::untyped(Role::Json), &record())
            .unwrap();
        writer
            .put_body(blob(reached), &canonical_json(&serde_json::json!({})))
            .unwrap();
    }
    writer
        .put_blob(blob(4), &Reading::untyped(Role::Markdown), &markdown())
        .unwrap();
    writer.put_text(blob(4), &prose()).unwrap();
    writer
        .put_validation(blob(1), blob(2), &valid("/a"))
        .unwrap();
    writer
        .put_validation(blob(4), blob(2), &valid("/b"))
        .unwrap();
    if !unreachable {
        return 0;
    }
    writer
        .put_tree(&TreeRows {
            id: blob(12),
            rows: vec![row("c.json", FILE_MODE, blob(3))],
        })
        .unwrap();
    writer
        .put_blob(blob(5), &Reading::untyped(Role::Markdown), &markdown())
        .unwrap();
    writer.put_text(blob(5), &lantern()).unwrap();
    for gone in [3, 5] {
        writer
            .put_blob(blob(gone), &Reading::untyped(Role::Json), &record())
            .unwrap();
        let body = serde_json::json!({"title": format!("kettle {gone}")});
        writer.put_body(blob(gone), &canonical_json(&body)).unwrap();
    }
    // A reached record against a schema nothing reaches, and the reverse.
    writer
        .put_validation(blob(1), blob(5), &valid("/c"))
        .unwrap();
    writer
        .put_validation(blob(3), blob(2), &valid("/d"))
        .unwrap();
    // One tree row, three blobs with two links, two bodies and a text, two
    // validations and their refs.
    1 + 3 + 2 + 2 + 2 + 2 + 1
}

/// A Markdown file's text.
fn prose() -> board_model::Text {
    board_model::Text {
        heading: Some("Plan".to_owned()),
        body: "# Plan".to_owned(),
    }
}

/// The text of a Markdown file that only blob 5 holds.
fn lantern() -> board_model::Text {
    board_model::Text {
        heading: Some("Lantern".to_owned()),
        body: "# Lantern".to_owned(),
    }
}

/// The ids of the texts `texts_fts` finds for the FTS5 query `query`.
fn matched(index: &Index, query: &str) -> Vec<i64> {
    found(index, "texts_fts", query)
}

/// The rowids the trigram table `table` finds for the FTS5 query `query`.
fn found(index: &Index, table: &str, query: &str) -> Vec<i64> {
    let sql = format!("SELECT rowid FROM main.{table} WHERE {table} MATCH ?1 ORDER BY rowid");
    index
        .connection
        .prepare(&sql)
        .unwrap()
        .query_map([query], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// The rows of every table a prune may delete from, and the bodies and
/// texts `bodies_fts` and `texts_fts` have indexed.
fn counts(index: &Index) -> Vec<(String, i64)> {
    [
        "trees",
        "blobs",
        "bodies",
        "bodies_fts_docsize",
        "validations",
        "refs",
        "links",
        "texts",
        "texts_fts_docsize",
    ]
    .into_iter()
    .map(|table| {
        let sql = format!("SELECT count(*) FROM main.{table}");
        let count = index
            .connection
            .query_row(&sql, [], |row| row.get(0))
            .unwrap();
        (table.to_owned(), count)
    })
    .collect()
}

/// `index` holding the facts `stored` gives, with blob 3 unreachable when
/// `unreachable`. Returns it and the rows nothing reaches.
fn filled_with(index: Index, unreachable: bool) -> (Index, usize) {
    let writer = index.write().unwrap();
    let rows = stored(&writer, unreachable);
    (writer.decide(Vec::new()).unwrap().index, rows)
}

/// Prunes `index`, and returns it and the rows the prune deleted.
fn prune(index: Index) -> (Index, usize) {
    let writer = index.write().unwrap();
    let pruned = writer.prune().unwrap();
    (writer.decide(Vec::new()).unwrap().index, pruned)
}

fn memory() -> Index {
    Index::open(None, Path::new(ROOT)).unwrap()
}

#[test]
fn a_prune_deletes_the_facts_no_source_or_working_tree_file_reaches() {
    let (index, unreachable) = filled_with(memory(), true);
    let (reached, _) = filled_with(memory(), false);
    let (index, pruned) = prune(index);
    assert_eq!(pruned, unreachable);
    assert_eq!(counts(&index), counts(&reached));
}

#[test]
fn a_prune_that_deletes_a_text_deletes_its_trigrams_and_a_word_only_it_held_finds_nothing() {
    let (index, _) = filled_with(memory(), true);
    assert_eq!(matched(&index, "\"lantern\"").len(), 1);
    let plan = matched(&index, "\"plan\"");
    assert_eq!(plan.len(), 1);
    let (index, _) = prune(index);
    assert_eq!(matched(&index, "\"lantern\""), Vec::<i64>::new());
    assert_eq!(matched(&index, "\"plan\""), plan);
}

#[test]
fn a_prune_that_deletes_a_body_deletes_its_trigrams_and_a_word_only_it_held_finds_nothing() {
    let (index, _) = filled_with(memory(), true);
    assert_eq!(found(&index, "bodies_fts", "\"KETTLE 5\"").len(), 1);
    assert_eq!(found(&index, "bodies_fts", "\"kettle\"").len(), 2);
    let (index, _) = prune(index);
    assert_eq!(found(&index, "bodies_fts", "\"kettle\""), Vec::<i64>::new());
}

#[test]
fn a_prune_keeps_every_fact_a_source_or_working_tree_file_reaches() {
    let (index, _) = filled_with(memory(), false);
    let before = counts(&index);
    let (index, pruned) = prune(index);
    assert_eq!(pruned, 0);
    assert_eq!(counts(&index), before);
    assert!(counts(&index).iter().all(|(_, count)| *count > 0));
}

fn pages(index: &Index) -> i64 {
    index
        .connection
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap()
}

/// Records `pages` as the index's size after its last prune.
fn pruned_at(index: &Index, pages: i64) {
    index
        .connection
        .execute(
            "INSERT OR REPLACE INTO state (key, value) VALUES ('pruned_pages', ?1)",
            [pages.to_string()],
        )
        .unwrap();
}

/// The value of `key` in `state`.
fn state(index: &Index, key: &str) -> Option<String> {
    index
        .connection
        .query_row("SELECT value FROM state WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
        .unwrap()
}

fn prune_if_doubled(index: Index) -> (Index, usize) {
    let writer = index.write().unwrap();
    let pruned = writer.prune_step().unwrap();
    (writer.decide(Vec::new()).unwrap().index, pruned)
}

/// The prunes `index` has counted.
fn prunes_counted(index: &Index) -> i64 {
    index
        .connection
        .query_row(crate::schema::PRUNES, [], |row| row.get(0))
        .unwrap()
}

/// Runs one prune step within `limits` in a writer of its own, and returns
/// the index and the rows the step deleted.
fn step(index: Index, limits: &Limits) -> (Index, usize) {
    let writer = index.write().unwrap();
    let deleted = writer.prune_step_within(limits).unwrap();
    (writer.decide(Vec::new()).unwrap().index, deleted)
}

/// Runs prune steps within `limits`, each in a writer of its own, until the
/// prune under way ends. Returns the index, the rows the steps deleted and
/// how many steps ran.
fn stepped(mut index: Index, limits: &Limits) -> (Index, usize, usize) {
    let (mut deleted, mut steps) = (0, 0);
    while state(&index, "prune_step").is_some() {
        let (next, rows) = step(index, limits);
        index = next;
        deleted += rows;
        steps += 1;
        assert!(steps < 10_000, "the prune ends");
    }
    (index, deleted, steps)
}

/// Limits of one row, page and merge step, so each step stops early.
const ONE: Limits = Limits {
    rows: 1,
    pages: 1,
    merge: 1,
};

/// `index` with a prune begun, as a writer that finds it doubled begins one.
fn begun(index: Index) -> Index {
    pruned_at(&index, 1);
    let writer = index.write().unwrap();
    writer.begin_prune().unwrap();
    writer.decide(Vec::new()).unwrap().index
}

#[test]
fn a_prune_run_in_steps_of_one_row_deletes_what_one_whole_prune_deletes() {
    let (index, unreachable) = filled_with(memory(), true);
    let (reached, _) = filled_with(memory(), false);
    let (index, deleted, steps) = stepped(begun(index), &ONE);
    assert_eq!(deleted, unreachable);
    assert_eq!(counts(&index), counts(&reached));
    assert_eq!(found(&index, "bodies_fts", "\"kettle\""), Vec::<i64>::new());
    assert_eq!(matched(&index, "\"lantern\""), Vec::<i64>::new());
    assert!(steps > unreachable, "{steps} steps");
}

#[test]
fn a_prune_step_stops_at_its_limit_and_the_next_writing_run_continues_from_there() {
    let (index, _) = filled_with(memory(), true);
    let writer = index.write().unwrap();
    for gone in 20..30 {
        writer
            .put_blob(blob(gone), &Reading::untyped(Role::Json), &record())
            .unwrap();
    }
    let index = begun(writer.decide(Vec::new()).unwrap().index);
    let two = Limits { rows: 2, ..ONE };
    let mut index = index;
    let mut seen = Vec::new();
    while state(&index, "prune_step").is_some() {
        let before = (state(&index, "prune_step"), state(&index, "prune_at"));
        let (next, deleted) = step(index, &two);
        index = next;
        // At most the limit, and the rest of the last unit it reached with
        // that unit's links: blob 5 is read two ways, and as Markdown it
        // has two links.
        assert!(deleted <= 5, "{deleted} rows");
        let after = (state(&index, "prune_step"), state(&index, "prune_at"));
        assert_ne!(before, after, "each step moves the prune on");
        seen.push(after);
    }
    let blobs: i64 = index
        .connection
        .query_row("SELECT count(*) FROM main.blobs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(blobs, 4, "the reached blobs, one of them read two ways");
    assert!(seen.len() > 6, "the blobs alone took several steps");
}

#[test]
fn a_rolled_back_prune_step_runs_again_in_the_next_writing_run() {
    let (index, unreachable) = filled_with(memory(), true);
    let mut index = begun(index);
    // Steps until one would delete rows, and rolls that one back.
    let rows = loop {
        let before = (state(&index, "prune_step"), state(&index, "prune_at"));
        let rows = counts(&index);
        let writer = index.write().unwrap();
        if writer.prune_step_within(&ONE).unwrap() == 0 {
            index = writer.decide(Vec::new()).unwrap().index;
            continue;
        }
        index = writer.rollback().unwrap();
        let after = (state(&index, "prune_step"), state(&index, "prune_at"));
        assert_eq!(after, before, "the rollback undid the step's state");
        assert_eq!(counts(&index), rows, "and its deletes");
        break rows;
    };
    let (index, deleted) = step(index, &ONE);
    assert!(deleted > 0, "the same step runs again");
    assert_ne!(counts(&index), rows);
    let (_, rest, _) = stepped(index, &ONE);
    assert_eq!(deleted + rest, unreachable);
}

#[test]
fn a_fact_written_between_two_prune_steps_survives_the_prune() {
    let (index, _) = filled_with(memory(), true);
    // The first step reads what the sources and working tree reach.
    let (index, _) = step(begun(index), &ONE);
    let writer = index.write().unwrap();
    let files = [4, 30].map(|byte| Entry {
        path: format!("w{byte}.json"),
        logical: None,
        blob: Some(blob(byte)),
        status: Status::Ok,
        stat: None,
        size: None,
        link: None,
    });
    let worktree = writer.worktree().unwrap();
    writer.sync_worktree(worktree, &files).unwrap();
    writer
        .put_blob(blob(30), &Reading::untyped(Role::Json), &record())
        .unwrap();
    let index = writer.decide(Vec::new()).unwrap().index;
    let (index, _, _) = stepped(index, &ONE);
    let kept: i64 = index
        .connection
        .query_row(
            "SELECT count(*) FROM main.blobs WHERE blob = ?1",
            [blob(30).to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn a_writer_with_no_prune_under_way_and_an_index_short_of_double_takes_no_step() {
    let (index, _) = filled_with(memory(), true);
    pruned_at(&index, pages(&index));
    let (index, pruned) = prune_if_doubled(index);
    assert_eq!(pruned, 0);
    assert_eq!(state(&index, "prune_step"), None);
}

#[test]
fn a_writer_starts_a_prune_once_the_index_has_doubled_and_its_steps_finish_it() {
    let (index, unreachable) = filled_with(memory(), true);
    let (reached, _) = filled_with(memory(), false);
    pruned_at(&index, pages(&index) / 2);
    let (index, pruned) = prune_if_doubled(index);
    assert!(pruned <= unreachable);
    assert!(state(&index, "prune_step").is_some(), "a prune has begun");
    let (index, rest, _) = stepped(index, &Limits::STEP);
    assert_eq!(pruned + rest, unreachable);
    assert_eq!(counts(&index), counts(&reached));
    assert!(prunes_counted(&index) >= 1);
    assert_eq!(
        state(&index, "pruned_pages"),
        Some(pages(&index).to_string())
    );
    assert_eq!(state(&index, "prune_at"), None);
}

#[test]
fn a_new_index_records_its_size_at_its_first_writer_without_pruning() {
    let (index, _) = filled_with(memory(), true);
    let before = counts(&index);
    assert_eq!(state(&index, "pruned_pages"), None);
    let (index, pruned) = prune_if_doubled(index);
    assert_eq!(pruned, 0);
    assert_eq!(counts(&index), before);
    assert_eq!(state(&index, "prunes"), None, "no prune ran");
    assert_eq!(
        state(&index, "pruned_pages"),
        Some(pages(&index).to_string())
    );
}

#[test]
fn a_writer_does_not_prune_before_the_index_has_doubled() {
    let (index, _) = filled_with(memory(), true);
    let before = counts(&index);
    pruned_at(&index, pages(&index) / 2 + 1);
    let (index, pruned) = prune_if_doubled(index);
    assert_eq!(pruned, 0);
    assert_eq!(counts(&index), before);
}

#[test]
fn a_prune_gives_the_pages_it_frees_back_to_the_file() {
    let cache = tempfile::tempdir().unwrap();
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let writer = index.write().unwrap();
    let large = serde_json::json!({ "text": "x".repeat(800_000) });
    writer.put_body(blob(9), &canonical_json(&large)).unwrap();
    let index = writer.decide(Vec::new()).unwrap().index;
    let full = pages(&index);
    let (index, _) = prune(index);
    let free: i64 = index
        .connection
        .query_row("PRAGMA freelist_count", [], |row| row.get(0))
        .unwrap();
    assert_eq!(free, 0);
    assert!(
        pages(&index) < full / 2,
        "{} of {full} pages",
        pages(&index)
    );
    assert_eq!(state(&index, "unmerged_body_bytes").as_deref(), Some("0"));
}

/// How many leaf pages the segments of `bodies_fts` hold: FTS5 numbers a
/// segment's pages from segment 1's first, 2 to the 37th.
fn leaves(index: &Index) -> i64 {
    index
        .connection
        .query_row(
            "SELECT count(*) FROM bodies_fts_data WHERE id >= 137438953472",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn a_prune_that_deletes_few_body_bytes_leaves_bodies_fts_unmerged_and_counts_the_bytes() {
    let (index, _) = filled_with(memory(), true);
    let before = leaves(&index);
    let (index, _) = prune(index);
    let body = canonical_json(&serde_json::json!({"title": "kettle 3"}));
    let gone = 2 * body.as_str().len();
    assert_eq!(state(&index, "unmerged_body_bytes"), Some(gone.to_string()));
    assert!(leaves(&index) > before, "the delete marks wait for a merge");
}

/// The pages of the fixture's index once a prune has deleted what nothing
/// reaches, before it merges or gives pages back: the size the prune
/// compares the unmerged bytes against.
fn pages_after_the_prunes_deletes() -> i64 {
    let (index, _) = filled_with(memory(), true);
    let mut index = begun(index);
    while state(&index, "prune_step").as_deref() != Some("merge") {
        index = step(index, &Limits::WHOLE).0;
    }
    pages(&index)
}

/// Fills an index whose earlier prunes left `earlier` bytes of deleted
/// bodies unmerged, where `earlier` is the least total that reaches the
/// merge threshold less `short`, prunes it, and returns it with `earlier`
/// and the `bodies_fts` leaf pages before the prune. The threshold is read
/// from the size the prune compares against, so it holds for any page
/// count, and the fixture is checked to give that size every time it is
/// built.
fn pruned_short_of_the_merge(short: i64) -> (Index, i64, i64) {
    let after = pages_after_the_prunes_deletes();
    assert_eq!(after, pages_after_the_prunes_deletes(), "a fixed fixture");
    let (index, _) = filled_with(memory(), true);
    let size: i64 = index
        .connection
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    let share = crate::schema::MERGE_SHARE;
    let reaches = (after * size + share - 1) / share;
    let earlier = reaches - short;
    index
        .connection
        .execute(
            "INSERT INTO state (key, value) VALUES ('unmerged_body_bytes', ?1)",
            [earlier],
        )
        .unwrap();
    let before = leaves(&index);
    let (index, _) = prune(index);
    (index, earlier, before)
}

/// The bytes of the bodies the fixture's prune deletes.
fn fixture_gone() -> i64 {
    let body = canonical_json(&serde_json::json!({"title": "kettle 3"}));
    i64::try_from(2 * body.as_str().len()).unwrap()
}

#[test]
fn a_prune_adds_the_body_bytes_it_deletes_to_the_bytes_earlier_prunes_left_unmerged() {
    let gone = fixture_gone();
    let (index, earlier, before) = pruned_short_of_the_merge(gone + 1);
    assert_eq!(
        state(&index, "unmerged_body_bytes"),
        Some((earlier + gone).to_string())
    );
    assert!(
        leaves(&index) > before,
        "one byte short of a tenth, no merge"
    );
}

#[test]
fn prunes_whose_deleted_body_bytes_together_reach_a_tenth_of_the_file_merge_bodies_fts() {
    let gone = fixture_gone();
    let (index, _, before) = pruned_short_of_the_merge(gone);
    assert_eq!(state(&index, "unmerged_body_bytes").as_deref(), Some("0"));
    assert!(leaves(&index) < before, "the merge drops the delete marks");
}

/// Builds the views of one handle on an index file over a record nothing
/// reaches, lets a second handle on the file write, pruning when `prunes`,
/// then queries the views through the first.
fn queried_after_another_handle_writes(prunes: bool, sql: &str) -> Result<Rows, IndexError> {
    let cache = tempfile::tempdir().unwrap();
    let first = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let (first, _) = filled_with(first, true);
    let writer = first.write().unwrap();
    let first = writer
        .decide(vec![Resolved {
            source: Source::WorkingTree,
            path: "c.json".into(),
            logical: None,
            blob: Some(blob(3)),
            size: None,
            role: Some(Role::Json),
            typed: None,
            schema: Some(blob(2)),
            kind: Kind::Record,
            code: None,
            change: Change::Uncommitted,
        }])
        .unwrap()
        .view()
        .unwrap();
    let second = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let writer = second.write().unwrap();
    if prunes {
        writer.prune().unwrap();
    } else {
        writer
            .put_blob(blob(6), &Reading::untyped(Role::Json), &record())
            .unwrap();
    }
    writer.decide(Vec::new()).unwrap();
    first.query(sql, 10, None, LIMIT)
}

const READS: &str = "SELECT type, status FROM entries";
const INVALID: &str = "SELECT 1 FROM nowhere";

#[test]
fn a_query_after_another_process_prunes_is_refused_as_pruned() {
    let refused = queried_after_another_handle_writes(true, READS).unwrap_err();
    assert!(matches!(refused, IndexError::Pruned), "{refused:?}");
}

/// The run that refuses as pruned builds its views again, which may be what
/// the statement needed.
#[test]
fn a_query_that_cannot_compile_after_another_process_prunes_is_refused_as_pruned() {
    let refused = queried_after_another_handle_writes(true, INVALID).unwrap_err();
    assert!(matches!(refused, IndexError::Pruned), "{refused:?}");
}

#[test]
fn a_query_that_cannot_compile_after_another_process_writes_without_pruning_is_invalid() {
    let refused = queried_after_another_handle_writes(false, INVALID).unwrap_err();
    assert!(matches!(refused, IndexError::Query { .. }), "{refused:?}");
}

#[test]
fn a_query_after_another_process_writes_without_pruning_reads_the_views() {
    let rows = queried_after_another_handle_writes(false, READS).unwrap();
    assert_eq!(
        rows.rows,
        [[serde_json::json!("test/task/v1"), serde_json::json!("ok")]]
    );
}

#[test]
fn a_new_index_vacuums_incrementally() {
    let cache = tempfile::tempdir().unwrap();
    let index = Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let mode: i64 = index
        .connection
        .query_row("PRAGMA auto_vacuum", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, 2, "incremental");
}

/// The objects `temp.kept` holds.
fn kept_objects(writer: &Writer) -> std::collections::BTreeSet<String> {
    writer
        .connection()
        .prepare("SELECT object FROM temp.kept")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// The ids a fact step's deletes test against `temp.kept` for the units
/// `first` to `last` of `table`: each unit, and for validations and refs
/// each row's schema too.
fn tested(writer: &Writer, table: &str, unit: &str, first: &str, last: &str) -> Vec<String> {
    let schema = if unit == "record" {
        format!(" UNION SELECT schema FROM main.{table} WHERE record BETWEEN ?1 AND ?2")
    } else {
        String::new()
    };
    let sql = format!("SELECT {unit} FROM main.{table} WHERE {unit} BETWEEN ?1 AND ?2{schema}");
    writer
        .connection()
        .prepare(&sql)
        .unwrap()
        .query_map([first, last], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn each_window_s_range_keeps_what_the_whole_recompute_keeps_of_the_ids_its_deletes_test() {
    let (index, _) = filled_with(memory(), true);
    let writer = index.write().unwrap();
    writer
        .connection()
        .execute_batch(crate::schema::KEPT)
        .unwrap();
    let whole = kept_objects(&writer);
    let mut windows = 0;
    for group in crate::schema::GROUPS
        .iter()
        .filter(|group| !group.kept.is_empty())
    {
        let table = group.name;
        let unit = if table == "trees" {
            "tree"
        } else if matches!(table, "validations" | "refs") {
            "record"
        } else {
            "blob"
        };
        let sql = format!("SELECT DISTINCT {unit} FROM main.{table} ORDER BY {unit}");
        let units: Vec<String> = writer
            .connection()
            .prepare(&sql)
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for (at, first) in units.iter().enumerate() {
            for last in &units[at..] {
                writer.keep_range(group, first, last).unwrap();
                let range = kept_objects(&writer);
                for id in tested(&writer, table, unit, first, last) {
                    assert_eq!(
                        range.contains(&id),
                        whole.contains(&id),
                        "{table} from {first} to {last}: {id}"
                    );
                }
                windows += 1;
            }
        }
    }
    assert!(windows > 20, "{windows} windows");
}
