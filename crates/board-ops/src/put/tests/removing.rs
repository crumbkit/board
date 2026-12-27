//! `board rm` and the removal lines of `put --batch`.

use board_model::{Code, Fields, ObjectId};
use board_scenario::{Item, Scenario};
use board_tree::LOCK_WAIT;

use super::{board, committing, file, path, put};
use crate::put::remove::Locked;
use crate::put::{
    Expect, MAX_LISTED, Named, PutError, PutReport, Referrer, Referrers, Removing, Unmatched,
};
use crate::tests::{open, task};

fn rm(scenario: &Scenario, at: &str, expect: Expect) -> Result<PutReport, PutError> {
    removing(scenario, at, Removing::File(expect), Unmatched::Refuse)
}

fn removing(
    scenario: &Scenario,
    at: &str,
    removing: Removing,
    unmatched: Unmatched,
) -> Result<PutReport, PutError> {
    let referrers = Referrers::Check(None);
    open(scenario).remove_waiting(&path(at), removing, unmatched, referrers, None, LOCK_WAIT)
}

fn paths(report: &PutReport) -> Vec<String> {
    (report.removed.iter())
        .map(|removed| removed.path.to_string())
        .collect()
}

fn code(result: Result<PutReport, PutError>) -> Code {
    result.unwrap_err().code()
}

fn blob(scenario: &Scenario, physical: &str) -> ObjectId {
    open(scenario)
        .repository()
        .blob_id(&file(scenario, physical).unwrap())
}

#[test]
fn a_record_and_a_file_are_removed_and_reported_and_a_missing_path_is_not_found() {
    let scenario = board();
    scenario.write("notes/n.md", Item::File("n"));
    let held = blob(&scenario, "projects/p.json");
    let report = rm(&scenario, "/projects/p", Expect::Any).unwrap();
    assert_eq!(file(&scenario, "projects/p.json"), None);
    assert_eq!(report.writes, Vec::new());
    assert_eq!(report.removed.len(), 1);
    assert_eq!(report.removed[0].path, path("/projects/p"));
    assert_eq!(report.removed[0].blob, held);
    assert_eq!(report.commit, None);
    let removed = rm(&scenario, "/notes/n.md", Expect::Any).unwrap();
    assert_eq!(file(&scenario, "notes/n.md"), None);
    // No commit held the file, and git still restores it from the blob.
    let restored = scenario.stored(removed.removed[0].blob);
    assert_eq!(restored.as_deref(), Some(&b"n"[..]));
    assert_eq!(
        code(rm(&scenario, "/projects/p", Expect::Any)),
        Code::PathNotFound
    );
}

#[test]
fn a_removal_commits_only_its_own_path_onto_head() {
    let scenario = committing();
    put(&scenario, "/tasks/a", Expect::Absent, &task("")).unwrap();
    put(&scenario, "/tasks/b", Expect::Absent, &task("")).unwrap();
    let report = rm(&scenario, "/tasks/a", Expect::Any).unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(report.commit, Some(head.id));
    assert_eq!(head.message, "board rm /tasks/a");
    assert_eq!(head.files.keys().collect::<Vec<_>>(), ["tasks/b.json"]);
    assert_eq!(file(&scenario, "notes.md").unwrap(), b"not committed");
}

#[test]
fn a_removal_given_a_message_commits_with_it_as_written_and_one_without_keeps_the_default() {
    let scenario = committing();
    put(&scenario, "/tasks/a", Expect::Absent, &task("")).unwrap();
    put(&scenario, "/tasks/b", Expect::Absent, &task("")).unwrap();
    let message = "Close the docs obligation\n\nThe docs sweep landed in #12.";
    let report = open(&scenario)
        .remove_waiting(
            &path("/tasks/a"),
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::Check(None),
            Some(message),
            LOCK_WAIT,
        )
        .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(report.commit, Some(head.id));
    assert_eq!(head.message, message);
    assert_eq!(head.files.keys().collect::<Vec<_>>(), ["tasks/b.json"]);
    rm(&scenario, "/tasks/b", Expect::Any).unwrap();
    assert_eq!(scenario.head().unwrap().message, "board rm /tasks/b");
}

#[test]
fn a_removal_whose_expect_differs_is_stale_and_its_twin_is_admitted() {
    let scenario = board();
    let held = blob(&scenario, "projects/p.json");
    let other = blob(&scenario, ".board/board.json");
    for stale in [Expect::Absent, Expect::Blob(other)] {
        match rm(&scenario, "/projects/p", stale).unwrap_err() {
            PutError::Stale { found, .. } => assert_eq!(found, Some(held)),
            other => panic!("not stale: {other}"),
        }
    }
    assert!(file(&scenario, "projects/p.json").is_some());
    assert!(rm(&scenario, "/projects/p", Expect::Blob(held)).is_ok());
}

#[test]
fn a_directory_is_refused_and_a_file_in_it_is_admitted() {
    let scenario = board();
    assert_eq!(
        code(rm(&scenario, "/projects", Expect::Any)),
        Code::RmDirectory
    );
    assert!(file(&scenario, "projects/p.json").is_some());
    assert!(rm(&scenario, "/projects/p", Expect::Any).is_ok());
}

#[test]
fn a_removal_through_a_mount_is_refused_naming_it_and_of_the_mount_is_admitted() {
    let library = Scenario::new();
    let commit = library.commit(&[("x.json", "{}")]);
    let scenario = board();
    scenario.write(
        "vendor.json",
        Item::File(&format!(
            r#"{{"$type": "board/mount/v1", "repo": "{}", "follow": "main", "commit": "{commit}"}}"#,
            library.path()
        )),
    );
    let refused = rm(&scenario, "/vendor/x", Expect::Any).unwrap_err();
    assert_eq!(refused.code(), Code::PutThroughMount);
    assert_eq!(refused.fields(), Fields::at(&path("/vendor")));
    assert!(rm(&scenario, "/vendor", Expect::Any).is_ok());
    assert_eq!(file(&scenario, "vendor.json"), None);
}

#[test]
fn a_removal_through_a_link_removes_the_target_and_of_the_link_removes_the_link() {
    let scenario = board();
    scenario.write(
        "l.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/projects"}"#),
    );
    assert!(rm(&scenario, "/l/p", Expect::Any).is_ok());
    assert_eq!(file(&scenario, "projects/p.json"), None);
    assert!(rm(&scenario, "/l", Expect::Any).is_ok());
    assert_eq!(file(&scenario, "l.json"), None);
}

fn batch(scenario: &Scenario, input: &str) -> Result<PutReport, PutError> {
    open(scenario).put_batch(&mut input.as_bytes())
}

fn removal(at: &str) -> String {
    format!(r#"{{"path": "{at}", "remove": true}}"#) + "\n"
}

/// The code of each refused line of a refused batch, by line number.
fn refused_lines(result: Result<PutReport, PutError>) -> Vec<(usize, Code)> {
    match result.unwrap_err() {
        PutError::Batch { refusals, .. } => refusals
            .iter()
            .map(|lined| (lined.line, lined.code))
            .collect(),
        other => panic!("not a batch refusal: {other}"),
    }
}

#[test]
fn a_batch_writes_and_removes_in_one_commit() {
    let scenario = committing();
    put(&scenario, "/tasks/a", Expect::Absent, &task("")).unwrap();
    let write = format!(r#"{{"path": "/tasks/b", "record": {}}}"#, task("")) + "\n";
    let report = batch(&scenario, &(write + &removal("/tasks/a"))).unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(report.commit, Some(head.id));
    assert_eq!(head.message, "board put --batch (1 lr/task/v1, 1 removals)");
    assert_eq!(head.files.keys().collect::<Vec<_>>(), ["tasks/b.json"]);
    assert_eq!(report.removed[0].path, path("/tasks/a"));
}

#[test]
fn a_removal_line_that_also_writes_or_meets_a_write_of_its_file_is_refused_and_alone_is_admitted() {
    let scenario = board();
    let both = format!(
        r#"{{"path": "/tasks/a", "remove": true, "record": {}}}"#,
        task("")
    ) + "\n";
    let write = format!(
        r#"{{"path": "/projects/p", "record": {}}}"#,
        r#"{"$type": "lr/project/v1"}"#
    ) + "\n";
    let input = both + &write + &removal("/projects/p");
    let lines = refused_lines(batch(&scenario, &input));
    assert_eq!(lines, [(1, Code::PutInvalid), (3, Code::PutInvalid)]);
    assert!(file(&scenario, "projects/p.json").is_some());
    assert!(batch(&scenario, &removal("/projects/p")).is_ok());
    assert_eq!(file(&scenario, "projects/p.json"), None);
}

#[test]
fn a_removal_line_through_a_mount_or_of_a_directory_is_refused_and_of_a_file_is_admitted() {
    let library = Scenario::new();
    let commit = library.commit(&[("x.json", "{}")]);
    let scenario = board();
    scenario.write(
        "vendor.json",
        Item::File(&format!(
            r#"{{"$type": "board/mount/v1", "repo": "{}", "follow": "main", "commit": "{commit}"}}"#,
            library.path()
        )),
    );
    let input = removal("/projects") + &removal("/vendor/x");
    assert_eq!(
        refused_lines(batch(&scenario, &input)),
        [(1, Code::RmDirectory), (2, Code::PutThroughMount)]
    );
    assert!(batch(&scenario, &removal("/projects/p")).is_ok());
}

#[test]
fn a_recursive_removal_removes_every_file_beneath_in_one_commit_and_leaves_the_rest() {
    let scenario = committing();
    for at in ["/tasks/a", "/tasks/b", "/projects/c"] {
        put(&scenario, at, Expect::Absent, &task("")).unwrap();
    }
    let report = removing(&scenario, "/tasks", Removing::Beneath, Unmatched::Refuse).unwrap();
    assert_eq!(paths(&report), ["/tasks/a", "/tasks/b"]);
    let head = scenario.head().unwrap();
    assert_eq!(report.commit, Some(head.id));
    assert_eq!(head.message, "board rm -r /tasks");
    assert_eq!(head.files.keys().collect::<Vec<_>>(), ["projects/c.json"]);
    let one = removing(
        &scenario,
        "/projects/c",
        Removing::Beneath,
        Unmatched::Refuse,
    )
    .unwrap();
    assert_eq!(paths(&one), ["/projects/c"]);
}

#[test]
fn a_recursive_removal_over_a_symlink_removes_nothing_and_beside_it_removes_all() {
    let scenario = board();
    scenario
        .write("tasks/a.json", Item::File(&task("")))
        .write("tasks/s.json", Item::Symlink("a.json"))
        .write("notes/n.md", Item::File("n"));
    let refused = removing(&scenario, "/tasks", Removing::Beneath, Unmatched::Refuse);
    assert_eq!(code(refused), Code::PutSymlink);
    assert!(file(&scenario, "tasks/a.json").is_some());
    let report = removing(&scenario, "/notes", Removing::Beneath, Unmatched::Refuse).unwrap();
    assert_eq!(paths(&report), ["/notes/n.md"]);
}

#[test]
fn an_absent_path_with_ignore_unmatch_is_reported_absent_and_without_it_is_not_found() {
    let scenario = board();
    for how in [Removing::File(Expect::Any), Removing::Beneath] {
        let report = removing(&scenario, "/tasks/zz", how, Unmatched::Ignore).unwrap();
        assert_eq!(report.absent, [path("/tasks/zz")]);
        assert_eq!(report.removed, Vec::new());
        assert_eq!(report.commit, None);
        let refused = removing(&scenario, "/tasks/zz", how, Unmatched::Refuse);
        assert_eq!(code(refused), Code::PathNotFound);
    }
}

#[test]
fn ignore_unmatch_still_refuses_a_directory_or_a_stale_expect_and_removes_a_file() {
    let scenario = board();
    let ignore = |at: &str, how| removing(&scenario, at, how, Unmatched::Ignore);
    let file_with = |expect| Removing::File(expect);
    assert_eq!(
        code(ignore("/projects", file_with(Expect::Any))),
        Code::RmDirectory
    );
    assert_eq!(
        code(ignore("/projects/p", file_with(Expect::Absent))),
        Code::PutStale
    );
    let report = ignore("/projects/p", file_with(Expect::Any)).unwrap();
    assert_eq!(paths(&report), ["/projects/p"]);
    assert_eq!(report.absent, Vec::new());
}

#[test]
fn a_batch_removal_line_with_ignore_unmatch_reports_an_absent_path_and_one_without_remove_is_invalid()
 {
    let scenario = board();
    let ignoring =
        |at: &str| format!(r#"{{"path": "{at}", "remove": true, "ignore_unmatch": true}}"#) + "\n";
    let report = batch(
        &scenario,
        &(ignoring("/tasks/zz") + &ignoring("/projects/p")),
    )
    .unwrap();
    assert_eq!(report.absent, [path("/tasks/zz")]);
    assert_eq!(paths(&report), ["/projects/p"]);
    let writing = format!(
        r#"{{"path": "/tasks/a", "record": {}, "ignore_unmatch": true}}"#,
        task("")
    ) + "\n";
    assert_eq!(
        refused_lines(batch(&scenario, &(writing + &removal("/tasks/zz")))),
        [(1, Code::PutInvalid), (2, Code::PathNotFound)]
    );
}

/// A change type whose `surfaced` list and `tasks` list hold typed
/// references, as the changes plugin's do.
const CHANGE_SCHEMA: &str = r#"{
  "type": "object",
  "properties": {
    "surfaced": {"type": "array", "items": {"type": "string", "format": "board-ref"}},
    "tasks": {"type": "array", "items": {"type": "string", "format": "board-ref"}}
  }
}"#;

fn change(fields: &str) -> String {
    format!(r#"{{"$type": "changes/change/v2"{fields}}}"#)
}

/// The board, able to hold a change of `CHANGE_SCHEMA`'s type.
fn changing() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/types/changes/change/v2.schema.json",
        Item::File(CHANGE_SCHEMA),
    );
    scenario
}

fn referenced(result: Result<PutReport, PutError>) -> Vec<Named> {
    match result.unwrap_err() {
        PutError::Referenced { named } => named,
        other => panic!("not referenced: {other}"),
    }
}

fn referrer(path: &str, at: &[&str]) -> Referrer {
    Referrer {
        path: path.to_owned(),
        at: at.iter().map(|at| (*at).to_owned()).collect(),
    }
}

#[test]
fn a_record_a_typed_reference_names_is_refused_naming_the_referrer_and_without_one_is_removed() {
    let scenario = board();
    scenario
        .write(
            "tasks/a.json",
            Item::File(&task(r#", "project": "/projects/p""#)),
        )
        .write(
            "tasks/b.json",
            Item::File(&task(r#", "project": "/projects/p", "see": "/projects/p""#)),
        );
    let refused = rm(&scenario, "/projects/p", Expect::Any);
    let error = refused.as_ref().unwrap_err();
    assert_eq!(error.code(), Code::RmReferenced);
    assert_eq!(error.fields(), Fields::at(&path("/projects/p")));
    assert_eq!(
        error.to_string(),
        "rm removed nothing: /projects/p is named by 2 records it does not remove: \
         /tasks/a at /project, /tasks/b at /project and /see"
    );
    assert_eq!(
        referenced(refused),
        [Named {
            path: path("/projects/p"),
            by: vec![
                referrer("/tasks/a", &["/project"]),
                referrer("/tasks/b", &["/project", "/see"]),
            ],
        }]
    );
    assert!(file(&scenario, "projects/p.json").is_some());
    let report = rm(&scenario, "/tasks/a", Expect::Any).unwrap();
    assert_eq!(paths(&report), ["/tasks/a"]);
    assert_eq!(report.referenced_softly, Vec::new());
}

#[test]
fn a_record_named_through_a_link_is_refused_naming_the_referrer() {
    let scenario = board();
    scenario
        .write(
            "links/l.json",
            Item::File(r#"{"$type": "board/mount/v1", "path": "/projects/p"}"#),
        )
        .write("tasks/a.json", Item::File(&task(r#", "see": "/links/l""#)));
    let named = referenced(rm(&scenario, "/projects/p", Expect::Any));
    assert_eq!(named[0].by, [referrer("/tasks/a", &["/see"])]);
    assert!(file(&scenario, "projects/p.json").is_some());
}

#[test]
fn leaving_dangling_removes_a_named_record_and_check_then_reports_the_reference_dangling() {
    let scenario = board();
    scenario.write(
        "tasks/a.json",
        Item::File(&task(r#", "project": "/projects/p""#)),
    );
    let board = open(&scenario);
    let report = board
        .remove_waiting(
            &path("/projects/p"),
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::LeaveDangling,
            None,
            LOCK_WAIT,
        )
        .unwrap();
    assert_eq!(paths(&report), ["/projects/p"]);
    assert_eq!(report.referenced_softly, Vec::new());
    assert_eq!(file(&scenario, "projects/p.json"), None);
    let checked = open(&scenario).check(None, None).unwrap();
    let task = (checked.entries.iter())
        .find(|entry| entry.path == "tasks/a.json")
        .unwrap();
    assert_eq!(task.status, board_tree::Status::Degraded(Code::RefDangling));
}

#[test]
fn a_record_only_a_markdown_link_or_a_surfaced_list_names_is_removed_with_its_referrers() {
    let scenario = changing();
    scenario
        .write("notes/n.md", Item::File("See [p](/projects/p)."))
        .write(
            "changes/c.json",
            Item::File(&change(r#", "surfaced": ["/tasks/x", "/projects/p"]"#)),
        );
    let report = rm(&scenario, "/projects/p", Expect::Any).unwrap();
    assert_eq!(paths(&report), ["/projects/p"]);
    assert_eq!(file(&scenario, "projects/p.json"), None);
    assert_eq!(
        report.referenced_softly,
        [Named {
            path: path("/projects/p"),
            by: vec![
                referrer("/changes/c", &["/surfaced/1"]),
                referrer("/notes/n.md", &["/projects/p"]),
            ],
        }]
    );
}

#[test]
fn a_change_naming_a_record_outside_its_surfaced_list_is_refused_and_inside_it_is_not() {
    let scenario = changing();
    scenario.write(
        "changes/c.json",
        Item::File(&change(r#", "tasks": ["/projects/p"]"#)),
    );
    let named = referenced(rm(&scenario, "/projects/p", Expect::Any));
    assert_eq!(named[0].by, [referrer("/changes/c", &["/tasks/0"])]);
    // The same list in a type that is not a change refuses too.
    scenario
        .write(
            "changes/c.json",
            Item::File(&change(r#", "surfaced": ["/projects/p"]"#)),
        )
        .write(
            ".board/types/lr/other/v1.schema.json",
            Item::File(CHANGE_SCHEMA),
        )
        .write(
            "others/o.json",
            Item::File(r#"{"$type": "lr/other/v1", "surfaced": ["/projects/p"]}"#),
        );
    let named = referenced(rm(&scenario, "/projects/p", Expect::Any));
    assert_eq!(named[0].by, [referrer("/others/o", &["/surfaced/0"])]);
    scenario.write("others/o.json", Item::Deleted);
    let report = rm(&scenario, "/projects/p", Expect::Any).unwrap();
    assert_eq!(
        report.referenced_softly[0].by,
        [referrer("/changes/c", &["/surfaced/0"])]
    );
}

#[test]
fn a_recursive_removal_of_records_that_name_only_each_other_and_themselves_removes_them() {
    let scenario = board();
    scenario
        .write("tasks/a.json", Item::File(&task(r#", "see": "/tasks/b""#)))
        .write("tasks/b.json", Item::File(&task(r#", "see": "/tasks/b""#)))
        .write(
            "tasks/c.json",
            Item::File(&task(r#", "project": "/projects/p""#)),
        );
    let report = removing(&scenario, "/tasks", Removing::Beneath, Unmatched::Refuse).unwrap();
    assert_eq!(paths(&report), ["/tasks/a", "/tasks/b", "/tasks/c"]);
    assert_eq!(report.referenced_softly, Vec::new());
    scenario
        .write("tasks/a.json", Item::File(&task(r#", "see": "/tasks/b""#)))
        .write("tasks/b.json", Item::File(&task("")))
        .write("other/d.json", Item::File(&task(r#", "see": "/tasks/a""#)));
    let named = referenced(removing(
        &scenario,
        "/tasks",
        Removing::Beneath,
        Unmatched::Refuse,
    ));
    assert_eq!(
        named,
        [Named {
            path: path("/tasks/a"),
            by: vec![referrer("/other/d", &["/see"])],
        }]
    );
    assert!(file(&scenario, "tasks/b.json").is_some());
}

#[test]
fn a_refusal_names_twenty_referrers_and_counts_the_rest() {
    let scenario = board();
    for n in 0..MAX_LISTED + 3 {
        let record = task(r#", "project": "/projects/p""#);
        scenario.write(&format!("tasks/t{n:02}.json"), Item::File(&record));
    }
    let error = rm(&scenario, "/projects/p", Expect::Any).unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("is named by 23 records it does not remove: /tasks/t00 at /project"),
        "{message}"
    );
    assert!(
        message.contains("/tasks/t19 at /project, and 3 more"),
        "{message}"
    );
    assert!(!message.contains("/tasks/t20"), "{message}");
}

#[test]
fn a_link_record_that_typed_references_name_through_it_is_refused_and_an_unnamed_one_is_removed() {
    let scenario = board();
    scenario
        .write(
            "links/l.json",
            Item::File(r#"{"$type": "board/mount/v1", "path": "/projects/p"}"#),
        )
        .write(
            "links/m.json",
            Item::File(r#"{"$type": "board/mount/v1", "path": "/projects"}"#),
        )
        .write(
            "links/n.json",
            Item::File(r#"{"$type": "board/mount/v1", "path": "/projects"}"#),
        )
        .write("tasks/a.json", Item::File(&task(r#", "see": "/links/l""#)))
        .write(
            "tasks/b.json",
            Item::File(&task(r#", "see": "/links/m/p""#)),
        );
    let named = referenced(rm(&scenario, "/links/l", Expect::Any));
    assert_eq!(named[0].path, path("/links/l"));
    assert_eq!(named[0].by, [referrer("/tasks/a", &["/see"])]);
    let named = referenced(rm(&scenario, "/links/m", Expect::Any));
    assert_eq!(named[0].by, [referrer("/tasks/b", &["/see"])]);
    assert!(file(&scenario, "links/l.json").is_some());
    assert!(file(&scenario, "links/m.json").is_some());
    let report = rm(&scenario, "/links/n", Expect::Any).unwrap();
    assert_eq!(paths(&report), ["/links/n"]);
    assert_eq!(report.referenced_softly, Vec::new());
}

#[test]
fn a_link_record_only_a_markdown_link_through_it_names_is_removed_with_a_warning() {
    let scenario = board();
    scenario
        .write(
            "links/m.json",
            Item::File(r#"{"$type": "board/mount/v1", "path": "/projects"}"#),
        )
        .write("notes/n.md", Item::File("See [p](/links/m/p)."));
    let report = rm(&scenario, "/links/m", Expect::Any).unwrap();
    assert_eq!(file(&scenario, "links/m.json"), None);
    assert_eq!(
        report.referenced_softly,
        [Named {
            path: path("/links/m"),
            by: vec![referrer("/notes/n.md", &["/links/m/p"])],
        }]
    );
}

#[test]
fn a_named_record_with_a_stale_expect_is_refused_as_stale_and_with_the_right_one_as_referenced() {
    let scenario = board();
    scenario.write(
        "tasks/a.json",
        Item::File(&task(r#", "project": "/projects/p""#)),
    );
    let other = blob(&scenario, ".board/board.json");
    let held = blob(&scenario, "projects/p.json");
    assert_eq!(
        code(rm(&scenario, "/projects/p", Expect::Blob(other))),
        Code::PutStale
    );
    assert_eq!(
        code(rm(&scenario, "/projects/p", Expect::Blob(held))),
        Code::RmReferenced
    );
}

#[test]
fn a_removal_under_the_lock_of_a_file_the_search_did_not_see_removes_nothing_and_of_one_it_saw_proceeds()
 {
    let scenario = board();
    scenario
        .write("tasks/a.json", Item::File(&task("")))
        .write("tasks/b.json", Item::File(&task("")));
    let board = open(&scenario);
    let tasks = path("/tasks");
    let seen: std::collections::HashSet<String> = ["tasks/a.json".to_owned()].into();
    let asked = (&tasks, Removing::Beneath, Unmatched::Refuse, None);
    match board.remove_locked(asked, Some(&seen), LOCK_WAIT).unwrap() {
        Locked::Unchecked(changed) => {
            assert_eq!(changed.code(), Code::RmChanged);
            assert_eq!(changed.fields().path, Some(path("/tasks/b")));
        }
        Locked::Removed(report) => panic!("removed {report:?}"),
    }
    assert!(file(&scenario, "tasks/a.json").is_some());
    assert!(file(&scenario, "tasks/b.json").is_some());
    let both: std::collections::HashSet<String> =
        ["tasks/a.json".to_owned(), "tasks/b.json".to_owned()].into();
    match board.remove_locked(asked, Some(&both), LOCK_WAIT).unwrap() {
        Locked::Removed(report) => assert_eq!(paths(&report), ["/tasks/a", "/tasks/b"]),
        Locked::Unchecked(changed) => panic!("unchecked: {changed}"),
    }
}

/// A board whose HEAD's tree git no longer holds: rm finds the file it
/// removes in the working tree, but its search for referrers, which reads
/// HEAD, cannot run.
#[test]
fn a_search_that_cannot_run_names_leave_dangling_in_its_hint() {
    let scenario = board();
    scenario.commit(&[("notes.md", "n")]);
    let tree = (open(&scenario).repository().head_tree()).unwrap().unwrap();
    let hex = tree.to_string();
    let loose = format!(".git/objects/{}/{}", &hex[..2], &hex[2..]);
    scenario.write(&loose, Item::Deleted);
    let error = rm(&scenario, "/projects/p", Expect::Any).unwrap_err();
    assert!(matches!(error, PutError::Refs(_)), "{error:?}");
    let hint = error.refusal().hint.unwrap();
    assert!(
        hint.ends_with(
            "or run rm again with `--leave-dangling` to remove without looking for referrers"
        ),
        "{hint}"
    );
    assert!(file(&scenario, "projects/p.json").is_some());
}

/// A board with a link record at each of `links`, `(name, target)`, under
/// `links/`, and a task at `tasks/a` whose `see` is `see`.
fn linked(links: &[(&str, &str)], see: &str) -> Scenario {
    let scenario = board();
    for (name, target) in links {
        scenario.write(
            &format!("links/{name}.json"),
            Item::File(&format!(
                r#"{{"$type": "board/mount/v1", "path": "{target}"}}"#
            )),
        );
    }
    scenario.write(
        "tasks/a.json",
        Item::File(&task(&format!(r#", "see": "{see}""#))),
    );
    scenario
}

#[test]
fn a_link_record_a_reference_reaches_through_another_link_is_refused_and_the_first_link_too() {
    let scenario = linked(&[("a", "/links/b"), ("b", "/projects/p")], "/links/a");
    for at in ["/links/b", "/links/a"] {
        let named = referenced(rm(&scenario, at, Expect::Any));
        assert_eq!(named[0].path, path(at));
        assert_eq!(named[0].by, [referrer("/tasks/a", &["/see"])]);
    }
    assert!(file(&scenario, "links/a.json").is_some());
    assert!(file(&scenario, "links/b.json").is_some());
}

#[test]
fn a_folder_link_a_reference_reaches_through_a_link_into_it_is_refused_and_an_unreached_one_is_removed()
 {
    let scenario = linked(
        &[("a", "/links/m"), ("m", "/projects"), ("n", "/projects")],
        "/links/a/p",
    );
    let named = referenced(rm(&scenario, "/links/m", Expect::Any));
    assert_eq!(named[0].by, [referrer("/tasks/a", &["/see"])]);
    assert!(file(&scenario, "links/m.json").is_some());
    let report = rm(&scenario, "/links/n", Expect::Any).unwrap();
    assert_eq!(paths(&report), ["/links/n"]);
}

#[test]
fn a_link_record_that_a_reference_already_dangling_names_is_removed_and_one_that_resolves_is_refused()
 {
    let scenario = linked(&[("m", "/projects")], "/links/m/zzz");
    let report = rm(&scenario, "/links/m", Expect::Any).unwrap();
    assert_eq!(paths(&report), ["/links/m"]);
    assert_eq!(report.referenced_softly, Vec::new());
    let scenario = linked(&[("m", "/projects")], "/links/m/p");
    assert_eq!(
        code(rm(&scenario, "/links/m", Expect::Any)),
        Code::RmReferenced
    );
}

#[test]
fn a_file_added_beneath_before_every_lock_refuses_after_three_searches_and_one_added_once_is_removed()
 {
    let scenario = board();
    scenario.write("tasks/a.json", Item::File(&task("")));
    let board = open(&scenario);
    let tasks = path("/tasks");
    let asked = (&tasks, Removing::Beneath, Unmatched::Refuse, None);
    let mut searches = 0;
    let mut every = |_: usize| {
        searches += 1;
        scenario.write(&format!("tasks/n{searches}.json"), Item::File(&task("")));
    };
    let refused = board
        .remove_searching(asked, Referrers::Check(None), LOCK_WAIT, &mut every)
        .unwrap_err();
    assert_eq!(searches, 3);
    assert_eq!(refused.code(), Code::RmChanged);
    assert_eq!(refused.fields().path, Some(path("/tasks/n3")));
    assert_eq!(
        refused.to_string(),
        "rm removed nothing: files under /tasks changed while rm searched for their referrers, \
         3 times, and the last search did not see /tasks/n3"
    );
    let hint = refused.refusal().hint.unwrap();
    assert!(hint.contains("run rm again"), "{hint}");
    assert!(hint.contains("--leave-dangling"), "{hint}");
    assert!(!hint.contains("--expect"), "{hint}");
    assert!(file(&scenario, "tasks/a.json").is_some());
    let mut tries = Vec::new();
    let mut once = |tried: usize| {
        tries.push(tried);
        if tried == 0 {
            scenario.write("tasks/o.json", Item::File(&task("")));
        }
    };
    let report = board
        .remove_searching(asked, Referrers::Check(None), LOCK_WAIT, &mut once)
        .unwrap();
    assert_eq!(tries, [0, 1]);
    assert_eq!(
        paths(&report),
        [
            "/tasks/a",
            "/tasks/n1",
            "/tasks/n2",
            "/tasks/n3",
            "/tasks/o"
        ]
    );
}
