//! The executable bit of each file a sync writes: on disk and in git's index
//! it is the new HEAD's, so the next guarded sync runs
//! (docs/architecture/writes/sync/checkout.md).
#![expect(
    clippy::disallowed_methods,
    reason = "the mode tests change modes as a person does, and run git and the test binary"
)]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Duration;

use super::killing::{child, kill, status};
use super::*;
use crate::write::stop::Stop;
use crate::{BeforePush, Deadline, GIT_DEADLINE, Guard, SyncError, Synced};

const RUN: &str = "bin/run";

/// One file of a commit's tree.
type File<'a> = (&'a str, Item<'a>);

fn commit(repository: &Scenario, files: &[File<'_>]) -> ObjectId {
    let items: Vec<(&[u8], Item<'_>)> = (files.iter())
        .map(|(path, item)| (path.as_bytes(), *item))
        .collect();
    repository.commit_items(&items)
}

/// A remote at a commit of `files` and a clone of it, able to commit.
fn cloned(files: &[File<'_>]) -> (Scenario, Scenario) {
    let remote = Scenario::new();
    commit(&remote, files);
    let clone = Scenario::clone_of(&remote);
    clone.identified();
    assert_eq!(status(&clone), "", "the clone starts clean");
    (remote, clone)
}

/// Commits `files` and one more in `clone`, so its next sync merges.
fn diverge(clone: &Scenario, files: &[File<'_>]) {
    let here = ("here.json", Item::File("{}"));
    let id = commit(clone, &[files, &[here]].concat());
    clone.write(here.0, here.1).track(id);
}

fn guarded(clone: &Scenario) -> Result<Synced, SyncError> {
    let mut guard = Guard {
        branch: "main".to_owned(),
        before_push: &mut |_| BeforePush::Hold,
    };
    let deadline = Deadline::after(GIT_DEADLINE);
    (clone.open()).sync_guarded(false, &mut guard, deadline, Duration::ZERO)
}

fn sync(clone: &Scenario) -> Synced {
    (clone.open())
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap()
}

/// The permission bits of the file at `path` on disk.
fn mode(clone: &Scenario, path: &str) -> u32 {
    let metadata = fs::metadata(clone.workdir().join(path)).unwrap();
    metadata.permissions().mode() & 0o777
}

fn chmod(clone: &Scenario, path: &str, mode: u32) {
    fs::set_permissions(clone.workdir().join(path), Permissions::from_mode(mode)).unwrap();
}

fn git(clone: &Scenario, args: &[&str]) {
    let run = Command::new("git")
        .args(args)
        .current_dir(clone.workdir())
        .status();
    assert!(run.unwrap().success(), "{args:?}");
}

/// Checks that [`RUN`] is executable or not on disk and in the index, that
/// git finds no difference from HEAD, and that a guarded sync runs.
fn assert_runs(clone: &Scenario, executable: bool, case: &str) {
    assert_eq!(status(clone), "", "{case}: git status");
    let indexed = clone.executables().contains(&RUN.to_owned());
    assert_eq!(indexed, executable, "{case}: index");
    let on_disk = mode(clone, RUN) & 0o100 != 0;
    assert_eq!(on_disk, executable, "{case}: disk");
    guarded(clone).unwrap_or_else(|error| panic!("{case}: the next guarded sync: {error}"));
}

/// Each way the remote can change [`RUN`]'s mode: the case, the file before,
/// if there was one, and the file after.
const CHANGES: [(&str, Option<Item<'_>>, Item<'_>); 6] = [
    ("new and executable", None, Item::Executable("1")),
    ("new and plain", None, Item::File("1")),
    (
        "made executable",
        Some(Item::File("1")),
        Item::Executable("1"),
    ),
    (
        "made executable with new content",
        Some(Item::File("0")),
        Item::Executable("1"),
    ),
    ("made plain", Some(Item::Executable("1")), Item::File("1")),
    (
        "made plain with new content",
        Some(Item::Executable("0")),
        Item::File("1"),
    ),
];

/// The tree that holds `run` at [`RUN`], if there is one, and another file.
fn tree(run: Option<Item<'_>>) -> Vec<File<'_>> {
    let mut files = vec![("a.json", Item::File("{}"))];
    files.extend(run.map(|run| (RUN, run)));
    files
}

#[test]
fn a_file_a_sync_writes_has_heads_mode_on_disk_and_in_the_index_and_the_next_guarded_sync_runs() {
    for (change, before, after) in CHANGES {
        for merges in [false, true] {
            let case = format!("{change}, merged: {merges}");
            let (remote, clone) = cloned(&tree(before));
            if merges {
                diverge(&clone, &tree(before));
            }
            commit(&remote, &tree(Some(after)));
            let synced = guarded(&clone).unwrap_or_else(|error| panic!("{case}: {error}"));
            assert_eq!(synced.merged, merges, "{case}");
            assert_runs(&clone, matches!(after, Item::Executable(_)), &case);
        }
    }
}

#[test]
fn a_sync_killed_at_each_write_point_and_run_again_leaves_heads_mode() {
    for stop in Stop::ALL {
        for (change, before, after) in CHANGES {
            // The remote stays, or takes its change back, before the rerun.
            for back in [false, true] {
                let case = format!("{stop:?}, {change}, taken back: {back}");
                let (remote, clone) = cloned(&tree(before));
                commit(&remote, &tree(Some(after)));
                kill(&clone, stop, "sync");
                if back {
                    commit(&remote, &tree(before));
                }
                sync(&clone);
                match if back { before } else { Some(after) } {
                    Some(left) => {
                        assert_runs(&clone, matches!(left, Item::Executable(_)), &case);
                    }
                    None => assert_eq!(status(&clone), "", "{case}"),
                }
            }
        }
    }
}

#[test]
fn an_executable_file_a_killed_sync_removed_comes_back_executable() {
    let held = tree(Some(Item::Executable("1")));
    let (remote, clone) = cloned(&held);
    commit(&remote, &tree(None));
    kill(&clone, Stop::LastFile, "sync");
    assert!(!clone.workdir().join(RUN).exists());
    commit(&remote, &held);
    sync(&clone);
    assert_runs(&clone, true, "removed, then put back");
}

/// A person's uncommitted `chmod` at a file whose content the remote changes
/// stays on disk, and the index holds HEAD's mode, so it still shows as a
/// change that is not staged.
#[test]
fn a_persons_uncommitted_mode_change_outlives_a_sync_that_writes_the_file() {
    for (before, after, theirs, shown) in [
        (Item::File("0"), Item::File("1"), 0o755, false),
        (Item::Executable("0"), Item::Executable("1"), 0o644, true),
    ] {
        let (remote, clone) = cloned(&tree(Some(before)));
        chmod(&clone, RUN, theirs);
        commit(&remote, &tree(Some(after)));
        guarded(&clone).unwrap();
        assert_eq!(fs::read(clone.workdir().join(RUN)).unwrap(), b"1");
        assert_eq!(mode(&clone, RUN), theirs);
        assert_eq!(clone.executables().contains(&RUN.to_owned()), shown);
        assert_eq!(status(&clone), format!(" M {RUN}\n"));
        guarded(&clone).unwrap();
    }
}

#[test]
fn a_mode_change_a_person_staged_is_still_staged_after_a_sync_that_writes_the_file() {
    let (remote, clone) = cloned(&tree(Some(Item::File("0"))));
    chmod(&clone, RUN, 0o755);
    git(&clone, &["add", RUN]);
    commit(&remote, &tree(Some(Item::File("1"))));
    sync(&clone);
    assert_eq!(mode(&clone, RUN), 0o755);
    assert_eq!(status(&clone), format!("M  {RUN}\n"));
}

#[test]
fn a_mode_change_at_a_file_the_sync_does_not_write_stays() {
    let (remote, clone) = cloned(&tree(Some(Item::File("0"))));
    chmod(&clone, RUN, 0o755);
    let other = ("b.json", Item::File("{}"));
    commit(
        &remote,
        &[&tree(Some(Item::File("0")))[..], &[other]].concat(),
    );
    guarded(&clone).unwrap();
    assert_eq!(mode(&clone, RUN), 0o755);
    assert_eq!(status(&clone), format!(" M {RUN}\n"));
}

/// With `core.fileMode` false git does not read a file's mode, and still
/// checks an executable file out as one.
#[test]
fn a_clone_that_ignores_file_modes_holds_heads_mode_in_its_index() {
    for (change, before, after) in CHANGES {
        let (remote, clone) = cloned(&tree(before));
        git(&clone, &["config", "core.fileMode", "false"]);
        commit(&remote, &tree(Some(after)));
        guarded(&clone).unwrap();
        assert_runs(&clone, matches!(after, Item::Executable(_)), change);
    }
}

#[test]
fn a_temporary_file_a_killed_write_left_does_not_decide_the_mode() {
    let (remote, clone) = cloned(&tree(None));
    clone.write("bin/.run.board-tmp", Item::File("half"));
    commit(&remote, &tree(Some(Item::Executable("1"))));
    guarded(&clone).unwrap();
    assert_runs(&clone, true, "a temporary file was left");
}

/// The bit is added for each of the owner, the group and others that may
/// read the file, so a private file stays private.
#[test]
fn a_private_file_made_executable_stays_private() {
    let (remote, clone) = cloned(&tree(Some(Item::File("0"))));
    chmod(&clone, RUN, 0o600);
    commit(&remote, &tree(Some(Item::Executable("1"))));
    guarded(&clone).unwrap();
    assert_eq!(mode(&clone, RUN), 0o700);
    commit(&remote, &tree(Some(Item::File("2"))));
    guarded(&clone).unwrap();
    assert_eq!(mode(&clone, RUN), 0o600);
}

#[test]
fn a_new_file_has_the_mode_the_umask_leaves_it() {
    for (umask, item, expected) in [
        ("022", Item::Executable("1"), 0o755),
        ("027", Item::Executable("1"), 0o750),
        ("077", Item::Executable("1"), 0o700),
        ("027", Item::File("1"), 0o640),
    ] {
        let (remote, clone) = cloned(&tree(None));
        commit(&remote, &tree(Some(item)));
        let mut shell = Command::new("sh");
        (shell.args(["-c", "umask \"$0\" && exec \"$@\"", umask]))
            .arg(std::env::current_exe().unwrap());
        assert!(child(shell, &clone, "sync").status().unwrap().success());
        assert_eq!(mode(&clone, RUN), expected, "umask {umask}");
        assert_runs(&clone, expected & 0o100 != 0, umask);
    }
}
