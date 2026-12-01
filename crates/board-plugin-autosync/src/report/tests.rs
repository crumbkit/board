//! The status file, the task text and the task rewrite autosync makes of
//! each board's round.

use super::*;

fn entry(outcome: Outcome, found: usize) -> Entry {
    Entry {
        name: "team".to_owned(),
        board_id: None,
        path: None,
        time: "2026-11-23T09:00:00Z".to_owned(),
        outcome,
        code: None,
        message: String::new(),
        merged: false,
        pushed: false,
        found,
        findings: Vec::new(),
    }
}

const ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";

/// `entry` for the board whose id is `ID`.
fn identified(outcome: Outcome) -> Entry {
    Entry {
        board_id: Some(ID.to_owned()),
        path: Some("/boards/team".to_owned()),
        ..entry(outcome, 0)
    }
}

#[test]
fn a_task_body_ends_with_the_boards_id_or_else_its_path() {
    let text = body(&identified(Outcome::Unreachable));
    assert!(text.ends_with(&format!("\n\nBoard id: {ID}")), "{text}");
    let by_path = Entry {
        path: Some("/boards/team".to_owned()),
        ..entry(Outcome::Unreachable, 0)
    };
    let text = body(&by_path);
    assert!(text.ends_with("\n\nBoard path: /boards/team"), "{text}");
}

#[test]
fn a_status_entry_is_matched_by_board_id_and_else_by_path_and_never_by_name() {
    let status = Status {
        boards: vec![
            Entry {
                board_id: Some("02h8xgjwbwbkphmq0aqfj1kzy6".to_owned()),
                path: Some("/elsewhere/team".to_owned()),
                ..entry(Outcome::Synced, 0)
            },
            identified(Outcome::Findings),
        ],
    };
    let found = status.entry(&identified(Outcome::Synced)).unwrap();
    assert_eq!(found.outcome, Outcome::Findings);
    assert_eq!(
        status.entry(&entry(Outcome::Synced, 0)),
        None,
        "the name alone matches nothing"
    );
    // A board that gained an id since matches the entry of its path.
    let before = Status {
        boards: vec![Entry {
            path: Some("/boards/team".to_owned()),
            ..entry(Outcome::Findings, 0)
        }],
    };
    assert!(before.entry(&identified(Outcome::Synced)).is_some());
}

/// A status file written before boards had ids holds entries with neither
/// an id nor a path, which match a round by the board's name once, so the
/// first run after the upgrade does not notify again; an entry that names
/// a path never matches by name.
#[test]
fn an_entry_from_before_board_ids_matches_by_name_and_one_with_a_path_does_not() {
    let older = Status {
        boards: vec![entry(Outcome::Findings, 1)],
    };
    let found = older.entry(&identified(Outcome::Synced)).unwrap();
    assert_eq!(found.outcome, Outcome::Findings);
    let elsewhere = Status {
        boards: vec![Entry {
            path: Some("/elsewhere/team".to_owned()),
            ..entry(Outcome::Findings, 1)
        }],
    };
    assert_eq!(elsewhere.entry(&identified(Outcome::Synced)), None);
}

#[test]
fn a_task_body_names_the_failure_and_count_but_no_path_rule_or_commit() {
    let text = body(&entry(Outcome::Findings, 2));
    assert!(text.contains("team board"), "{text}");
    assert!(text.contains("2 findings"), "{text}");
    assert!(text.lines().count() <= 20);
}

/// The blob the task holds in the call's snapshot, and live unless a
/// test changes it.
const READ: &str = "1111111111111111111111111111111111111111";

/// A personal board holding one task, as `READ`, whose puts apply each
/// line's expect as Board does under its put lock. Another writer may
/// change the task just before the next put.
struct Holding {
    settings: board_ops::Settings,
    blob: std::cell::RefCell<String>,
    racing: std::cell::RefCell<bool>,
    landed: std::cell::RefCell<Vec<Vec<Value>>>,
    /// The task's text.
    text: std::cell::RefCell<String>,
    /// The task's title, as the open-task query reads it.
    title: std::cell::RefCell<String>,
    /// Each plugin call, by its target and input.
    called: std::cell::RefCell<Vec<(String, Value)>>,
}

const TASK: &str = "---\n$type: tasks/task/v3\ntitle: t\nstatus: open\n---\n\nOld.\n";

impl Holding {
    fn new(racing: bool) -> Self {
        Self {
            settings: board_ops::Settings {
                now: std::time::SystemTime::UNIX_EPOCH,
                day_start: None,
                utc_offset: 0,
                caller: None,
                environment: board_ops::Variables::default(),
                cache_home: None,
            },
            blob: std::cell::RefCell::new(READ.to_owned()),
            racing: std::cell::RefCell::new(racing),
            landed: std::cell::RefCell::default(),
            text: std::cell::RefCell::new(TASK.to_owned()),
            title: std::cell::RefCell::new(title("team")),
            called: std::cell::RefCell::default(),
        }
    }
}

impl Host for Holding {
    /// The open-task query, answered from the call's snapshot, which
    /// holds the task as `READ`.
    fn query(&self, sql: &str, _: Limit) -> Result<board_ops::QueryReport, board_ops::QueryError> {
        assert!(sql.starts_with("SELECT logical, blob, "), "{sql}");
        let title = self.title.borrow().clone();
        Ok(board_ops::QueryReport {
            columns: vec!["logical".into(), "blob".into(), "title".into()],
            rows: vec![vec![json!("/tasks/t.md"), json!(READ), json!(title)]],
            truncated: false,
            over_budget: false,
            memory: None,
        })
    }

    fn refs(
        &self,
        _: &[board_model::LogicalPath],
        _: board_ops::Absent,
        _: &[String],
    ) -> Result<Vec<Result<board_ops::RefsReport, board_ops::RefsError>>, board_ops::RefsError>
    {
        unreachable!("rewrite resolves no paths")
    }

    fn get_each(
        &self,
        paths: &[board_model::LogicalPath],
    ) -> Result<Vec<Result<board_ops::GetReport, board_ops::ReadError>>, board_ops::ReadError> {
        let object = board_model::ObjectId::from_hex(&self.blob.borrow())
            .map_or(board_model::Object::Directory, board_model::Object::Blob);
        Ok(vec![Ok(board_ops::GetReport {
            location: board_model::Location {
                board: board_model::Board {
                    repository: std::path::PathBuf::from("/personal"),
                    source: board_model::Source::WorkingTree,
                },
                path: "tasks/t.md".to_owned(),
                object,
                pointers: Vec::new(),
                follow: None,
            },
            display: paths[0].clone(),
            bytes: self.text.borrow().as_bytes().to_vec(),
            record: Ok(json!({})),
            id: None,
        })])
    }

    fn put(&self, lines: &[Value]) -> Result<board_ops::PutReport, board_ops::PutError> {
        if self.racing.replace(false) {
            *self.blob.borrow_mut() = "3333333333333333333333333333333333333333".to_owned();
        }
        let held = self.blob.borrow().clone();
        for line in lines {
            if line["expect"].as_str().is_some_and(|expect| expect != held) {
                return Err(board_ops::PutError::Stale {
                    path: line["path"].as_str().unwrap().parse().unwrap(),
                    found: board_model::ObjectId::from_hex(&held),
                });
            }
        }
        self.landed.borrow_mut().push(lines.to_vec());
        Ok(board_ops::PutReport {
            writes: Vec::new(),
            removed: Vec::new(),
            absent: Vec::new(),
            commit: None,
            mended: Vec::new(),
            referenced_softly: Vec::new(),
            allowed: Vec::new(),
            kept_asks: Vec::new(),
        })
    }

    fn call(
        &self,
        target: &Target,
        input: &Value,
    ) -> Result<board_plugin::CallReport, Box<board_model::Refusal>> {
        let named = match target {
            Target::Named { plugin, capability } => format!("{plugin}.{capability}"),
            Target::Capability(capability) => capability.to_string(),
        };
        (self.called.borrow_mut()).push((named, input.clone()));
        Ok(board_plugin::CallReport {
            plugin: "tasks".parse().unwrap(),
            capability: "add".parse().unwrap(),
            output: json!({}),
            warnings: Vec::new(),
        })
    }

    fn board(
        &self,
        _: &board_ops::Elsewhere,
    ) -> Result<Box<dyn Host + '_>, Box<board_model::Refusal>> {
        unreachable!("rewrite opens no other board")
    }

    fn decide(
        &self,
        _: &str,
        _: &board_model::LogicalPath,
        _: Option<&board_ops::Shown>,
    ) -> Result<board_ops::DecideReport, Box<board_model::Refusal>> {
        unreachable!("rewrite asks the owner nothing")
    }

    fn sync(&self, _: bool, _: Duration) -> Result<board_ops::Synced, board_ops::SyncError> {
        unreachable!("rewrite syncs nothing")
    }

    fn mount_update(
        &self,
        _: &board_model::LogicalPath,
        _: Duration,
    ) -> Result<board_ops::MountUpdateReport, board_ops::MountError> {
        unreachable!("rewrite updates no mount")
    }

    fn settings(&self) -> &board_ops::Settings {
        &self.settings
    }
}

#[test]
fn a_rewrite_expects_the_blob_it_read_and_keeps_the_frontmatter() {
    let host = Holding::new(false);
    assert_eq!(rewrite(&host, "/tasks/t.md", READ, "New."), None);
    let landed = host.landed.borrow();
    assert_eq!(landed[0][0]["expect"], READ, "{}", landed[0][0]);
    let text = landed[0][0]["text"].as_str().unwrap();
    assert!(text.starts_with("---\n$type: tasks/task/v3\n"), "{text}");
    assert!(text.ends_with("---\n\nNew.\n"), "{text}");
}

#[test]
fn a_rewrite_of_a_task_that_holds_an_id_keeps_the_id_in_its_frontmatter() {
    let host = Holding::new(false);
    let held = TASK.replacen("---\n", "---\n$id: \"01h8xgjwbwbkphmq0aqfj1kzy6\"\n", 1);
    *host.text.borrow_mut() = held;
    assert_eq!(rewrite(&host, "/tasks/t.md", READ, "New."), None);
    let landed = host.landed.borrow();
    let text = landed[0][0]["text"].as_str().unwrap();
    let expected = "---\n$id: \"01h8xgjwbwbkphmq0aqfj1kzy6\"\n$type: tasks/task/v3\n";
    assert!(text.starts_with(expected), "{text}");
    assert!(text.ends_with("---\n\nNew.\n"), "{text}");
}

#[test]
fn a_task_another_writer_changes_first_makes_the_rewrite_stale_and_writes_nothing() {
    let host = Holding::new(true);
    let refused = rewrite(&host, "/tasks/t.md", READ, "New.").expect("the rewrite is refused");
    assert!(refused.contains("is not what --expect says"), "{refused}");
    assert!(host.landed.borrow().is_empty(), "nothing is written");
}

#[test]
fn a_task_path_that_is_no_file_is_refused_with_a_message_and_nothing_is_written() {
    let host = Holding::new(false);
    *host.blob.borrow_mut() = String::new();
    let refused = rewrite(&host, "/tasks/t.md", READ, "New.").expect("the rewrite is refused");
    assert!(refused.contains("/tasks/t.md"), "{refused}");
    assert!(host.landed.borrow().is_empty(), "nothing is written");
}

#[test]
fn an_open_task_the_snapshot_shows_unchanged_is_rewritten_expecting_its_blob() {
    let host = Holding::new(false);
    assert_eq!(task(&host, &entry(Outcome::Findings, 2), None), None);
    let landed = host.landed.borrow();
    assert_eq!(landed[0][0]["expect"], READ, "{}", landed[0][0]);
}

#[test]
fn a_task_another_session_closed_after_the_snapshot_makes_the_rewrite_refuse() {
    let host = Holding::new(false);
    *host.blob.borrow_mut() = "4444444444444444444444444444444444444444".to_owned();
    let refused = task(&host, &entry(Outcome::Findings, 2), None).expect("the rewrite is refused");
    assert!(refused.contains("is not what --expect says"), "{refused}");
    assert!(host.landed.borrow().is_empty(), "nothing is written");
}

/// `TASK` with `line` as the last line of its body.
fn naming(line: &str) -> String {
    format!("{TASK}\n{line}\n")
}

#[test]
fn a_task_that_names_the_boards_id_is_found_whatever_its_title_and_rewritten_only_when_its_outcome_changes()
 {
    let host = Holding::new(false);
    *host.text.borrow_mut() = naming(&format!("Board id: {ID}"));
    *host.title.borrow_mut() = title("old");
    let before = identified(Outcome::Findings);
    assert_eq!(
        task(&host, &identified(Outcome::Findings), Some(&before)),
        None
    );
    assert!(host.landed.borrow().is_empty(), "an unchanged task is left");
    assert!(host.called.borrow().is_empty(), "no task is added");
    let before = identified(Outcome::Unreachable);
    assert_eq!(
        task(&host, &identified(Outcome::Findings), Some(&before)),
        None
    );
    assert_eq!(
        host.landed.borrow().len(),
        1,
        "a changed outcome rewrites it"
    );
}

#[test]
fn a_task_that_names_another_boards_id_is_left_and_a_new_task_is_added_for_this_one() {
    let host = Holding::new(false);
    *host.text.borrow_mut() = naming("Board id: 02h8xgjwbwbkphmq0aqfj1kzy6");
    assert_eq!(task(&host, &identified(Outcome::Findings), None), None);
    assert!(
        host.landed.borrow().is_empty(),
        "the other board's task is left"
    );
    let called = host.called.borrow();
    assert_eq!(called.len(), 1, "{called:?}");
    assert_eq!(called[0].0, "tasks.add");
    let text = called[0].1["text"].as_str().unwrap();
    assert!(text.ends_with(&format!("Board id: {ID}")), "{text}");
}

#[test]
fn an_older_task_found_by_its_title_is_rewritten_once_with_the_boards_id() {
    let host = Holding::new(false);
    let before = identified(Outcome::Findings);
    assert_eq!(
        task(&host, &identified(Outcome::Findings), Some(&before)),
        None
    );
    let landed = host.landed.borrow();
    let text = landed[0][0]["text"].as_str().unwrap();
    assert!(text.ends_with(&format!("Board id: {ID}\n")), "{text}");
}

#[test]
fn every_failing_outcome_is_failed_and_the_clean_ones_are_not() {
    assert!(!Outcome::Synced.failed());
    assert!(!Outcome::Checked.failed());
    assert!(!Outcome::NotSynced.failed());
    assert!(Outcome::Findings.failed());
    assert!(Outcome::ScannerMissing.failed());
}
