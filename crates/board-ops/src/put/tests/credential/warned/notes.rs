//! A file at the path of the task a warned put would file that is not a
//! task, such as a person's own notes, is left as it is, and the warning
//! names no task.

use board_scenario::{Item, Scenario};

use super::super::{CONFIG, path};
use super::{COUNTED, TASK, TASK_V3};
use crate::put::Expect;

/// A type that takes any frontmatter, so a put could write a note of it
/// with no warning.
const MEMO: &str = r#"{"type": "object"}"#;

#[test]
fn a_record_of_another_type_at_the_tasks_path_is_left_as_it_is_and_the_warning_names_no_task() {
    let scenario = Scenario::new();
    let memo = "---\n$type: \"lr/memo/v1\"\ntitle: \"Mine\"\n---\nA person's own notes.\n";
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", COUNTED),
        (".board/types/lr/memo/v1.schema.json", MEMO),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        (TASK, memo),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let invalid = r#"{"$type": "lr/count/v1", "n": "y"}"#;
    let report =
        (crate::tests::open(&scenario).put(&path("/notes/b"), Expect::Any, invalid.as_bytes()))
            .unwrap();
    let warning = &report.writes[0].warnings[0];
    assert_eq!(warning.task, None, "{}", warning.message);
    assert_eq!(report.writes.len(), 1, "the put wrote no task");
    assert_eq!(
        std::fs::read_to_string(scenario.workdir().join(TASK)).unwrap(),
        memo
    );
}
