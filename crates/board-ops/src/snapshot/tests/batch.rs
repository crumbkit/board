//! A run that commits its facts in batches before it holds the write lock
//! (docs/architecture/index.md, Facts in batches): it answers as a run in
//! one transaction does, a run stopped after its batches leaves them for the
//! next, and a prune between the batches and the second pass loses nothing.

use std::cell::Cell;
use std::path::Path;

use board_index::{Batching, Index, IndexError};
use board_scenario::{Item, Scenario};

use crate::index::RefreshError;
use crate::tests::{board, open, task};
use crate::{Board, CheckReport};

use super::super::Need;

/// A batch after every row, so even a small board batches.
const EVERY_ROW: Batching = Batching {
    rows: 0,
    ..Batching::DEFAULT
};

/// A board of tasks, a note linking to one, and a note linking nowhere.
fn scenario() -> Scenario {
    let scenario = board();
    for n in 0..4 {
        scenario.write(
            &format!("tasks/t{n}.json"),
            Item::File(&task(r#", "project": "/projects/p""#)),
        );
    }
    scenario
        .write("notes/a.md", Item::File("# A\n\n[t0](/tasks/t0)\n"))
        .write("notes/b.md", Item::File("# B\n\n[x](/x)\n"));
    scenario
}

/// `scenario`'s board, batching as `batching` says.
fn batching(scenario: &Scenario, batching: Batching) -> Board {
    let mut board = open(scenario);
    board.batching = batching;
    board
}

/// A snapshot of `board` through the index in `cache`.
fn report(board: &Board, cache: &Path) -> CheckReport {
    let index = board.index(Some(cache)).unwrap();
    board.snapshot(index, None, Need::REPORT).unwrap().report
}

/// The report of a snapshot in one transaction, on its own cache.
fn one_pass(scenario: &Scenario) -> CheckReport {
    let cache = tempfile::tempdir().unwrap();
    report(&batching(scenario, Batching::DEFAULT), cache.path())
}

/// Asserts that a snapshot of `board` through `cache` finds every fact and
/// the decision committed: it hashes, parses and writes nothing.
fn assert_warm(board: &Board, cache: &Path) {
    let warm = report(board, cache);
    assert_eq!(warm.work.hashed, 0, "{:?}", warm.work);
    assert_eq!(warm.work.parsed, 0, "{:?}", warm.work);
    assert!(!warm.work.wrote, "{:?}", warm.work);
}

#[test]
fn a_run_that_commits_its_facts_in_batches_decides_what_one_pass_decides() {
    let scenario = scenario();
    let cache = tempfile::tempdir().unwrap();
    let board = batching(&scenario, EVERY_ROW);
    let batched = report(&board, cache.path());
    assert_eq!(batched.memory, None);
    assert_eq!(batched.entries, one_pass(&scenario).entries);
    assert_warm(&board, cache.path());
}

#[test]
fn a_run_stopped_after_its_batches_leaves_its_facts_for_the_next_run() {
    let scenario = scenario();
    let cache = tempfile::tempdir().unwrap();
    let board = batching(&scenario, EVERY_ROW);
    let index = board.index(Some(cache.path())).unwrap();
    let stopped = board.attempt(index, |writer| {
        board.refresh(writer)?;
        Err::<((), Vec<_>), _>(RefreshError::Index {
            source: IndexError::Foreign,
        })
    });
    assert!(stopped.is_err());
    let kept = Index::open(Some(cache.path()), board.repository().path())
        .unwrap()
        .deferred()
        .unwrap()
        .worktree()
        .unwrap()
        .take_facts();
    assert!(
        kept.len() >= 6,
        "the stopped run's working-tree rows and their facts are kept: {kept:?}"
    );
    assert_eq!(
        report(&board, cache.path()).entries,
        one_pass(&scenario).entries
    );
    assert_warm(&board, cache.path());
}

#[test]
fn a_prune_between_a_runs_batches_and_its_second_pass_loses_nothing() {
    let scenario = scenario();
    let cache = tempfile::tempdir().unwrap();
    let board = batching(&scenario, EVERY_ROW);
    let index = board.index(Some(cache.path())).unwrap();
    let passes = Cell::new(0);
    let (found, _, writer, entries) = board
        .attempt(index, |writer| {
            passes.set(passes.get() + 1);
            let found = board.decide(writer, None, Need::REPORT);
            if passes.get() == 1 {
                let other = Index::open(Some(cache.path()), board.repository().path())
                    .unwrap()
                    .write()
                    .unwrap();
                other.prune().unwrap();
                other.decide(Vec::new()).unwrap();
            }
            found
        })
        .unwrap();
    writer.decide(entries).unwrap();
    assert_eq!(passes.get(), 2, "the batched run went again");
    assert_eq!(found.0.entries, one_pass(&scenario).entries);
    assert_warm(&board, cache.path());
}
