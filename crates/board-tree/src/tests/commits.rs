//! Committing what a put wrote (docs/architecture.md, Writes).

use super::*;
use crate::{LOCK_WAIT, WriteError};
use std::time::{Duration, Instant};

fn identified() -> Scenario {
    let scenario = Scenario::new();
    scenario.identified();
    scenario.commit(&[("a.json", "{}")]);
    scenario
}

#[test]
fn head_moved_since_staging_leaves_the_commit_unmade_and_the_index_alone() {
    let scenario = identified();
    let repository = scenario.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    let moved = scenario.commit(&[("a.json", "{}"), ("c.json", "{}")]);
    assert!(matches!(
        repository.finish_commit(&lock, staged),
        Err(WriteError::HeadMoved)
    ));
    assert_eq!(scenario.head().unwrap().id, moved);
    assert!(!scenario.index().contains_key("b.json"));
    assert!(
        !repository.git_dir().join("index.lock").exists(),
        "git's index lock is released"
    );
}

#[test]
fn head_unmoved_since_staging_takes_the_commit_and_the_index_follows() {
    let scenario = identified();
    let repository = scenario.open();
    let parent = scenario.head().unwrap().id;
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    let commit = repository.finish_commit(&lock, staged).unwrap();
    let head = scenario.head().unwrap();
    assert_eq!((head.id, head.parents.as_slice()), (commit, &[parent][..]));
    assert_eq!(head.files["b.json"], b"{}\n");
    assert_eq!(head.files["a.json"], b"{}", "the rest of HEAD is kept");
    assert_eq!(scenario.index()["b.json"], scenario.blob("{}\n"));
}

#[test]
fn a_removal_leaves_the_path_out_of_the_commit_and_the_index() {
    let scenario = identified();
    let repository = scenario.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    for bytes in [Some(&b"{}\n"[..]), None] {
        let staged = repository
            .stage_commit(&lock, &[("b.json", bytes)], "board put")
            .unwrap()
            .unwrap();
        repository.finish_commit(&lock, staged).unwrap();
        assert_eq!(scenario.index().contains_key("b.json"), bytes.is_some());
    }
    let head = scenario.head().unwrap();
    assert!(!head.files.contains_key("b.json"));
    assert_eq!(head.files["a.json"], b"{}", "the rest of HEAD is kept");
}

#[test]
fn a_detached_head_takes_the_commit_on_itself() {
    let scenario = identified();
    let parent = scenario.head().unwrap().id;
    scenario.write(".git/HEAD", Item::File(&format!("{parent}\n")));
    let repository = scenario.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    let commit = repository.finish_commit(&lock, staged).unwrap();
    assert_eq!(
        std::fs::read_to_string(repository.git_dir().join("HEAD"))
            .unwrap()
            .trim(),
        commit.to_string()
    );
}

/// The ref HEAD names, such as `refs/heads/main`.
fn branch(scenario: &Scenario) -> String {
    let head = std::fs::read_to_string(scenario.workdir().join(".git/HEAD")).unwrap();
    head.trim().strip_prefix("ref: ").unwrap().to_owned()
}

/// A branch lock another process holds past the deadline is `locked`, not a
/// failure and not `head_moved`, once the put's wait has passed; the index
/// is untouched.
///
/// The test asserts that the refusal comes no earlier than the deadline. It
/// asserts no upper bound, because a loaded runner can delay any step past
/// one. A put that never gave up would stall the run until the CI job's
/// timeout stops it, since nextest's default profile does not end a slow
/// test here, and a put that gave up late but did return is not caught.
#[test]
fn a_branch_lock_held_past_the_deadline_is_locked_and_leaves_the_index_alone() {
    let scenario = identified();
    let lock_file = format!(".git/{}.lock", branch(&scenario));
    scenario.write(&lock_file, Item::File(""));
    let repository = scenario.open();
    let parent = scenario.head().unwrap().id;
    let wait = Duration::from_millis(300);
    let started = Instant::now();
    let lock = repository.lock(wait).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    let error = repository.finish_commit(&lock, staged).unwrap_err();
    assert!(matches!(error, WriteError::Locked { .. }), "{error}");
    assert!(
        started.elapsed() >= wait,
        "refused before the deadline: {error}"
    );
    assert_eq!(error.code(), Code::PutLocked);
    assert!(error.to_string().contains(".lock"), "{error}");
    assert_eq!(scenario.head().unwrap().id, parent);
    assert!(!scenario.index().contains_key("b.json"));
    assert!(!repository.git_dir().join("index.lock").exists());
    scenario.write(&lock_file, Item::Deleted);
    drop(lock);
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    assert!(repository.finish_commit(&lock, staged).is_ok());
}

/// A branch lock another process drops before the deadline is waited out.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "another process drops git's lock, which the scenario cannot do from a thread"
)]
fn a_branch_lock_released_before_the_deadline_admits_the_commit() {
    let scenario = identified();
    let lock_file = format!(".git/{}.lock", branch(&scenario));
    scenario.write(&lock_file, Item::File(""));
    let repository = scenario.open();
    let held = repository
        .git_dir()
        .join(format!("{}.lock", branch(&scenario)));
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        std::fs::remove_file(held).unwrap();
    });
    let result = repository.finish_commit(&lock, staged);
    releaser.join().unwrap();
    assert!(result.is_ok(), "{result:?}");
    assert!(scenario.index().contains_key("b.json"));
}

/// The ref cannot be written after the index was renamed (crash point 3): the
/// put fails, HEAD is where it was, and git's index already holds the file,
/// so `git status` shows it as staged.
#[test]
fn a_ref_that_cannot_be_written_after_the_index_leaves_the_file_staged() {
    let scenario = identified();
    let repository = scenario.open();
    let parent = scenario.head().unwrap().id;
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    // The reflog is written when the ref is, so a directory where its file
    // belongs fails that write only after the branch is locked.
    let reflog = format!(".git/logs/{}", branch(&scenario));
    scenario.write(&reflog, Item::Deleted);
    scenario.write(&format!("{reflog}/in-the-way"), Item::File(""));
    let error = repository.finish_commit(&lock, staged).unwrap_err();
    assert!(matches!(error, WriteError::Uncommitted { .. }), "{error}");
    assert_eq!(error.code(), Code::PutFailed);
    assert_eq!(scenario.head().unwrap().id, parent);
    assert!(scenario.index().contains_key("b.json"));
}

/// The index is replaced first, while the branch is locked, so an index that
/// cannot be written leaves HEAD unmoved and the files for sync to adopt.
#[test]
fn an_index_that_cannot_be_written_leaves_head_where_it_was() {
    let scenario = identified();
    let repository = scenario.open();
    let parent = scenario.head().unwrap().id;
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap()
        .unwrap();
    // The index is written into the held lock file, so with it gone the
    // write fails.
    scenario.write(".git/index.lock", Item::Deleted);
    let error = repository.finish_commit(&lock, staged).unwrap_err();
    assert!(
        matches!(error, WriteError::IndexNotWritten { .. }),
        "{error}"
    );
    assert_eq!(error.code(), Code::PutFailed);
    assert!(error.to_string().starts_with(
        "git's index could not be written, so the files are written but not committed"
    ));
    assert_eq!(scenario.head().unwrap().id, parent, "HEAD did not move");
    assert!(!scenario.index().contains_key("b.json"));
    let branch_lock = format!(".git/{}.lock", branch(&scenario));
    assert!(
        !scenario.workdir().join(branch_lock).exists(),
        "the branch lock is released"
    );
}

#[test]
fn a_commit_during_a_merge_or_rebase_is_refused_and_a_clean_one_is_admitted() {
    for (marker, operation) in [
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("rebase-merge/head-name", "rebase"),
        ("rebase-apply/next", "rebase or am"),
    ] {
        let scenario = identified();
        let parent = scenario.head().unwrap().id;
        scenario.write(
            &format!(".git/{marker}"),
            Item::File(&format!("{parent}\n")),
        );
        let repository = scenario.open();
        let lock = repository.lock(LOCK_WAIT).unwrap();
        let error = repository
            .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
            .unwrap_err();
        assert_eq!(error.code(), Code::PutLocked, "{marker}");
        assert_eq!(
            error.to_string(),
            format!(
                "git is in the middle of a {operation}; finish or abort it before a put commits"
            )
        );
        assert!(!repository.git_dir().join("index.lock").exists());
        let top = marker.split('/').next().unwrap();
        scenario.write(&format!(".git/{top}"), Item::Deleted);
        assert!(
            repository
                .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
                .is_ok(),
            "{marker}"
        );
    }
}

/// An index that cannot be read stands in for one another writer is
/// rewriting: a commit that read it before taking the lock fails on it.
#[test]
fn a_held_index_lock_refuses_a_commit_before_the_index_is_read_and_a_free_one_is_admitted() {
    let scenario = identified();
    scenario
        .write(".git/index", Item::File("not an index"))
        .write(".git/index.lock", Item::File(""));
    let repository = scenario.open();
    let lock = repository.lock(Duration::from_millis(100)).unwrap();
    let error = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap_err();
    assert_eq!(error.code(), Code::PutLocked, "{error}");
    let held = repository.git_dir().join("index.lock");
    assert_eq!(
        error.to_string(),
        format!(
            "{held:?} is held; the next put or sync removes a lock a killed Board process left; for any other lock file, check that no git or Board process runs, then remove it"
        )
    );
    scenario
        .write(".git/index", Item::Deleted)
        .write(".git/index.lock", Item::Deleted);
    assert!(
        repository
            .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
            .is_ok()
    );
}

/// A lock another process drops while the put waits is taken, within the
/// same wait that `board.lock` has.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "another process drops git's lock, which the scenario cannot do from a thread"
)]
fn an_index_lock_released_after_a_second_admits_the_commit() {
    let scenario = identified();
    scenario.write(".git/index.lock", Item::File(""));
    let repository = scenario.open();
    let held = repository.git_dir().join("index.lock");
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        std::fs::remove_file(held).unwrap();
    });
    let started = Instant::now();
    let staged = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap();
    releaser.join().unwrap();
    assert!(staged.is_some());
    assert!(started.elapsed() >= Duration::from_millis(900));
}

/// The twin of the test above: the lock outlasts the wait, so the put is
/// refused naming the file, and nothing is written.
#[test]
fn an_index_lock_held_past_the_wait_refuses_naming_the_file_and_writes_nothing() {
    let scenario = identified();
    scenario.write(".git/index.lock", Item::File(""));
    let repository = scenario.open();
    let parent = scenario.head().unwrap().id;
    let lock = repository.lock(Duration::from_millis(300)).unwrap();
    let started = Instant::now();
    let error = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(250));
    assert_eq!(error.code(), Code::PutLocked, "{error}");
    assert!(error.to_string().contains("index.lock"), "{error}");
    assert_eq!(scenario.head().unwrap().id, parent);
    assert!(!scenario.index().contains_key("b.json"));
}

/// `board.lock` and `index.lock` draw on one wait, measured from when the
/// put began: a put that spent most of it on `board.lock` has little left.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "another process drops git's lock, which the scenario cannot do from a thread"
)]
fn the_board_lock_and_the_index_lock_share_one_wait() {
    let scenario = identified();
    scenario.write(".git/board.lock", Item::File(""));
    scenario.write(".git/index.lock", Item::File(""));
    let repository = scenario.open();
    let held = repository.git_dir().join("board.lock");
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        std::fs::remove_file(held).unwrap();
    });
    let started = Instant::now();
    let lock = repository.lock(Duration::from_secs(1)).unwrap();
    releaser.join().unwrap();
    let error = repository
        .stage_commit(&lock, &[("b.json", Some(b"{}\n"))], "board put /b")
        .unwrap_err();
    let spent = started.elapsed();
    assert_eq!(error.code(), Code::PutLocked, "{error}");
    assert!(spent >= Duration::from_millis(900), "{spent:?}");
    assert!(
        spent < Duration::from_millis(1400),
        "{spent:?}, not two waits"
    );
}

/// A put whose HEAD moved to a commit that leaves its paths alone stages
/// again on the new HEAD and commits.
#[test]
fn an_unrelated_commit_under_a_put_is_admitted_on_the_new_head() {
    let scenario = identified();
    let repository = scenario.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let writes: &[(&str, Option<&[u8]>)] = &[("b.json", Some(b"{}\n"))];
    let seen = scenario.head().map(|head| head.id);
    let staged = repository
        .stage_commit(&lock, writes, "board put /b")
        .unwrap()
        .unwrap();
    let moved = scenario.commit(&[("a.json", "{}"), ("c.json", "{}")]);
    let commit = repository
        .finish_commit_retrying(&lock, staged, seen, writes, "board put /b", &|_| {})
        .unwrap()
        .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!((head.id, head.parents.as_slice()), (commit, &[moved][..]));
    assert_eq!(head.files["b.json"], b"{}\n");
    assert_eq!(head.files["c.json"], b"{}", "the other commit is kept");
    assert_eq!(scenario.index()["b.json"], scenario.blob("{}\n"));
}

/// The twin: the other commit wrote one of the put's paths, so the put
/// would commit over a change its caller never saw.
#[test]
fn a_commit_to_a_written_path_under_a_put_refuses_head_moved() {
    let scenario = identified();
    let repository = scenario.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let writes: &[(&str, Option<&[u8]>)] = &[("a.json", Some(b"{\"n\":1}\n"))];
    let seen = scenario.head().map(|head| head.id);
    let staged = repository
        .stage_commit(&lock, writes, "board put /a")
        .unwrap()
        .unwrap();
    let moved = scenario.commit(&[("a.json", "{\"n\":2}")]);
    let error = repository
        .finish_commit_retrying(&lock, staged, seen, writes, "board put /a", &|_| {})
        .unwrap_err();
    assert!(matches!(error, WriteError::HeadMoved), "{error}");
    assert_eq!(scenario.head().unwrap().id, moved);
    assert!(!repository.git_dir().join("index.lock").exists());
}

/// Gives a directory back its mode when a test ends, even by a panic, so its
/// temporary directory can be removed.
struct Restored<'a>(&'a std::path::Path);

impl Drop for Restored<'_> {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let restored = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(self.0, restored).unwrap();
    }
}

/// A file written into a directory Board may write in but not read is in
/// place, but its directory cannot be opened to sync it, so a crash could
/// still lose it: the write fails as `put_failed` and says it may be there.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes a directory it then makes unreadable, which the scenario cannot"
)]
fn a_file_whose_directory_cannot_be_synced_is_put_failed_and_may_already_be_in_place() {
    use std::os::unix::fs::PermissionsExt;
    let scenario = identified();
    let repository = scenario.open();
    let directory = scenario.workdir().join("tasks");
    std::fs::create_dir(&directory).unwrap();
    let restored = Restored(&directory);
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o300)).unwrap();
    // A superuser opens any directory, so the case cannot be made as root.
    if std::fs::read_dir(&directory).is_ok() {
        return;
    }
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let mut head = repository.head_executables().unwrap();
    let written = repository.write_file(&lock, "tasks/b.json", b"{}\n", &mut head);
    drop(restored);
    let error = written.unwrap_err();
    assert!(matches!(error, WriteError::Unsynced { .. }), "{error}");
    assert_eq!(error.code(), Code::PutFailed);
    assert!(
        error.to_string().contains("may already be in place"),
        "{error}"
    );
    assert_eq!(std::fs::read(directory.join("b.json")).unwrap(), b"{}\n");
}
