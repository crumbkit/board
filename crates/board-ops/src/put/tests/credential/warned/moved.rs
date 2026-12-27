//! A person who saves a task while a warned put writes its records keeps
//! what they saved: the put reads the task again directly before the
//! rename that would replace it, and leaves a task that moved as the
//! person left it. A test-only point in the put
//! ([`crate::put::seam::before_task`]) saves the task after every record
//! is written and before that read, so no timing has to hit it.

use std::path::Path;

use board_scenario::Scenario;
use serde_json::json;

use super::{NOT_UPDATED, TASK, committed_task};
use crate::put::seam;

/// Records a batch writes besides its one warned line.
const VALID_LINES: usize = 300;

/// Replaces the file at `file` with `text`, as a person's editor saves it.
#[expect(
    clippy::disallowed_methods,
    reason = "a test saves a task as a person would, without Board"
)]
pub(super) fn saved(file: &Path, text: &str) {
    std::fs::write(file, text).unwrap();
}

/// The number of record files under `notes/` in `scenario`'s working tree.
pub(super) fn notes(scenario: &Scenario) -> usize {
    std::fs::read_dir(scenario.workdir().join("notes")).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .count()
    })
}

#[test]
fn a_note_saved_to_the_task_while_a_batch_writes_its_records_stays_and_the_task_is_not_filed() {
    let (scenario, committed) = committed_task();
    let noted = format!("{committed}A note saved while the batch wrote its records.\n");
    let file = scenario.workdir().join(TASK);
    let warned = json!({"path": "/notes/b", "record": {"$type": "lr/count/v1", "n": "y"}});
    let valid = (0..VALID_LINES).map(
        |at| json!({"path": format!("/notes/v{at}"), "record": {"$type": "lr/count/v1", "n": at}}),
    );
    let lines = std::iter::once(warned)
        .chain(valid)
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let written = std::rc::Rc::new(std::cell::Cell::new(None));
    let (seen, at, text) = (
        written.clone(),
        scenario.workdir().to_path_buf(),
        noted.clone(),
    );
    let _unset = seam::before_task_runs(move |task| {
        let found = std::fs::read_dir(at.join("notes")).unwrap().count();
        seen.set(Some(found));
        saved(task, &text);
    });
    let board = crate::Board::open(scenario.workdir(), None).unwrap();
    let report = board.put_batch(&mut lines.as_bytes()).unwrap();
    // `/notes/a` from the setup, `/notes/b` and every valid line.
    assert_eq!(
        written.get(),
        Some(VALID_LINES + 2),
        "the person saved the task after every record was written"
    );
    assert_eq!(notes(&scenario), VALID_LINES + 2);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        noted,
        "the working file keeps the note"
    );
    let warning = &report.writes[0].warnings[0];
    assert_eq!(warning.task, None, "{}", warning.message);
    let said = format!("; the task /{TASK} {NOT_UPDATED}");
    assert!(warning.message.ends_with(&said), "{}", warning.message);
    assert!(
        (report.writes.iter()).all(|written| written.location.path != TASK),
        "the put reports no write of the task"
    );
    let head = scenario.head().unwrap().files;
    assert!(head.contains_key("notes/b.json"));
    assert!(head.contains_key(&format!("notes/v{}.json", VALID_LINES - 1)));
    assert_eq!(
        head.get(TASK).map(Vec::as_slice),
        Some(committed.as_bytes()),
        "the commit holds the task as it was committed"
    );
    assert_eq!(
        scenario.index()[TASK],
        scenario.blob(&committed),
        "git's index holds the task as it was committed"
    );
}

/// A person who saves a note to the task during the put's scan and takes
/// it out again before the put writes still has the task left alone: the
/// put decides after the scan, and the write does not undo that.
#[test]
fn a_task_edited_during_the_scan_is_left_even_when_the_edit_is_undone_before_the_write() {
    let (scenario, committed) = committed_task();
    let file = scenario.workdir().join(TASK);
    let save = format!(
        "echo 'A note saved during the scan.' >> '{}'",
        file.display()
    );
    let (fake, program) = super::saving_during_the_scan(&save, None);
    let undone = committed.clone();
    let _unset = seam::before_task_runs(move |task| saved(task, &undone));
    let mut board = crate::Board::open(scenario.workdir(), None).unwrap();
    board.scan_with(super::super::credentials(
        &scenario,
        program,
        std::time::Duration::from_secs(30),
    ));
    let invalid = r#"{"$type": "lr/count/v1", "n": "y"}"#;
    let report = (board.put(
        &super::path("/notes/b"),
        crate::put::Expect::Any,
        invalid.as_bytes(),
    ))
    .unwrap();
    assert!(
        fake.workdir().join("saved").exists(),
        "the person saved the task during the scan"
    );
    let warning = &report.writes[0].warnings[0];
    assert_eq!(warning.task, None, "{}", warning.message);
    let said = format!("; the task /{TASK} {NOT_UPDATED}");
    assert!(warning.message.ends_with(&said), "{}", warning.message);
    assert_eq!(
        scenario.head().unwrap().files.get(TASK).map(Vec::as_slice),
        Some(committed.as_bytes()),
        "the commit holds the task as it was committed"
    );
}
