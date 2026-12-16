//! A warned put on a checkout that converts line endings extends its task
//! as HEAD holds it: the commit keeps HEAD's line endings and adds one line,
//! and git has nothing to commit after it.

use super::super::{path, scanned};
use super::{TASK, converting, git};
use crate::put::Expect;

#[test]
fn a_warned_put_on_a_checkout_that_converts_line_endings_commits_its_task_with_heads_line_endings_and_one_new_line()
 {
    for setup in ["core.autocrlf", "eol=crlf in .gitattributes"] {
        let (scenario, held) = converting(setup);
        let invalid = r#"{"$type": "lr/count/v1", "n": "y"}"#;
        let report = (scanned(&scenario).put(&path("/notes/b"), Expect::Any, invalid.as_bytes()))
            .unwrap_or_else(|error| panic!("{setup}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert_eq!(
            warning.task.as_deref(),
            Some(&*format!("/{TASK}")),
            "{setup}: {}",
            warning.message
        );
        let committed = String::from_utf8(scenario.head().unwrap().files[TASK].clone()).unwrap();
        assert!(
            !committed.contains('\r'),
            "{setup}: the commit keeps HEAD's LF line endings: {committed:?}"
        );
        let added = (committed.strip_prefix(&held))
            .unwrap_or_else(|| panic!("{setup}: the commit keeps HEAD's text: {committed:?}"));
        assert!(
            added.starts_with("- `/notes/b`: ")
                && added.ends_with('\n')
                && added.lines().count() == 1,
            "{setup}: the commit adds one entry line: {added:?}"
        );
        assert_eq!(
            git(
                &scenario,
                &["diff", "--numstat", "HEAD~1", "HEAD", "--", TASK]
            ),
            format!("1\t0\t{TASK}\n"),
            "{setup}: the commit's diff of the task is the one new line"
        );
        // The fixture commits `.board/` without git's index, so the status
        // is read for the files the puts wrote.
        assert_eq!(
            git(
                &scenario,
                &["status", "--porcelain", "--", "tasks", "notes"]
            ),
            "",
            "{setup}: git has nothing to commit after the put"
        );
    }
}
