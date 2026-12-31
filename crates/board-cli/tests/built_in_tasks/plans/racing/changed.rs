//! A question that another writer changes after a withdrawal, a sweep or a
//! merging ask read it is refused, and the change is kept; its unchanged
//! twin is written. Each folder and call has a test of its own, so each
//! stays well under the slow lane's one-minute limit for a test.

use super::*;

/// Each folder of [`FOLDERS`], by its index, and each call of [`writers`]
/// that a test runs.
const PARTS: [(usize, &str); 6] = [
    (0, "plans.withdraw"),
    (0, "plans.sweep"),
    (0, "plans.ask"),
    (1, "plans.withdraw"),
    (1, "plans.sweep"),
    (1, "plans.ask"),
];

/// Every folder and every call that writes a question without answering it
/// has exactly one test, so a new folder or call is not left out silently.
#[test]
fn every_folder_and_call_that_writes_a_question_has_one_changed_question_test() {
    let mut all = Vec::new();
    for (at, folder) in FOLDERS.iter().enumerate() {
        let q = format!("{folder}/questions/q");
        all.extend(writers(&q).map(|(target, _)| (at, target)));
    }
    assert_eq!(PARTS.to_vec(), all);
}

/// In the folder `FOLDERS[at]`, `target` refuses a question that changes
/// between its read and its put and keeps the change, and writes the
/// question's unchanged twin: `plans.ask` merges the asker into it, and
/// the others withdraw it.
fn a_changed_question_is_refused_and_its_twin_is_written(at: usize, target: &str) {
    let q = format!("{}/questions/q", FOLDERS[at]);
    let (_, flags) = (writers(&q).into_iter())
        .find(|(writer, _)| *writer == target)
        .unwrap_or_else(|| panic!("no call {target} writes a question"));
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    for changed in [true, false] {
        let board = holding(&[(&q, ended(&json!({"refs": ["/projects/a.md"]})))]);
        let edited = ended(&json!({"refs": ["/projects/a.md"], "note": "Changed."}));
        let between = changed.then(|| putting(&board, &q, edited.clone()));
        let output = raced(&board, target, &flags, between);
        let record = stored(&board, &q).unwrap();
        if changed {
            assert_run_again(&output);
            assert_eq!(record, edited, "{target} keeps the change");
        } else if target == "plans.ask" {
            assert_eq!(output["data"]["output"]["outcome"], "merged", "{output}");
            assert_eq!(record["also_by"], json!([{"session": "local_bb"}]));
            assert_eq!(record["refs"], json!(["/projects/a.md", "/projects/b.md"]));
        } else {
            assert_eq!(record["status"], "withdrawn", "{target}: {output}");
        }
    }
}

#[test]
fn a_board_question_that_changes_before_a_withdrawal_is_refused_and_its_unchanged_twin_is_withdrawn()
 {
    let (at, target) = PARTS[0];
    a_changed_question_is_refused_and_its_twin_is_written(at, target);
}

#[test]
fn a_board_question_that_changes_before_a_sweep_is_refused_and_its_unchanged_twin_is_swept() {
    let (at, target) = PARTS[1];
    a_changed_question_is_refused_and_its_twin_is_written(at, target);
}

#[test]
fn a_board_question_that_changes_before_a_merge_is_refused_and_its_unchanged_twin_is_merged() {
    let (at, target) = PARTS[2];
    a_changed_question_is_refused_and_its_twin_is_written(at, target);
}

#[test]
fn a_project_question_that_changes_before_a_withdrawal_is_refused_and_its_unchanged_twin_is_withdrawn()
 {
    let (at, target) = PARTS[3];
    a_changed_question_is_refused_and_its_twin_is_written(at, target);
}

#[test]
fn a_project_question_that_changes_before_a_sweep_is_refused_and_its_unchanged_twin_is_swept() {
    let (at, target) = PARTS[4];
    a_changed_question_is_refused_and_its_twin_is_written(at, target);
}

#[test]
fn a_project_question_that_changes_before_a_merge_is_refused_and_its_unchanged_twin_is_merged() {
    let (at, target) = PARTS[5];
    a_changed_question_is_refused_and_its_twin_is_written(at, target);
}
