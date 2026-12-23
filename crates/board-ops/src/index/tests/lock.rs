//! Waiting for the index's write lock when another process holds it
//! (docs/architecture/index.md, A busy index): a board that git tracks
//! many files of waits long, because indexing it again in memory costs more.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use board_index::{Fallback, Index};
use board_scenario::{Item, Scenario};

use crate::Board;
use crate::index::LockWait;
use crate::snapshot::Need;
use crate::tests::{board, open, task};

/// The files git's index tracks in [`tracked`]'s board.
const TRACKED: u32 = 3;

/// The board with three notes committed and tracked by git's index, and a
/// cache whose index a first snapshot filled.
fn tracked() -> (Scenario, tempfile::TempDir) {
    let scenario = board();
    let notes = [
        ("notes/a.md", "a"),
        ("notes/b.md", "b"),
        ("notes/c.md", "c"),
    ];
    for (path, text) in notes {
        scenario.write(path, Item::File(text));
    }
    let commit = scenario.commit(&notes);
    scenario.track(commit);
    assert_eq!(scenario.index().len(), TRACKED as usize);
    let cache = tempfile::tempdir().unwrap();
    let board = open(&scenario);
    let index = board.index(Some(cache.path())).unwrap();
    board.snapshot(index, None, Need::REPORT).unwrap();
    (scenario, cache)
}

/// Holds the write lock of `board`'s index in `cache` from another
/// connection for `hold`, on a thread that then commits. Returns once the
/// lock is held.
fn hold_lock(board: &Board, cache: &std::path::Path, hold: Duration) -> JoinHandle<()> {
    let writer = Index::open(Some(cache), board.repository().path())
        .unwrap()
        .write()
        .unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(hold);
        writer.decide(Vec::new()).unwrap();
    })
}

/// A snapshot of `scenario`'s board after one task changed, while another
/// connection holds the lock for `hold`, waiting as `wait` says. Returns the
/// snapshot's report and how long it took.
fn locked(
    scenario: &Scenario,
    cache: &std::path::Path,
    hold: Duration,
    wait: LockWait,
) -> (crate::CheckReport, Duration) {
    scenario.write("tasks/new.json", Item::Fresh(&task("")));
    let mut board = open(scenario);
    board.lock_wait = wait;
    let index = board.index(Some(cache)).unwrap();
    let released = hold_lock(&board, cache, hold);
    let started = Instant::now();
    let report = board.snapshot(index, None, Need::REPORT).unwrap().report;
    let took = started.elapsed();
    released.join().unwrap();
    (report, took)
}

/// A wait of 200 ms on a board below `gate` tracked files, and of `long`
/// on one at or above it.
fn waiting(gate: u32, long: Duration) -> LockWait {
    LockWait {
        short: Duration::from_millis(200),
        long,
        gate,
    }
}

#[test]
fn a_board_at_the_gate_waits_past_the_short_wait_and_decides_only_what_changed_in_the_file() {
    let (scenario, cache) = tracked();
    let hold = Duration::from_millis(800);
    let (report, took) = locked(
        &scenario,
        cache.path(),
        hold,
        waiting(TRACKED, Duration::from_secs(20)),
    );
    assert_eq!(report.memory, None, "it answered from the file");
    assert!(took >= hold, "it waited for the lock: {took:?}");
    assert_eq!(report.work.hashed, 1, "only the changed task was hashed");
    assert!(report.work.wrote);
}

#[test]
fn a_board_below_the_gate_waits_only_the_short_wait_and_falls_back_to_memory() {
    let (scenario, cache) = tracked();
    let (report, took) = locked(
        &scenario,
        cache.path(),
        Duration::from_millis(1500),
        waiting(TRACKED + 1, Duration::from_secs(20)),
    );
    assert_eq!(report.memory, Some(Fallback::Busy));
    assert!(
        took < Duration::from_millis(1500),
        "it gave up early: {took:?}"
    );
    assert!(report.work.hashed > 1, "it indexed the whole board again");
}

#[test]
fn a_long_wait_that_runs_out_falls_back_to_memory() {
    let (scenario, cache) = tracked();
    let long = Duration::from_secs(1);
    let (report, took) = locked(
        &scenario,
        cache.path(),
        Duration::from_secs(2),
        waiting(TRACKED, long),
    );
    assert_eq!(report.memory, Some(Fallback::Busy));
    assert!(took >= long, "it waited the long wait: {took:?}");
}

#[test]
fn a_second_run_waits_for_a_new_index_s_first_build_and_answers_from_the_file() {
    let scenario = board();
    let notes = [
        ("notes/a.md", "a"),
        ("notes/b.md", "b"),
        ("notes/c.md", "c"),
    ];
    for (path, text) in notes {
        scenario.write(path, Item::File(text));
    }
    let commit = scenario.commit(&notes);
    scenario.track(commit);
    let cache = tempfile::tempdir().unwrap();
    let mut board = open(&scenario);
    board.lock_wait = waiting(TRACKED, Duration::from_secs(20));
    // The first build holds the lock of the new file from its start and
    // commits once, after it has indexed everything.
    let first = Index::open(Some(cache.path()), board.repository().path())
        .unwrap()
        .write()
        .unwrap();
    let index = board.index(Some(cache.path())).unwrap();
    let hold = Duration::from_millis(800);
    let built = std::thread::spawn(move || {
        std::thread::sleep(hold);
        first.decide(Vec::new()).unwrap();
    });
    let started = Instant::now();
    let report = board.snapshot(index, None, Need::REPORT).unwrap().report;
    let took = started.elapsed();
    built.join().unwrap();
    assert_eq!(report.memory, None, "it answered from the file");
    assert!(took >= hold, "it waited for the build: {took:?}");
}

#[test]
fn the_production_wait_is_5_s_below_48_000_tracked_files_and_90_s_from_there() {
    let wait = LockWait::DEFAULT;
    assert_eq!(wait.limit(0), Duration::from_secs(5));
    assert_eq!(wait.limit(47_999), Duration::from_secs(5));
    assert_eq!(wait.limit(48_000), Duration::from_secs(90));
    assert_eq!(wait.limit(u32::MAX), Duration::from_secs(90));
}
