//! The executable bit of each file a sync or a put writes. A sync gives it
//! the new HEAD's on disk and in git's index, and a put commits it with the
//! one HEAD has, so the next guarded sync runs
//! (docs/architecture/writes/sync/checkout.md, docs/architecture/writes/commit.md).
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
use crate::{BeforePush, Deadline, GIT_DEADLINE, Guard, LOCK_WAIT, SyncError, SyncMode, Synced};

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
    (clone.open()).sync_in(
        SyncMode::Guarded(&mut guard),
        false,
        deadline,
        Duration::ZERO,
    )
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

pub(super) fn git(clone: &Scenario, args: &[&str]) {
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

/// Kills a sync at `stop` for each of [`CHANGES`], with the remote keeping
/// or taking back its change, runs it again, and checks [`RUN`]'s mode.
/// Returns the number of cases it ran.
fn killed_at_and_run_again(stop: Stop) -> usize {
    let mut cases = 0;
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
            cases += 1;
        }
    }
    cases
}

/// The cases [`killed_at_and_run_again`] runs for one stop point.
const CASES: usize = CHANGES.len() * 2;

/// The kill-and-rerun cases run as one test for each stop point, numbered in
/// the order of [`Stop::ALL`]. Each case starts the test binary as a child,
/// so the 84 cases in one test took up to 50 s; seven tests run in parallel.
#[test]
fn the_killed_sync_mode_tests_have_one_part_for_each_stop_point() {
    assert_eq!(Stop::ALL.len(), 7, "add a part for the new stop point");
}

/// Write point 1, [`Stop::Record`].
#[test]
fn a_sync_killed_at_write_point_1_and_run_again_leaves_heads_mode() {
    assert_eq!(killed_at_and_run_again(Stop::ALL[0]), CASES);
}

/// Write point 2, [`Stop::FirstFile`].
#[test]
fn a_sync_killed_at_write_point_2_and_run_again_leaves_heads_mode() {
    assert_eq!(killed_at_and_run_again(Stop::ALL[1]), CASES);
}

/// Write point 3, [`Stop::LastFile`].
#[test]
fn a_sync_killed_at_write_point_3_and_run_again_leaves_heads_mode() {
    assert_eq!(killed_at_and_run_again(Stop::ALL[2]), CASES);
}

/// Write point 4, [`Stop::IndexLock`].
#[test]
fn a_sync_killed_at_write_point_4_and_run_again_leaves_heads_mode() {
    assert_eq!(killed_at_and_run_again(Stop::ALL[3]), CASES);
}

/// Write point 5, [`Stop::BranchLock`].
#[test]
fn a_sync_killed_at_write_point_5_and_run_again_leaves_heads_mode() {
    assert_eq!(killed_at_and_run_again(Stop::ALL[4]), CASES);
}

/// Write point 6, [`Stop::IndexRenamed`].
#[test]
fn a_sync_killed_at_write_point_6_and_run_again_leaves_heads_mode() {
    assert_eq!(killed_at_and_run_again(Stop::ALL[5]), CASES);
}

/// Write point 7, [`Stop::BranchMoved`].
#[test]
fn a_sync_killed_at_write_point_7_and_run_again_leaves_heads_mode() {
    assert_eq!(killed_at_and_run_again(Stop::ALL[6]), CASES);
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

/// A put of `bytes` at each of `paths`, or a removal where there are none,
/// committed as one commit.
fn put(clone: &Scenario, writes: &[(&str, Option<&[u8]>)]) {
    let repository = clone.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let staged = repository.stage_commit(&lock, writes, "board put").unwrap();
    let mut head = repository.head_executables().unwrap();
    for (path, bytes) in writes {
        match bytes {
            Some(bytes) => (repository.write_file(&lock, path, bytes, &mut head)).unwrap(),
            None => repository.remove_file(&lock, path).unwrap(),
        }
    }
    repository.finish_commit(&lock, staged.unwrap()).unwrap();
}

/// The mode, as git prints it, that HEAD holds [`RUN`] with.
fn committed(clone: &Scenario) -> String {
    let output = Command::new("git")
        .args(["ls-tree", "HEAD", RUN])
        .current_dir(clone.workdir())
        .output()
        .unwrap();
    let listed = String::from_utf8(output.stdout).unwrap();
    listed.split(' ').next().unwrap().to_owned()
}

#[test]
fn a_put_commits_heads_mode_and_a_new_file_as_plain_and_the_next_guarded_sync_runs() {
    for (case, before, executable) in [
        ("executable", Some(Item::Executable("0")), true),
        ("plain", Some(Item::File("0")), false),
        ("new", None, false),
    ] {
        let (_remote, clone) = cloned(&tree(before));
        put(&clone, &[("a.json", Some(b"1")), (RUN, Some(b"1"))]);
        assert_eq!(clone.head().unwrap().files[RUN], b"1", "{case}");
        let expected = if executable { "100755" } else { "100644" };
        assert_eq!(committed(&clone), expected, "{case}");
        assert_runs(&clone, executable, case);
    }
}

/// HEAD holds an executable file that a person removed with `rm` or `git rm`.
/// The put gives it HEAD's bit in the commit, in the index and on disk, and a
/// second clone that syncs the commit holds it as executable too.
#[test]
fn a_put_of_an_executable_file_missing_on_disk_writes_it_as_executable_for_every_clone() {
    for staged in [false, true] {
        let case = if staged { "git rm" } else { "rm" };
        let (remote, clone) = cloned(&tree(Some(Item::Executable("0"))));
        remote.accepting_pushes();
        let second = Scenario::clone_of(&remote);
        if staged {
            git(&clone, &["rm", "--quiet", RUN]);
        } else {
            fs::remove_file(clone.workdir().join(RUN)).unwrap();
        }
        assert!(!clone.workdir().join(RUN).exists(), "{case}");

        put(&clone, &[(RUN, Some(b"1"))]);
        assert_eq!(committed(&clone), "100755", "{case}");
        assert_runs(&clone, true, case);

        let mut guard = Guard {
            branch: "main".to_owned(),
            before_push: &mut |_| BeforePush::Push,
        };
        let deadline = Deadline::after(GIT_DEADLINE);
        let synced = (clone.open()).sync_in(
            SyncMode::Guarded(&mut guard),
            true,
            deadline,
            Duration::ZERO,
        );
        assert!(synced.unwrap().pushed, "{case}");
        guarded(&second).unwrap();
        assert_eq!(fs::read(second.workdir().join(RUN)).unwrap(), b"1");
        assert_eq!(committed(&second), "100755", "{case}");
        assert_runs(&second, true, case);
    }
}

/// The index lost the file and HEAD still holds it, as after `git rm
/// --cached`, so the put adds the index entry with HEAD's bit.
#[test]
fn a_put_of_an_executable_file_the_index_lost_adds_it_as_executable() {
    let (_remote, clone) = cloned(&tree(Some(Item::Executable("0"))));
    git(&clone, &["rm", "--quiet", "--cached", RUN]);
    put(&clone, &[(RUN, Some(b"1"))]);
    assert_eq!(committed(&clone), "100755");
    assert_runs(&clone, true, "removed from the index");
}

#[test]
fn a_file_put_again_after_its_removal_was_committed_is_plain() {
    let (_remote, clone) = cloned(&tree(Some(Item::Executable("0"))));
    put(&clone, &[(RUN, None)]);
    put(&clone, &[(RUN, Some(b"1"))]);
    assert_eq!(committed(&clone), "100644");
    assert_runs(&clone, false, "removed, then put");
}

/// The commit has HEAD's bit, and a person's `chmod` stays uncommitted: not
/// staged where they ran `chmod` alone, staged where they ran `git add` too.
#[test]
fn a_put_never_commits_a_persons_uncommitted_mode_change() {
    for (before, theirs, kept) in [
        (Item::File("0"), 0o755, "100644"),
        (Item::Executable("0"), 0o644, "100755"),
    ] {
        for (staged, shown) in [(false, " M"), (true, "M ")] {
            let (_remote, clone) = cloned(&tree(Some(before)));
            chmod(&clone, RUN, theirs);
            if staged {
                git(&clone, &["add", RUN]);
            }
            put(&clone, &[(RUN, Some(b"1"))]);
            assert_eq!(committed(&clone), kept);
            assert_eq!(mode(&clone, RUN), theirs);
            assert_eq!(status(&clone), format!("{shown} {RUN}\n"), "{theirs:o}");
        }
    }
}

/// HEAD holds a symlink or a submodule where the put writes a file. The put
/// commits a plain file there.
#[test]
fn a_put_over_a_symlink_or_a_submodule_in_head_commits_a_plain_file() {
    for before in [Item::Symlink("a.json"), Item::Submodule] {
        let scenario = Scenario::new();
        commit(&scenario, &tree(Some(before)));
        scenario.identified();
        put(&scenario, &[(RUN, Some(b"1"))]);
        assert_eq!(committed(&scenario), "100644");
    }
}

/// HEAD moved to a commit that changes the file's mode alone, so the put
/// stages again and takes the mode of the commit it is built on.
#[test]
fn a_put_staged_again_on_a_moved_head_commits_the_new_heads_mode() {
    let (_remote, clone) = cloned(&tree(Some(Item::File("0"))));
    let repository = clone.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    let writes: &[(&str, Option<&[u8]>)] = &[(RUN, Some(b"1"))];
    let seen = clone.head().map(|head| head.id);
    let staged = repository.stage_commit(&lock, writes, "board put").unwrap();
    commit(&clone, &tree(Some(Item::Executable("0"))));
    repository
        .finish_commit_retrying(&lock, staged.unwrap(), seen, writes, "board put", &|_| {})
        .unwrap()
        .unwrap();
    assert_eq!(committed(&clone), "100755");
}

/// HEAD holds `missing`, which is not on the disk, and a put writes a file
/// at `path`. The index then equals HEAD, so git shows no change and the next
/// guarded sync runs.
fn assert_put_leaves_the_index_at_head(missing: File<'_>, path: &str) {
    let (_remote, clone) = cloned(&tree(None));
    let id = commit(&clone, &[&tree(None)[..], &[missing]].concat());
    clone.track(id);
    assert!(!clone.workdir().join(RUN).exists());
    put(&clone, &[(path, Some(b"1"))]);
    assert_eq!(clone.head().unwrap().files[path], b"1");
    assert_eq!(status(&clone), "", "git status");
    guarded(&clone).unwrap_or_else(|error| panic!("the next guarded sync: {error}"));
}

#[test]
fn a_put_over_a_symlink_missing_on_disk_leaves_the_index_at_head() {
    assert_put_leaves_the_index_at_head((RUN, Item::Symlink("../a.json")), RUN);
}

#[test]
fn a_put_over_a_submodule_missing_on_disk_leaves_the_index_at_head() {
    assert_put_leaves_the_index_at_head((RUN, Item::Submodule), RUN);
}

#[test]
fn a_put_over_a_folder_missing_on_disk_leaves_the_index_at_head() {
    assert_put_leaves_the_index_at_head(("bin/run/x.sh", Item::Executable("0")), RUN);
}

#[test]
fn a_put_below_a_file_missing_on_disk_leaves_the_index_at_head() {
    assert_put_leaves_the_index_at_head((RUN, Item::File("0")), "bin/run/inner.sh");
}
