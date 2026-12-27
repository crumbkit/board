//! A put through one mount of a board writes in the mounted repository,
//! then moves the mount's pin to the commit it made.

use std::time::Duration;

use board_model::{Code, Fields, ObjectId, Source};
use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use board_tree::LOCK_WAIT;

use super::{board, canonical, file, path, put, put_strict};
use crate::Board;
use crate::put::{Expect, PutError, PutReport};

use crate::tests::manifests::{BUILT_IN_P, BUILT_IN_Q, without_run};
use crate::tests::{PROJECT_SCHEMA, TASK_SCHEMA, open, task};

/// A board in a repository of its own, committed and tracked, with an
/// identity, that commits its puts, and the commit HEAD names.
pub(super) fn library() -> (Scenario, ObjectId) {
    let library = Scenario::new();
    let files = [
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        (".board/types/lr/task/v1.schema.json", TASK_SCHEMA),
        (".board/types/lr/project/v1.schema.json", PROJECT_SCHEMA),
        ("projects/p.json", r#"{"$type": "lr/project/v1"}"#),
    ];
    for (at, text) in files {
        library.write(at, Item::File(text));
    }
    let commit = library.commit(&files);
    library.track(commit).identified();
    (library, commit)
}

/// Commits `files` in `library` onto HEAD, in its working tree and index.
pub(super) fn commit_in(library: &Scenario, files: &[(&str, &str)]) -> ObjectId {
    let mut all: Vec<(String, String)> = library
        .head()
        .unwrap()
        .files
        .into_iter()
        .map(|(at, bytes)| (at, String::from_utf8(bytes).unwrap()))
        .collect();
    for (at, text) in files {
        all.retain(|(held, _)| held != at);
        all.push(((*at).to_owned(), (*text).to_owned()));
        library.write(at, Item::File(text));
    }
    let borrowed: Vec<(&str, &str)> = all.iter().map(|(a, t)| (a.as_str(), t.as_str())).collect();
    let commit = library.commit(&borrowed);
    library.track(commit);
    commit
}

/// The test board, mounting `library` at `/vendor` pinned to `commit`.
pub(super) fn mounting(library: &Scenario, commit: ObjectId) -> Scenario {
    let scenario = board();
    pin(&scenario, library, commit);
    scenario
}

fn pin(scenario: &Scenario, library: &Scenario, commit: ObjectId) {
    scenario.write(
        "vendor.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
}

/// The commit the mount at `/vendor` is pinned to.
fn pinned(scenario: &Scenario) -> String {
    let pointer: serde_json::Value =
        serde_json::from_slice(&file(scenario, "vendor.json").unwrap()).unwrap();
    pointer["commit"].as_str().unwrap().to_owned()
}

/// Asserts that git would find nothing to commit in `library`: its index
/// holds exactly HEAD's files, and each working-tree file holds HEAD's bytes.
fn assert_clean(library: &Scenario) {
    let head = library.head().unwrap();
    let index = library.index();
    assert_eq!(
        index.keys().collect::<Vec<_>>(),
        head.files.keys().collect::<Vec<_>>()
    );
    for (at, bytes) in &head.files {
        assert_eq!(index[at], library.blob(std::str::from_utf8(bytes).unwrap()));
        assert_eq!(
            &std::fs::read(library.workdir().join(at)).unwrap(),
            bytes,
            "{at}"
        );
    }
}

#[test]
fn a_put_through_a_mount_of_a_board_commits_there_and_moves_the_pin_and_one_into_a_plain_repository_is_refused()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let record = task(r#", "project": "/projects/p""#);
    let report = put(&scenario, "/vendor/tasks/a", Expect::Absent, &record).unwrap();
    let head = library.head().unwrap();
    assert_eq!(head.message, "board put /tasks/a");
    assert_eq!(head.parents, [commit]);
    assert_eq!(head.files["tasks/a.json"], canonical(&record));
    assert_eq!(pinned(&scenario), head.id.to_string());
    let written = &report.writes[0];
    assert_eq!(written.display, path("/vendor/tasks/a"));
    assert_eq!(written.location.board.source, Source::Commit(head.id));
    assert_eq!(written.location.path, "tasks/a.json");
    assert_eq!((written.previous, &written.degraded), (None, &None));
    assert_eq!(report.commit, None);
    assert_clean(&library);
    assert!(!open(&scenario).check(None, None).unwrap().degraded());

    library.write(".board/board.json", Item::Deleted);
    let refused = open(&scenario)
        .put(&path("/vendor/tasks/b"), Expect::Any, task("").as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutThroughMount);
    assert_eq!(refused.fields(), Fields::at(&path("/vendor")));
    assert_eq!(
        refused.to_string(),
        "/vendor/tasks/b cannot be written: it is in the board mounted at /vendor, \
         whose repository has no working tree with a .board/board.json"
    );
    assert_eq!(library.head().unwrap().id, head.id);
}

#[test]
fn a_root_that_commits_its_puts_commits_the_moved_pin() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1"}"#),
        )
        .identified();
    let report = put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).unwrap();
    let root = scenario.head().unwrap();
    assert_eq!(report.commit, Some(root.id));
    assert_eq!(root.message, "board put /vendor/tasks/a");
    assert_eq!(root.files.keys().collect::<Vec<_>>(), ["vendor.json"]);
    assert_eq!(pinned(&scenario), library.head().unwrap().id.to_string());
}

#[test]
fn a_mounted_board_that_does_not_commit_its_puts_is_refused_and_one_that_does_is_admitted() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    library.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let refused = open(&scenario)
        .put(&path("/vendor/tasks/a"), Expect::Any, task("").as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutThroughMount);
    assert!(
        refused
            .to_string()
            .ends_with("whose board sets commit_on_put to false")
    );
    assert!(!library.workdir().join("tasks/a.json").exists());
    library.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1"}"#),
    );
    assert!(put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).is_ok());
}

#[test]
fn a_mounted_head_off_the_local_branch_the_mount_follows_is_refused_and_one_on_it_is_admitted() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let follow = |follow: &str| {
        scenario.write(
            "vendor.json",
            Item::File(&mount_of(&library.path(), commit).replace(r#""main""#, follow)),
        );
    };
    library
        .write(".git/refs/heads/other", Item::File(&format!("{commit}\n")))
        .write(
            ".git/refs/remotes/origin/main",
            Item::File(&format!("{commit}\n")),
        );
    let cases: [(&str, &str, Code, &str); 4] = [
        (
            r#""main""#,
            &format!("{commit}\n"),
            Code::PutThroughMount,
            "whose HEAD is detached, not on refs/heads/main",
        ),
        (
            r#""main""#,
            "ref: refs/heads/other\n",
            Code::PutThroughMount,
            "whose HEAD is on refs/heads/other, not on refs/heads/main",
        ),
        (
            r#""origin/main""#,
            "ref: refs/heads/main\n",
            Code::PutThroughMount,
            "whose follow origin/main is not a local branch",
        ),
        (
            r#""gone""#,
            "ref: refs/heads/main\n",
            Code::MountFollowMissing,
            "the mount at /vendor cannot be updated: board::mount::follow_missing",
        ),
    ];
    for (followed, head, code, why) in cases {
        follow(followed);
        library.write(".git/HEAD", Item::File(head));
        let refused = open(&scenario)
            .put(&path("/vendor/tasks/a"), Expect::Any, task("").as_bytes())
            .unwrap_err();
        assert_eq!(refused.code(), code, "{why}");
        assert!(refused.to_string().ends_with(why), "{refused}");
        assert_eq!(refused.fields(), Fields::at(&path("/vendor")));
    }
    follow(r#""main""#);
    assert!(put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).is_ok());
}

#[test]
fn a_mounted_head_that_does_not_descend_from_the_pin_is_refused_and_one_that_does_is_admitted() {
    let (library, first) = library();
    let second = commit_in(&library, &[("notes/n.json", "{}")]);
    let scenario = mounting(&library, second);
    library.write(".git/refs/heads/main", Item::File(&format!("{first}\n")));
    let refused = open(&scenario)
        .put(&path("/vendor/tasks/a"), Expect::Any, task("").as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::MountNotAncestor);
    assert_eq!(refused.fields(), Fields::at(&path("/vendor")));
    assert!(
        refused.to_string().ends_with(&format!(
            "whose HEAD {first} does not descend from the mount's commit {second}"
        )),
        "{refused}"
    );
    // HEAD is behind the pin; a HEAD ahead of it is admitted.
    library.write(".git/refs/heads/main", Item::File(&format!("{second}\n")));
    pin(&scenario, &library, first);
    put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).unwrap();
    assert_eq!(library.head().unwrap().parents, [second]);
}

#[test]
fn a_record_whose_schema_only_the_mounted_board_holds_is_admitted_and_one_neither_holds_is_refused_strictly()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let note = r#"{"$type": "lr/note/v1"}"#;
    assert_eq!(
        put_strict(&scenario, "/vendor/notes/n", Expect::Any, note).unwrap_err(),
        Code::RecordUnknownType
    );
    library.write(
        ".board/types/lr/note/v1.schema.json",
        Item::File(r#"{"type": "object"}"#),
    );
    assert_eq!(
        put_strict(&scenario, "/notes/n", Expect::Any, note).unwrap_err(),
        Code::RecordUnknownType
    );
    put(&scenario, "/vendor/notes/n", Expect::Any, note).unwrap();
    assert_eq!(
        library.head().unwrap().files["notes/n.json"],
        canonical(note)
    );
}

#[test]
fn a_record_changed_in_the_mounted_repository_since_the_pin_is_refused_and_an_unchanged_one_is_admitted()
 {
    let (library, commit) = library();
    let first = commit_in(&library, &[("tasks/a.json", &task(""))]);
    let scenario = mounting(&library, first);
    let changed = task(r#", "see": "/x""#);
    // Changed in the working tree.
    library.write("tasks/a.json", Item::File(&changed));
    let refused = open(&scenario)
        .put(&path("/vendor/tasks/a"), Expect::Any, task("").as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::MountStale);
    assert_eq!(refused.fields(), Fields::at(&path("/vendor")));
    // Changed at HEAD.
    let second = commit_in(&library, &[("tasks/a.json", &changed)]);
    assert_eq!(
        put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).unwrap_err(),
        Code::MountStale
    );
    // A file beside it that changed does not matter.
    pin(&scenario, &library, second);
    commit_in(&library, &[("tasks/b.json", &task(""))]);
    put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).unwrap();
    assert_ne!(commit, second);
}

#[test]
fn an_expect_is_compared_with_the_pinned_blob_that_get_shows() {
    let (library, _) = library();
    let first = commit_in(&library, &[("tasks/a.json", &task(""))]);
    let scenario = mounting(&library, first);
    let blob = library.blob(&task(""));
    assert_eq!(
        open(&scenario).get(&path("/vendor/tasks/a")).unwrap().bytes,
        task("").as_bytes()
    );
    let other = ObjectId::Sha1([7; 20]);
    let refused = open(&scenario)
        .put(
            &path("/vendor/tasks/a"),
            Expect::Blob(other),
            task("").as_bytes(),
        )
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutStale);
    assert_eq!(refused.fields().blob, Some(blob));
    assert_eq!(refused.fields().path, Some(path("/vendor/tasks/a")));
    assert_eq!(
        put(&scenario, "/vendor/tasks/a", Expect::Absent, &task("")).unwrap_err(),
        Code::PutStale
    );
    let report = put(
        &scenario,
        "/vendor/tasks/a",
        Expect::Blob(blob),
        &task(r#", "see": "/x""#),
    )
    .unwrap();
    assert_eq!(report.writes[0].previous, Some(blob));
}

#[test]
fn a_write_through_two_mounts_is_refused_and_one_through_a_link_to_one_mount_is_admitted() {
    let (inner, inner_commit) = library();
    let (library, _) = library();
    let commit = commit_in(
        &library,
        &[("inner.json", &mount_of(&inner.path(), inner_commit))],
    );
    let scenario = mounting(&library, commit);
    let refused = open(&scenario)
        .put(
            &path("/vendor/inner/tasks/a"),
            Expect::Any,
            task("").as_bytes(),
        )
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutThroughMount);
    assert!(
        refused
            .to_string()
            .ends_with("and a put writes through one mount at most"),
        "{refused}"
    );
    assert_eq!(inner.head().unwrap().id, inner_commit);
    scenario.write(
        "v.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/vendor/projects"}"#),
    );
    let project = r#"{"$type": "lr/project/v1"}"#;
    let report = put(&scenario, "/v/q", Expect::Any, project).unwrap();
    assert_eq!(report.writes[0].display, path("/vendor/projects/q"));
    assert!(
        library
            .head()
            .unwrap()
            .files
            .contains_key("projects/q.json")
    );
}

/// A batch line at `path` holding `field`, which is `record` or `text`.
fn batch_line(path: &str, field: &str, value: &str) -> String {
    format!(r#"{{"path": "{path}", "{field}": {value}}}"#) + "\n"
}

/// A batch through `/vendor`: a schema, a record of its type that refers to
/// a file, and the file.
fn shared() -> String {
    batch_line(
        "/vendor/notes/a",
        "record",
        r#"{"$type": "lr/note/v1", "see": "/notes/a.md"}"#,
    ) + &batch_line("/vendor/notes/a.md", "text", "\"# A\\n\"")
        + &batch_line(
            "/vendor/.board/types/lr/note/v1.schema",
            "record",
            r#"{"type": "object"}"#,
        )
}

fn put_batch(scenario: &Scenario, input: &str) -> Result<PutReport, PutError> {
    open(scenario).put_batch(&mut input.as_bytes())
}

/// A strict batch, which refuses a line Board would otherwise write with a
/// warning.
fn put_batch_strictly(scenario: &Scenario, input: &str) -> Result<PutReport, PutError> {
    let mut board = open(scenario);
    board.put_strictly();
    board.put_batch(&mut input.as_bytes())
}

#[test]
fn a_batch_of_a_schema_records_and_files_through_a_mount_commits_once_there_and_moves_the_pin() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let report = put_batch(&scenario, &shared()).unwrap();
    let head = library.head().unwrap();
    assert_eq!(
        head.message,
        "board put --batch (1 lr/note/v1, 1 other records, 1 files)"
    );
    assert_eq!(head.parents, [commit]);
    assert_eq!(
        head.files[".board/types/lr/note/v1.schema.json"],
        canonical(r#"{"type": "object"}"#)
    );
    assert_eq!(head.files["notes/a.md"], b"# A\n");
    assert!(head.files.contains_key("notes/a.json"));
    assert_eq!(pinned(&scenario), head.id.to_string());
    let displays: Vec<String> = report
        .writes
        .iter()
        .map(|w| w.display.to_string())
        .collect();
    assert_eq!(
        displays,
        [
            "/vendor/notes/a",
            "/vendor/notes/a.md",
            "/vendor/.board/types/lr/note/v1.schema"
        ]
    );
    assert!(
        report
            .writes
            .iter()
            .all(|w| w.location.board.source == Source::Commit(head.id))
    );
    assert_eq!(report.commit, None);
    assert_clean(&library);
    assert!(!open(&scenario).check(None, None).unwrap().degraded());
    // Again, with everything in place, nothing is written and the pin stays.
    put_batch(&scenario, &shared()).unwrap();
    assert_eq!(library.head().unwrap().id, head.id);
    assert_eq!(pinned(&scenario), head.id.to_string());
}

#[test]
fn a_batch_of_one_record_through_a_mount_names_its_path_in_each_board_s_commit() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1"}"#),
        )
        .identified();
    put_batch(
        &scenario,
        &batch_line("/vendor/tasks/a", "record", &task("")),
    )
    .unwrap();
    assert_eq!(
        library.head().unwrap().message,
        "board put --batch /tasks/a"
    );
    assert_eq!(
        scenario.head().unwrap().message,
        "board put --batch /vendor/tasks/a"
    );
    let two = batch_line("/vendor/tasks/b", "record", &task(""))
        + &batch_line("/vendor/tasks/c", "record", &task(""));
    put_batch(&scenario, &two).unwrap();
    for board in [&library, &scenario] {
        assert_eq!(
            board.head().unwrap().message,
            "board put --batch (2 lr/task/v1)"
        );
    }
}

#[test]
fn after_a_kill_left_a_batch_uncommitted_in_the_mounted_board_the_same_batch_commits_its_schema_too()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let schema = canonical(r#"{"type": "object"}"#);
    let note = canonical(r#"{"$type": "lr/note/v1", "see": "/notes/a.md"}"#);
    // The kill came after the files were written and before the commit.
    let written: [(&str, &[u8]); 3] = [
        (".board/types/lr/note/v1.schema.json", &schema),
        ("notes/a.json", &note),
        ("notes/a.md", b"# A\n"),
    ];
    for (at, bytes) in written {
        library.write(at, Item::File(std::str::from_utf8(bytes).unwrap()));
    }
    put_batch(&scenario, &shared()).unwrap();
    let head = library.head().unwrap();
    assert_eq!(head.parents, [commit]);
    assert_eq!(head.files[".board/types/lr/note/v1.schema.json"], schema);
    assert_eq!(head.files["notes/a.json"], note);
    assert_eq!(pinned(&scenario), head.id.to_string());
    assert_clean(&library);
}

#[test]
fn a_batch_through_a_mount_off_its_branch_or_not_committing_is_refused_writing_nothing_and_its_twin_is_admitted()
 {
    let (library, first) = library();
    let project = r#"{"$type": "lr/project/v1"}"#;
    let commit = commit_in(&library, &[("projects/q.json", project)]);
    let scenario = mounting(&library, commit);
    let at_commit = format!("{commit}\n");
    library
        .write(".git/refs/heads/other", Item::File(&at_commit))
        .write(".git/refs/remotes/origin/main", Item::File(&at_commit));
    let mount = mount_of(&library.path(), commit);
    let cases = [
        (
            &library,
            ".git/HEAD",
            "ref: refs/heads/other\n".to_owned(),
            "ref: refs/heads/main\n".to_owned(),
            Code::PutThroughMount,
            "whose HEAD is on refs/heads/other, not on refs/heads/main".to_owned(),
        ),
        (
            &library,
            ".board/board.json",
            r#"{"$type": "board/config/v1", "commit_on_put": false}"#.to_owned(),
            r#"{"$type": "board/config/v1"}"#.to_owned(),
            Code::PutThroughMount,
            "whose board sets commit_on_put to false".to_owned(),
        ),
        (
            &scenario,
            "vendor.json",
            mount.replace(r#""main""#, r#""origin/main""#),
            mount.clone(),
            Code::PutThroughMount,
            "whose follow origin/main is not a local branch".to_owned(),
        ),
        (
            &library,
            ".git/refs/heads/main",
            format!("{first}\n"),
            at_commit.clone(),
            Code::MountNotAncestor,
            format!("whose HEAD {first} does not descend from the mount's commit {commit}"),
        ),
    ];
    for (board, at, text, twin, code, why) in cases {
        board.write(at, Item::File(&text));
        let head = library.head().unwrap().id;
        let refused = put_batch(&scenario, &shared()).unwrap_err();
        assert_eq!(refused.code(), code, "{why}");
        assert_eq!(refused.fields(), Fields::at(&path("/vendor")));
        assert!(refused.to_string().ends_with(&why), "{refused}");
        assert_eq!(library.head().unwrap().id, head);
        assert!(!library.workdir().join("notes").exists());
        assert_eq!(pinned(&scenario), commit.to_string());
        board.write(at, Item::File(&twin));
    }
    put_batch(&scenario, &shared()).unwrap();
    assert_eq!(library.head().unwrap().parents, [commit]);
}

#[test]
fn a_strict_batch_the_mounted_board_refuses_names_the_callers_paths_and_leaves_both_boards_and_its_twin_is_admitted()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let unknown = batch_line("/vendor/tasks/x", "record", r#"{"$type": "lr/missing/v1"}"#);
    let expect =
        r#"{"path": "/vendor/.board/types/lr/other/v1.schema", "expect": "none", "record": {}}"#;
    let input = shared() + &unknown + expect + "\n";
    let PutError::Batch { refusals, .. } = put_batch_strictly(&scenario, &input).unwrap_err()
    else {
        panic!("not a batch refusal");
    };
    let lines: Vec<_> = refusals.iter().map(|r| (r.line, r.code)).collect();
    assert_eq!(lines, [(4, Code::RecordUnknownType), (5, Code::PutInvalid)]);
    assert_eq!(refusals[0].fields.path, Some(path("/vendor/tasks/x")));
    assert!(
        refusals[1]
            .message
            .starts_with("/vendor/.board/types/lr/other/v1.schema is a schema"),
        "{}",
        refusals[1].message
    );
    assert_eq!(library.head().unwrap().id, commit);
    assert_clean(&library);
    assert!(!library.workdir().join("notes").exists());
    assert_eq!(pinned(&scenario), commit.to_string());
    assert!(scenario.head().is_none());
    put_batch(&scenario, &shared()).unwrap();
    assert_eq!(library.head().unwrap().parents, [commit]);
}

/// A batch line that writes the task schema `library()` holds.
fn task_schema_line() -> String {
    let schema: serde_json::Value = serde_json::from_str(TASK_SCHEMA).unwrap();
    batch_line(
        "/vendor/.board/types/lr/task/v1.schema",
        "record",
        &schema.to_string(),
    )
}

/// The refusals of a batch, as (line, code, path field, message).
fn refusals(result: Result<PutReport, PutError>) -> Vec<(usize, Code, Option<String>, String)> {
    let PutError::Batch { refusals, .. } = result.unwrap_err() else {
        panic!("not a batch refusal");
    };
    let refusals = refusals.into_iter();
    refusals
        .map(|r| {
            (
                r.line,
                r.code,
                r.fields.path.map(|p| p.to_string()),
                r.message,
            )
        })
        .collect()
}

#[test]
fn two_batch_lines_through_a_mount_writing_one_file_name_the_callers_paths_and_two_files_are_admitted()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let a = batch_line("/vendor/tasks/a", "record", &task(""));
    let upper = batch_line("/vendor/tasks/A", "record", &task(""));
    let b = batch_line("/vendor/tasks/b", "record", &task(""));
    for (second, code, shown, message) in [
        (
            &a,
            Code::PutInvalid,
            "/vendor/tasks/a",
            "it writes /vendor/tasks/a, the same file as line 1's /vendor/tasks/a",
        ),
        (
            &upper,
            Code::PathCaseCollision,
            "/vendor/tasks/A",
            "it writes /vendor/tasks/A, differing only in case from line 1's /vendor/tasks/a",
        ),
    ] {
        assert_eq!(
            refusals(put_batch(&scenario, &(a.clone() + second))),
            [(2, code, Some(shown.to_owned()), message.to_owned())]
        );
        assert_eq!(library.head().unwrap().id, commit);
    }
    put_batch(&scenario, &(a + &b)).unwrap();
    assert_eq!(library.head().unwrap().parents, [commit]);
}

#[test]
fn a_batch_line_or_put_that_differs_in_case_from_a_mounted_file_names_the_callers_path_and_its_twin_is_admitted()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let project = r#"{"$type": "lr/project/v1"}"#;
    let upper = batch_line("/vendor/projects/P", "record", project);
    let [(line, code, path, _)] = &refusals(put_batch(&scenario, &upper))[..] else {
        panic!("not one refusal");
    };
    assert_eq!((*line, *code), (1, Code::PathCaseCollision));
    assert_eq!(path.as_deref(), Some("/vendor/projects/P"));
    let at = self::path("/vendor/projects/P");
    let single = open(&scenario).put(&at, Expect::Any, project.as_bytes());
    let single = single.unwrap_err();
    assert_eq!(
        (single.code(), single.fields().path),
        (Code::PathCaseCollision, Some(at))
    );
    assert_eq!(library.head().unwrap().id, commit);
    put_batch(
        &scenario,
        &batch_line("/vendor/projects/p", "record", project),
    )
    .unwrap();
    put(&scenario, "/vendor/projects/p", Expect::Any, project).unwrap();
}

#[test]
fn a_schema_line_whose_schema_the_mounted_working_tree_deleted_is_mount_stale_and_restored_is_admitted()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let at = ".board/types/lr/task/v1.schema.json";
    library.write(at, Item::Deleted);
    let schema = task_schema_line();
    let [(line, code, _, _)] = &refusals(put_batch(&scenario, &schema))[..] else {
        panic!("not one refusal");
    };
    assert_eq!((*line, *code), (1, Code::MountStale));
    assert_eq!(library.head().unwrap().id, commit);
    library.write(at, Item::File(TASK_SCHEMA));
    put_batch(&scenario, &schema).unwrap();
}

#[test]
fn a_batch_of_a_schema_the_mounted_board_holds_moves_the_pin_to_a_head_ahead_of_it() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let project = r#"{"$type": "lr/project/v1"}"#;
    let ahead = commit_in(&library, &[("projects/q.json", project)]);
    let schema = task_schema_line();
    let report = put_batch(&scenario, &schema).unwrap();
    assert_eq!(library.head().unwrap().id, ahead);
    assert_eq!(pinned(&scenario), ahead.to_string());
    assert_eq!(report.writes.len(), 1);
    assert_eq!(report.writes[0].previous, Some(report.writes[0].blob));
}

#[test]
fn a_batch_that_writes_in_two_boards_is_refused_and_each_board_alone_is_admitted() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let (other, other_commit) = self::library();
    scenario.write(
        "other.json",
        Item::File(&mount_of(&other.path(), other_commit)),
    );
    let here = batch_line("/tasks/a", "record", &task(""));
    let vendor = batch_line("/vendor/tasks/a", "record", &task(""));
    let elsewhere = batch_line("/other/tasks/a", "record", &task(""));
    for (input, line, message) in [
        (
            here.clone() + &vendor,
            2,
            "it writes in the board mounted at /vendor, and line 1 writes in this board; a batch writes in one board",
        ),
        // A schema line is checked first, and line 1 is still the one compared.
        (
            vendor.clone() + &batch_line("/.board/types/lr/note/v1.schema", "record", "{}"),
            2,
            "it writes in this board, and line 1 writes in the board mounted at /vendor; a batch writes in one board",
        ),
        (
            vendor.clone() + &elsewhere,
            2,
            "it writes in the board mounted at /other, and line 1 writes in the board mounted at /vendor; a batch writes in one board",
        ),
    ] {
        let PutError::Batch { refusals, .. } = put_batch(&scenario, &input).unwrap_err() else {
            panic!("not a batch refusal");
        };
        assert_eq!(refusals.len(), 1);
        assert_eq!(
            (refusals[0].line, refusals[0].code),
            (line, Code::PutThroughMount)
        );
        assert_eq!(refusals[0].message, message);
        assert!(file(&scenario, "tasks/a.json").is_none());
        assert_eq!(library.head().unwrap().id, commit);
    }
    put_batch(&scenario, &here).unwrap();
    put_batch(&scenario, &vendor).unwrap();
    assert!(library.head().unwrap().files.contains_key("tasks/a.json"));
}

#[test]
fn a_batch_line_changed_since_the_pin_or_stale_refuses_the_batch_and_its_twin_is_admitted() {
    let (library, _) = library();
    let first = commit_in(&library, &[("tasks/a.json", &task(""))]);
    let scenario = mounting(&library, first);
    let blob = library.blob(&task(""));
    let b = batch_line("/vendor/tasks/b", "record", &task(""));
    let stale = format!(
        r#"{{"path": "/vendor/tasks/a", "expect": "none", "record": {}}}"#,
        task("")
    ) + "\n";
    let PutError::Batch { code, refusals } =
        put_batch(&scenario, &(b.clone() + &stale)).unwrap_err()
    else {
        panic!("not a batch refusal");
    };
    assert_eq!(code, Code::PutStale);
    assert_eq!((refusals[0].line, refusals[0].code), (2, Code::PutStale));
    assert_eq!(refusals[0].fields.blob, Some(blob));
    assert_eq!(refusals[0].fields.path, Some(path("/vendor/tasks/a")));
    library.write("tasks/a.json", Item::File(&task(r#", "see": "/x""#)));
    let changed = batch_line("/vendor/tasks/a", "record", &task(""));
    let PutError::Batch { code, refusals } =
        put_batch(&scenario, &(b.clone() + &changed)).unwrap_err()
    else {
        panic!("not a batch refusal");
    };
    assert_eq!(code, Code::PutInvalid);
    assert_eq!((refusals[0].line, refusals[0].code), (2, Code::MountStale));
    assert_eq!(library.head().unwrap().id, first);
    library.write("tasks/a.json", Item::File(&task("")));
    put_batch(&scenario, &(b + &changed)).unwrap();
    assert_eq!(library.head().unwrap().parents, [first]);
}

/// A line that expects none and ignores an absent path removes nothing, so
/// it may lead through a mount, where it checks the mounted board.
#[test]
fn a_check_that_a_mounted_path_is_absent_refuses_the_batch_while_a_file_is_there_and_removes_nothing()
 {
    let (library, _) = library();
    let first = commit_in(&library, &[("tasks/a.json", &task(""))]);
    let scenario = mounting(&library, first);
    let absent = |at: &str, expect: &str| {
        format!(r#"{{"path": "{at}", {expect}"remove": true, "ignore_unmatch": true}}"#) + "\n"
    };
    let none = r#""expect": "none", "#;
    let b = batch_line("/vendor/tasks/b", "record", &task(""));
    let found = refusals(put_batch(
        &scenario,
        &(b.clone() + &absent("/vendor/tasks/a", none)),
    ));
    assert_eq!(found.len(), 1, "{found:?}");
    let (line, code, at, message) = &found[0];
    assert_eq!((*line, *code), (2, Code::PutStale));
    assert_eq!(at.as_deref(), Some("/vendor/tasks/a"));
    assert!(message.starts_with("/vendor/tasks/a "), "{message}");
    let removal = refusals(put_batch(&scenario, &absent("/vendor/tasks/a", "")));
    assert_eq!(
        removal[0].1,
        Code::PutThroughMount,
        "a removal stays refused"
    );
    assert_eq!(library.head().unwrap().id, first);

    put_batch(&scenario, &(b + &absent("/vendor/tasks/c", none))).unwrap();
    let head = library.head().unwrap();
    assert_eq!(head.parents, [first]);
    assert!(head.files.contains_key("tasks/a.json") && head.files.contains_key("tasks/b.json"));
    assert_eq!(pinned(&scenario), head.id.to_string());
    assert_clean(&library);
}

/// A batch of checks alone writes nothing in either board.
#[test]
fn a_batch_that_only_checks_a_mounted_path_is_absent_commits_nothing() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let line =
        r#"{"path": "/vendor/tasks/c", "expect": "none", "remove": true, "ignore_unmatch": true}"#;
    put_batch(&scenario, line).unwrap();
    assert_eq!(library.head().unwrap().id, commit);
    assert_eq!(pinned(&scenario), commit.to_string());
}

#[test]
fn a_failed_mounted_put_leaves_the_pin_and_a_put_that_succeeds_moves_it() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    library.write(".git/index.lock", Item::File(""));
    assert_eq!(
        put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).unwrap_err(),
        Code::PutLocked
    );
    assert_eq!(pinned(&scenario), commit.to_string());
    assert_eq!(library.head().unwrap().id, commit);
    library.write(".git/index.lock", Item::Deleted);
    put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).unwrap();
    assert_eq!(pinned(&scenario), library.head().unwrap().id.to_string());
}

#[test]
fn a_mounted_repository_whose_nearest_board_is_an_enclosing_one_is_refused_and_one_with_its_own_is_admitted()
 {
    let scenario = board();
    let library = Scenario::within(&scenario);
    let files = [
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        (".board/types/lr/task/v1.schema.json", TASK_SCHEMA),
    ];
    for (at, text) in files {
        library.write(at, Item::File(text));
    }
    let commit = library.commit(&files);
    library.track(commit).identified();
    pin(&scenario, &library, commit);
    // Without its own board.json, the nearest board above the mounted
    // repository is the root's, which is not the repository the mount names.
    library.write(".board/board.json", Item::Deleted);
    let refused = open(&scenario)
        .put(&path("/vendor/tasks/a"), Expect::Any, task("").as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutThroughMount);
    assert!(
        refused
            .to_string()
            .ends_with("whose repository has no working tree with a .board/board.json"),
        "{refused}"
    );
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    library.write(".board/board.json", Item::File(files[0].1));
    assert!(put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).is_ok());
}

#[test]
fn a_home_mount_in_the_mounted_board_resolves_against_the_roots_home_and_without_one_the_reference_is_unreadable()
 {
    let (library, _) = library();
    let (other, other_commit) = self::library();
    let home = other.workdir().parent().unwrap().to_path_buf();
    let name = other.workdir().file_name().unwrap().to_str().unwrap();
    let commit = commit_in(
        &library,
        &[("other.json", &mount_of(&format!("~/{name}"), other_commit))],
    );
    let scenario = mounting(&library, commit);
    let record = task(r#", "project": "/other/projects/p""#);
    let at = path("/vendor/tasks/a");
    let degraded = |home| {
        Board::open(scenario.workdir(), home)
            .unwrap()
            .put(&at, Expect::Any, record.as_bytes())
            .unwrap()
            .writes[0]
            .degraded
            .clone()
    };
    assert_eq!(degraded(None).unwrap().0, Code::RefUnreadable);
    assert_eq!(degraded(Some(home)), None);
}

#[test]
fn a_mount_of_the_boards_own_repository_is_refused_without_waiting_and_another_is_admitted() {
    let scenario = board();
    let own = scenario.commit(&[(".board/board.json", r#"{"$type": "board/config/v1"}"#)]);
    scenario.write("self.json", Item::File(&mount_of(&scenario.path(), own)));
    let refused = open(&scenario)
        .put(&path("/self/tasks/a"), Expect::Any, task("").as_bytes())
        .unwrap_err();
    assert_eq!(refused.code(), Code::PutThroughMount);
    assert!(
        refused
            .to_string()
            .ends_with("which is this board's own repository")
    );
    let (library, commit) = library();
    pin(&scenario, &library, commit);
    assert!(put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).is_ok());
}

#[test]
fn a_put_through_a_mount_whose_board_is_locked_is_refused_and_one_after_it_is_released_is_admitted()
{
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let mounted = open(&library);
    let held = mounted.repository().lock(LOCK_WAIT).unwrap();
    let put_now = || {
        open(&scenario).put_waiting(
            &path("/vendor/tasks/a"),
            Expect::Any,
            task("").as_bytes(),
            Duration::ZERO,
        )
    };
    assert_eq!(put_now().unwrap_err().code(), Code::PutLocked);
    assert_eq!(pinned(&scenario), commit.to_string());
    drop(held);
    assert!(put_now().is_ok());
}

#[test]
fn after_a_kill_left_the_record_committed_the_same_put_moves_the_pin_without_another_commit() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let record = task("");
    let text = String::from_utf8(canonical(&record)).unwrap();
    let killed = commit_in(&library, &[("tasks/a.json", &text)]);
    let report = put(&scenario, "/vendor/tasks/a", Expect::Absent, &record).unwrap();
    assert_eq!(library.head().unwrap().id, killed);
    assert_eq!(pinned(&scenario), killed.to_string());
    assert_eq!(
        report.writes[0].location.board.source,
        Source::Commit(killed)
    );
    // Again, with nothing left to do, nothing is written.
    let again = put(&scenario, "/vendor/tasks/a", Expect::Any, &record).unwrap();
    assert_eq!(library.head().unwrap().id, killed);
    assert_eq!(again.writes[0].previous, Some(again.writes[0].blob));
    // A different record at HEAD is not a finished put.
    commit_in(&library, &[("tasks/a.json", &task(r#", "see": "/x""#))]);
    assert_eq!(
        put(&scenario, "/vendor/tasks/a", Expect::Any, &record).unwrap_err(),
        Code::MountStale
    );
}

#[test]
fn a_record_written_through_a_mount_is_degraded_as_the_root_sees_the_moved_pin() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    // In the mounted working tree, but not in any commit.
    library.write(
        "projects/q.json",
        Item::File(r#"{"$type": "lr/project/v1"}"#),
    );
    let report: PutReport = put(
        &scenario,
        "/vendor/tasks/a",
        Expect::Any,
        &task(r#", "project": "/projects/q""#),
    )
    .unwrap();
    assert_eq!(
        report.writes[0].degraded.as_ref().unwrap().0,
        Code::RefDangling
    );
    let report = put(
        &scenario,
        "/vendor/tasks/b",
        Expect::Any,
        &task(r#", "project": "/projects/p""#),
    )
    .unwrap();
    assert_eq!(report.writes[0].degraded, None);
}

#[test]
fn check_and_query_answer_from_a_warm_index_as_from_a_cold_one_after_a_write_through() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let cache = tempfile::tempdir().unwrap();
    let sql = "SELECT source, path, logical, blob FROM records ORDER BY source, path";
    let board = open(&scenario);
    board.check(None, Some(cache.path())).unwrap();
    board.query(sql, 100, None, Some(cache.path())).unwrap();
    put(&scenario, "/vendor/tasks/a", Expect::Any, &task("")).unwrap();
    let board = open(&scenario);
    let warm = board.check(None, Some(cache.path())).unwrap();
    let cold = board.check(None, None).unwrap();
    assert_eq!(warm.entries, cold.entries);
    assert!(
        warm.entries
            .iter()
            .any(|entry| entry.logical.as_ref() == Some(&path("/vendor/tasks/a")))
    );
    let rows = |cache| board.query(sql, 100, None, cache).unwrap().rows;
    assert_eq!(rows(Some(cache.path())), rows(None));
}

#[test]
fn an_uncommitted_file_that_already_holds_the_record_is_committed_and_one_holding_another_is_refused()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let record = task("");
    library.write("tasks/a.json", Item::File(&task(r#", "see": "/x""#)));
    assert_eq!(
        put(&scenario, "/vendor/tasks/a", Expect::Absent, &record).unwrap_err(),
        Code::MountStale
    );
    let text = String::from_utf8(canonical(&record)).unwrap();
    library.write("tasks/a.json", Item::File(&text));
    put(&scenario, "/vendor/tasks/a", Expect::Absent, &record).unwrap();
    let head = library.head().unwrap();
    assert_eq!(head.parents, [commit]);
    assert_eq!(head.files["tasks/a.json"], canonical(&record));
    assert_eq!(pinned(&scenario), head.id.to_string());
    assert_clean(&library);
}

#[test]
fn after_a_kill_left_the_moved_pin_uncommitted_the_same_put_commits_it_and_then_commits_nothing() {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1"}"#),
        )
        .identified();
    let record = task("");
    let text = String::from_utf8(canonical(&record)).unwrap();
    let killed = commit_in(&library, &[("tasks/a.json", &text)]);
    pin(&scenario, &library, killed);
    let report = put(&scenario, "/vendor/tasks/a", Expect::Any, &record).unwrap();
    let root = scenario.head().unwrap();
    assert_eq!(report.commit, Some(root.id));
    assert_eq!(
        root.files["vendor.json"],
        file(&scenario, "vendor.json").unwrap()
    );
    assert_eq!(pinned(&scenario), killed.to_string());
    assert_eq!(library.head().unwrap().id, killed);
    let again = put(&scenario, "/vendor/tasks/a", Expect::Any, &record).unwrap();
    assert_eq!(again.commit, None);
    assert_eq!(scenario.head().unwrap().id, root.id);
}

/// `library()` with its task schema at `schemas/task.json` and a symlink
/// whose text is `text` at the schema's path, committed and tracked.
fn linked_library(text: &str) -> (Scenario, ObjectId) {
    let library = Scenario::new();
    let items: [(&str, Item<'_>); 5] = [
        (
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1"}"#),
        ),
        ("schemas/task.json", Item::File(TASK_SCHEMA)),
        (".board/types/lr/task/v1.schema.json", Item::Symlink(text)),
        (
            ".board/types/lr/project/v1.schema.json",
            Item::File(PROJECT_SCHEMA),
        ),
        (
            "projects/p.json",
            Item::File(r#"{"$type": "lr/project/v1"}"#),
        ),
    ];
    for (at, item) in items {
        library.write(at, item);
    }
    let bytes: Vec<(&[u8], Item<'_>)> = items
        .iter()
        .map(|(at, item)| (at.as_bytes(), *item))
        .collect();
    let commit = library.commit_items(&bytes);
    library.track(commit).identified();
    (library, commit)
}

#[test]
fn a_put_through_a_mount_reads_a_schema_symlinked_to_a_file_and_one_to_nothing_is_refused() {
    let record = task(r#", "project": "/projects/p""#);
    let (library, commit) = linked_library("../../../../schemas/task.json");
    let scenario = mounting(&library, commit);
    put(&scenario, "/vendor/tasks/a", Expect::Absent, &record).unwrap();
    let head = library.head().unwrap();
    assert_eq!(head.files["tasks/a.json"], canonical(&record));
    assert!(!open(&scenario).check(None, None).unwrap().degraded());

    let (library, commit) = linked_library("../../../../schemas/gone.json");
    let scenario = mounting(&library, commit);
    let refused = put(&scenario, "/vendor/tasks/a", Expect::Absent, &record).unwrap_err();
    assert_eq!(refused, Code::SymlinkDangling);
    assert_eq!(library.head().unwrap().id, commit);
}

#[test]
fn a_batch_through_a_mount_leaves_an_equal_schema_held_through_a_symlink_and_writes_its_record() {
    let (library, commit) = linked_library("../../../../schemas/task.json");
    let scenario = mounting(&library, commit);
    let record = batch_line(
        "/vendor/tasks/a",
        "record",
        &task(r#", "project": "/projects/p""#),
    );
    let report = put_batch(&scenario, &(task_schema_line() + &record)).unwrap();
    assert_eq!(report.writes.len(), 1, "only the record: {report:?}");
    let head = library.head().unwrap();
    assert_eq!(head.parents, [commit]);
    assert!(head.files.contains_key("tasks/a.json"));
    let kept = std::fs::read_link(
        library
            .workdir()
            .join(".board/types/lr/task/v1.schema.json"),
    );
    assert_eq!(
        kept.unwrap(),
        std::path::Path::new("../../../../schemas/task.json")
    );
}

#[test]
fn a_new_record_through_a_mount_draws_again_past_a_name_the_pin_holds() {
    let (library, _) = library();
    let commit = commit_in(
        &library,
        &[("projects/a.json", r#"{"$type": "lr/project/v1"}"#)],
    );
    let scenario = mounting(&library, commit);
    let mut names = ["b", "a"].map(str::to_owned).to_vec();
    let report = open(&scenario)
        .put_named_unused(
            &path("/vendor/projects"),
            br#"{"$type": "lr/project/v1"}"#,
            LOCK_WAIT,
            &mut || names.pop().unwrap(),
            None,
        )
        .unwrap();
    assert_eq!(report.writes[0].display, path("/vendor/projects/b"));
    assert!(
        library
            .head()
            .unwrap()
            .files
            .contains_key("projects/b.json")
    );
    assert_eq!(pinned(&scenario), library.head().unwrap().id.to_string());
}

/// The schema Board files warned writes' tasks with.
const TASK_V3: &str = include_str!("../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// One put, made at `/notes/...` in a board or at `/vendor/notes/...` from
/// the board that mounts it: a record, a record at another path, a batch
/// line holding `field`, or a record put in the folder its type declares
/// with one `--var` that names no placeholder.
#[derive(Clone, Copy, Debug)]
enum Made {
    Record(&'static str),
    At(&'static str, &'static str),
    Line(&'static str, &'static str, &'static str),
    Declared(&'static str),
}

/// How a board is set before a put: strict, and the `--bulk` reason.
#[derive(Clone, Copy, Debug)]
struct Set {
    strict: bool,
    bulk: Option<&'static str>,
}

/// One warning as a put reports it: its code, its message, the refusal a
/// strict put gives in its place, the path its fields name and its task.
type Warned = (Code, String, String, Option<String>, Option<String>);

/// What a put gave: the display path of each file it wrote, which the text
/// report prints as `wrote` lines, and each warning; or the code of its
/// refusal. Then the message of the mounted board's HEAD.
type Outcome = (Result<(Vec<String>, Vec<Warned>), Code>, String);

fn made(board: &mut Board, set: Set, prefix: &str, made: Made) -> Result<PutReport, PutError> {
    if set.strict {
        board.put_strictly();
    }
    if let Some(reason) = set.bulk {
        board.mark_bulk_reason(reason)?;
    }
    match made {
        Made::Record(record) => board.put(
            &path(&format!("{prefix}/notes/a")),
            Expect::Any,
            record.as_bytes(),
        ),
        Made::At(at, record) => board.put(
            &path(&format!("{prefix}{at}")),
            Expect::Any,
            record.as_bytes(),
        ),
        Made::Line(at, field, value) => {
            let line = batch_line(&format!("{prefix}{at}"), field, value);
            board.put_batch(&mut line.as_bytes())
        }
        Made::Declared(record) => {
            let vars = [("team".to_owned(), "a".to_owned())].into();
            board.put_declared_waiting(&vars, record.as_bytes(), LOCK_WAIT)
        }
    }
}

fn outcome(result: Result<PutReport, PutError>, library: &Scenario) -> Outcome {
    let warned = result
        .map(|report| {
            let wrote = (report.writes.iter())
                .map(|written| drawn(&written.display.to_string()))
                .collect();
            let warnings = (report.writes.iter())
                .flat_map(|written| &written.warnings)
                .map(|warning| {
                    (
                        warning.code,
                        warning.message.clone(),
                        warning.refusal.clone(),
                        warning
                            .fields
                            .path
                            .as_ref()
                            .map(|path| drawn(path.as_str())),
                        warning.task.as_ref().map(ToString::to_string),
                    )
                })
                .collect();
            (wrote, warnings)
        })
        .map_err(|error| error.code());
    let message = library.head().unwrap().message;
    (warned, drawn(&message))
}

/// `text` with the name of a record put in its type's folder, which is
/// drawn at random, shown as `<drawn>`.
fn drawn(text: &str) -> String {
    let Some((before, name)) = text.split_once("/notes/") else {
        return text.to_owned();
    };
    match name {
        "a" | "a.md" | "" => text.to_owned(),
        _ => format!("{before}/notes/<drawn>"),
    }
}

/// What the caller of a put through the mount at `/vendor` must see when
/// the same put made directly in the mounted board gives `direct`: each
/// path it shows, in a message, a refusal, a field, a task or a `wrote`
/// line, named from the caller's board.
fn through_vendor(direct: &Outcome) -> Outcome {
    let prefixed = |path: &str| format!("/vendor{path}");
    // The record a message names, and the folder an unused `--var` names.
    let shown = |text: &str, path: Option<&str>| match path {
        Some(path) if text.starts_with(path) => prefixed(text),
        Some(path) => text.replace(&format!(" {path}"), &format!(" {}", prefixed(path))),
        None => text.replace(" /notes/", " /vendor/notes/"),
    };
    let warned = (direct.0.as_ref()).map(|(wrote, warnings)| {
        let wrote = wrote.iter().map(|path| prefixed(path)).collect();
        let warnings = (warnings.iter())
            .map(|(code, message, refusal, path, task)| {
                (
                    *code,
                    shown(message, path.as_deref()),
                    shown(refusal, path.as_deref()),
                    path.as_deref().map(prefixed),
                    task.as_deref().map(prefixed),
                )
            })
            .collect();
        (wrote, warnings)
    });
    (warned.map_err(|code| *code), direct.1.clone())
}

/// A type whose records are put in `/notes/`, or `/vendor/notes/` from the
/// board that mounts the library.
const NOTE: &str = r#"{"type": "object", "x-board-folder": "/notes/"}"#;
const VENDOR_NOTE: &str = r#"{"type": "object", "x-board-folder": "/vendor/notes/"}"#;

/// A library holding the task schema, the note type and `config`, if
/// given, and its HEAD.
fn tasked_library(config: Option<&str>) -> (Scenario, ObjectId) {
    let (library, _) = library();
    let mut files = vec![
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        (".board/types/lr/note/v1.schema.json", NOTE),
    ];
    files.extend(config.map(|config| (".board/board.json", config)));
    let commit = commit_in(&library, &files);
    (library, commit)
}

/// A board that mounts `library` at `/vendor`, holding the note type that
/// puts its records there, and `config`, if given, with no commit on put.
fn mounting_with(library: &Scenario, commit: ObjectId, config: Option<&str>) -> Scenario {
    let scenario = mounting(library, commit);
    scenario.write(
        ".board/types/lr/note/v1.schema.json",
        Item::File(VENDOR_NOTE),
    );
    if let Some(config) = config {
        let config = config.replacen('{', r#"{"commit_on_put": false, "#, 1);
        scenario.write(".board/board.json", Item::File(&config));
    }
    scenario
}

/// A configuration whose `refuse` list names `code`.
fn refusing(code: &str) -> &'static str {
    Box::leak(
        format!(r#"{{"$type": "board/config/v2", "refuse": [{{"code": "{code}"}}]}}"#)
            .into_boxed_str(),
    )
}

/// One put made directly and through a mount: how the boards are set,
/// the library's configuration, the mounting board's, and the code the
/// put warns with or is refused with.
#[derive(Debug)]
struct Case {
    put: Made,
    set: Set,
    library: Option<&'static str>,
    root: Option<&'static str>,
    expected: Result<Code, Code>,
}

fn case(
    put: Made,
    set: Set,
    library: Option<&'static str>,
    root: Option<&'static str>,
    expected: Result<Code, Code>,
) -> Case {
    Case {
        put,
        set,
        library,
        root,
        expected,
    }
}

/// Each warning kind a put through a mount can carry, and a refusal by the
/// library's or the mounting board's `refuse` list.
fn cases() -> Vec<Case> {
    let valid_text = Box::leak(task("").into_boxed_str());
    let (valid, valid_line) = (
        Made::Record(valid_text),
        Made::Line("/notes/a", "record", valid_text),
    );
    let malformed = Made::Record(Box::leak(task(r#", "see": "a//b""#).into_boxed_str()));
    let invalid = Made::Record(r#"{"$type": "lr/task/v1"}"#);
    let invalid_line = Made::Line("/notes/a", "record", r#"{"$type": "lr/task/v1"}"#);
    let unknown = Made::Record(r#"{"$type": "lr/none/v1"}"#);
    let untyped = Made::Record(r#"{"title": "no type"}"#);
    let bad_type = Made::Record(r#"{"$type": "Not A Type"}"#);
    let nul = Made::Line("/notes/a.md", "text", r#""a\u0000b""#);
    let plain = Set {
        strict: false,
        bulk: None,
    };
    let bulk = Set {
        strict: false,
        bulk: Some("bad\nreason"),
    };
    let strict_bulk = Set {
        strict: true,
        bulk: Some("bad\nreason"),
    };
    let strict = Set {
        strict: true,
        bulk: None,
    };
    let repository = Made::At(
        "/repositories/crumbkit/board",
        r#"{"$type": "board/repo/v2", "remote": "CrumbKit/Board"}"#,
    );
    let unused = Made::Declared(r#"{"$type": "lr/note/v1"}"#);
    let bulk_refused = Some(refusing("board::put::bulk_reason"));
    let unused_refused = Some(refusing("board::put::var_unused"));
    vec![
        case(invalid, plain, None, None, Ok(Code::RecordInvalid)),
        case(unknown, plain, None, None, Ok(Code::RecordUnknownType)),
        case(untyped, plain, None, None, Ok(Code::PutInvalid)),
        case(bad_type, plain, None, None, Ok(Code::RecordBadType)),
        case(malformed, plain, None, None, Ok(Code::RefMalformed)),
        case(malformed, strict, None, None, Err(Code::RefMalformed)),
        case(repository, plain, None, None, Ok(Code::RepoInvalid)),
        case(repository, strict, None, None, Err(Code::RepoInvalid)),
        case(invalid_line, plain, None, None, Ok(Code::RecordInvalid)),
        case(nul, plain, None, None, Ok(Code::PutNul)),
        case(valid, bulk, None, None, Ok(Code::PutBulkReason)),
        case(valid_line, bulk, None, None, Ok(Code::PutBulkReason)),
        case(valid, strict_bulk, None, None, Err(Code::PutBulkReason)),
        case(valid, bulk, bulk_refused, None, Err(Code::PutBulkReason)),
        case(valid, bulk, None, bulk_refused, Ok(Code::PutBulkReason)),
        case(unused, plain, None, None, Ok(Code::PutVarUnused)),
        case(unused, strict, None, None, Err(Code::PutVarUnused)),
        case(unused, plain, unused_refused, None, Err(Code::PutVarUnused)),
        case(unused, plain, None, unused_refused, Ok(Code::PutVarUnused)),
    ]
}

#[test]
fn a_put_through_a_mount_shows_the_caller_the_warnings_writes_and_refusals_of_the_same_put_made_directly_named_from_the_callers_board()
 {
    // The same put made directly in the library reads only the library's
    // configuration.
    for case in cases() {
        let Case {
            put,
            set,
            library: config,
            root,
            expected,
        } = case;
        let (library, _) = tasked_library(config);
        let direct = made(&mut open(&library), set, "", put);
        let direct = outcome(direct, &library);
        let code = (direct.0.as_ref())
            .map(|(_, warnings)| warnings.first().map(|(code, ..)| *code))
            .map_err(|code| *code);
        assert_eq!(
            code,
            expected.map(Some),
            "{put:?} {set:?} {config:?}: {direct:?}"
        );
        if let Ok((wrote, warnings)) = &direct.0 {
            // An unused `--var`, a bad `--bulk` reason and valid JSON with
            // no `$type` file no task; every other warning files one, which
            // the put reports writing.
            for (code, .., task) in warnings {
                let filed = code.files_task();
                assert_eq!(task.is_some(), filed, "{put:?}: {warnings:?}");
                if let Some(task) = task {
                    assert!(wrote.contains(task), "{put:?}: {wrote:?} {task}");
                }
            }
        }
        let (library, commit) = tasked_library(config);
        let scenario = mounting_with(&library, commit, root);
        let mut board = open(&scenario);
        let through = made(&mut board, set, "/vendor", put);
        let through = outcome(through, &library);
        assert_eq!(
            through,
            through_vendor(&direct),
            "{put:?} {set:?} {config:?} {root:?}"
        );
        // Each task a warning names is, from the caller's board, the task
        // that lists the record.
        if let Ok((_, warnings)) = &through.0 {
            for (.., path, task) in warnings {
                let (Some(task), Some(path)) = (task, path) else {
                    continue;
                };
                let listed = path.trim_start_matches("/vendor");
                let held = board.get(&super::path(task)).unwrap();
                let text = String::from_utf8(held.bytes).unwrap();
                assert!(text.contains(&format!("- `{listed}`: ")), "{task}: {text}");
            }
        }
    }
}

#[test]
fn a_warned_put_made_again_through_a_mount_names_its_task_as_the_same_put_made_again_directly() {
    let invalid = Made::Record(r#"{"$type": "lr/task/v1"}"#);
    let plain = Set {
        strict: false,
        bulk: None,
    };
    let (library, _) = tasked_library(None);
    made(&mut open(&library), plain, "", invalid).unwrap();
    let direct = outcome(made(&mut open(&library), plain, "", invalid), &library);
    let Ok((_, warnings)) = &direct.0 else {
        panic!("{direct:?}");
    };
    assert!(warnings[0].4.is_some(), "a direct put names its task again");
    let (library, commit) = tasked_library(None);
    let scenario = mounting_with(&library, commit, None);
    made(&mut open(&scenario), plain, "/vendor", invalid).unwrap();
    let through = made(&mut open(&scenario), plain, "/vendor", invalid);
    let through = outcome(through, &library);
    assert_eq!(through.0, through_vendor(&direct).0);
}

/// A warned put through a mount made again, with its record and its task
/// already committed in the mounted board, writes and commits nothing,
/// and reports the task's blob as the one it found there.
#[test]
fn a_warned_put_through_a_mount_made_again_commits_nothing_and_reports_the_task_it_found() {
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let task = "/vendor/tasks/board-record-invalid-lr-task-v1.md";
    let (library, commit) = tasked_library(None);
    let scenario = mounting_with(&library, commit, None);
    put(&scenario, "/vendor/notes/a", Expect::Any, invalid).unwrap();
    let (head, pin) = (library.head().unwrap().id, pinned(&scenario));
    let again = put(&scenario, "/vendor/notes/a", Expect::Any, invalid).unwrap();
    assert_eq!(library.head().unwrap().id, head);
    assert_eq!(pinned(&scenario), pin);
    let filed = (again.writes.iter())
        .find(|written| written.display.as_str() == task)
        .unwrap_or_else(|| panic!("{again:?}"));
    assert_eq!(filed.previous, Some(filed.blob));
    assert_clean(&library);
}

/// What a warning adds after its task's path when the put left the task
/// alone, word for word as the owner approved it.
const NOT_UPDATED: &str = "was not updated because it has uncommitted edits; commit or discard them, then run the put again";

/// A person saves the mounted board's task after a batch through the mount
/// has written its records and before the put reads the task again, at the
/// test-only point [`crate::put::seam::before_task`].
#[test]
fn a_note_saved_to_a_mounted_boards_task_while_a_batch_through_the_mount_writes_its_records_stays_and_the_task_is_not_filed()
 {
    let invalid = r#"{"$type": "lr/task/v1"}"#;
    let task = "tasks/board-record-invalid-lr-task-v1.md";
    let (library, _) = tasked_library(None);
    put(&library, "/notes/a", Expect::Any, invalid).unwrap();
    let head = library.head().unwrap();
    let committed = String::from_utf8(head.files[task].clone()).unwrap();
    let scenario = mounting_with(&library, head.id, None);
    let mut lines = batch_line("/vendor/notes/b", "record", invalid);
    for at in 0..300 {
        let note = r#"{"$type": "lr/note/v1"}"#;
        lines += &batch_line(&format!("/vendor/notes/v{at}"), "record", note);
    }
    let noted = format!("{committed}A note saved while the batch wrote its records.\n");
    let (seen, text) = (std::rc::Rc::new(std::cell::Cell::new(false)), noted.clone());
    let saw = seen.clone();
    let _unset = crate::put::seam::before_task_runs(move |file| {
        saw.set(true);
        save(file, &text);
    });
    let report = put_batch(&scenario, &lines).unwrap();
    assert!(seen.get(), "the person saved the task during the put");
    assert_eq!(
        std::fs::read_to_string(library.workdir().join(task)).unwrap(),
        noted,
        "the mounted board's working file keeps the note"
    );
    let warning = &report.writes[0].warnings[0];
    assert_eq!(warning.task, None, "{}", warning.message);
    let said = format!("; the task /vendor/{task} {NOT_UPDATED}");
    assert!(warning.message.ends_with(&said), "{}", warning.message);
    let shown = format!("/vendor/{task}");
    assert!(
        (report.writes.iter()).all(|written| written.display.as_str() != shown),
        "the put reports no write of the task"
    );
    let after = library.head().unwrap();
    assert!(after.files.contains_key("notes/v299.json"));
    assert_eq!(
        after.files[task],
        committed.as_bytes(),
        "the commit holds the task as it was committed"
    );
    assert_eq!(library.index()[task], library.blob(&committed));
    assert_eq!(pinned(&scenario), after.id.to_string());
}

/// Replaces the file at `file` with `text`, as a person's editor saves it.
#[expect(
    clippy::disallowed_methods,
    reason = "a test saves a task as a person would, without Board"
)]
fn save(file: &std::path::Path, text: &str) {
    std::fs::write(file, text).unwrap();
}

/// A warned put through a mount of a record with two faults gives the
/// command that lists them with the record's path in the caller's board,
/// in the warning and in the task the mounted board files.
#[test]
fn a_warned_put_through_a_mount_names_the_record_in_its_listing_command_as_the_caller_reads_it() {
    let two = Made::Record(r#"{"$type": "lr/task/v1", "title": 1, "see": 2}"#);
    let plain = Set {
        strict: false,
        bulk: None,
    };
    let (library, commit) = tasked_library(None);
    let scenario = mounting_with(&library, commit, None);
    let mut board = open(&scenario);
    let report = made(&mut board, plain, "/vendor", two).unwrap();
    let warning = &report.writes[0].warnings[0];
    let command = "board get /vendor/notes/a | board put /vendor/notes/a --strict --json";
    assert!(
        warning.message.ends_with(&format!(
            "(1 more fault; to list up to 8 in total, run \"{command}\")"
        )),
        "{}",
        warning.message
    );
    let task = warning.task.as_ref().unwrap();
    let held = String::from_utf8(board.get(&path(task)).unwrap().bytes).unwrap();
    assert!(
        held.contains("- `/notes/a`: the record for /notes/a fails"),
        "{held}"
    );
    assert!(held.contains(&format!("run \"{command}\")")), "{held}");
    assert!(
        held.contains(&format!("run `{command}`, which saves nothing")),
        "{held}"
    );
    // Its twin with one fault gives no command.
    let one = Made::Record(r#"{"$type": "lr/task/v1", "title": 1}"#);
    let report = made(&mut open(&scenario), plain, "/vendor", one).unwrap();
    assert!(!report.writes[0].warnings[0].message.contains("board get"));
}

#[test]
fn a_strict_put_through_a_mount_of_a_built_in_manifest_without_run_is_written_and_one_not_built_in_is_refused()
 {
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    let manifest = without_run("p");
    let at = path("/vendor/plugins/p/plugin");
    let put_by = |plugins: &'static [&'static dyn crate::host::Plugin]| {
        let mut board = open(&scenario);
        board.build_in(plugins);
        board.put_strictly();
        board.put(&at, Expect::Any, manifest.as_bytes())
    };
    let refused = put_by(&BUILT_IN_Q).unwrap_err();
    assert_eq!(refused.code(), Code::PluginBadManifest, "{refused}");
    assert!(
        !library
            .head()
            .unwrap()
            .files
            .contains_key("plugins/p/plugin.json")
    );
    put_by(&BUILT_IN_P).unwrap();
    assert_eq!(
        library.head().unwrap().files["plugins/p/plugin.json"],
        canonical(&manifest)
    );
}

/// A task the mounted board would write at `file` with `text`.
fn task_at(file: &str, text: &str) -> crate::put::Prepared {
    let blob = ObjectId::from_hex(&"ab".repeat(20)).unwrap();
    crate::put::Prepared {
        path: format!("/{file}").parse().unwrap(),
        expect: Expect::Any,
        canonical: text.as_bytes().to_vec(),
        target: board_tree::Target {
            path: file.to_owned(),
            location: board_model::Location {
                board: board_model::Board {
                    repository: std::path::PathBuf::from("/mounted"),
                    source: Source::Commit(blob),
                },
                path: file.to_owned(),
                object: board_model::Object::Blob(blob),
                pointers: Vec::new(),
                follow: None,
            },
        },
        admitted: crate::verdict::Admitted {
            value: serde_json::Value::Null,
            pointer: false,
            references: Vec::new(),
        },
        drops: crate::put::Drops::default(),
        warnings: Vec::new(),
        filed: None,
    }
}

/// The mounted board finds its tasks unchanged only when HEAD and the
/// working tree both hold each one as it would be written; when either
/// holds a task otherwise, it finds none unchanged.
#[test]
fn tasks_are_unchanged_only_when_head_and_the_working_tree_both_hold_them_as_written() {
    let (library, _) = library();
    let (file, text) = ("tasks/a.md", "a task\n");
    let head = commit_in(&library, &[(file, text)]);
    let board = open(&library);
    let blob = board.repository().blob_id(text.as_bytes());
    let tasks = [task_at(file, text)];
    let unchanged = |head| board.unchanged(head, &tasks).unwrap();
    assert_eq!(unchanged(head), Some(vec![Some(blob)]));
    library.write(file, Item::File("edited\n"));
    assert_eq!(unchanged(head), None, "the working tree differs");
    let other = commit_in(&library, &[(file, "other\n")]);
    library.write(file, Item::File(text));
    assert_eq!(unchanged(other), None, "HEAD differs");
}
