//! Syncing clones of one remote.

use board_model::{Code, Fields, LogicalPath, ObjectId};
use board_scenario::{Item, Scenario};
use board_tree::{ATTEMPTS, Synced};

use crate::sync::SyncError;
use crate::tests::{PROJECT_SCHEMA, TASK_SCHEMA, open};

const CONFIG: &str = r#"{"$type": "board/config/v1"}"#;
const PROJECT: &str = r#"{"$type": "lr/project/v1"}"#;

/// The files every commit on the remote holds.
const BASE: [(&str, &str); 4] = [
    (".board/board.json", CONFIG),
    (".board/types/lr/task/v1.schema.json", TASK_SCHEMA),
    (".board/types/lr/project/v1.schema.json", PROJECT_SCHEMA),
    ("projects/p.json", PROJECT),
];

/// A remote holding the test board in one commit, which accepts pushes.
fn remote() -> Scenario {
    let remote = Scenario::new();
    remote.commit(&BASE);
    remote.accepting_pushes();
    remote
}

/// A commit on `remote` of the base files and `extra`, as another clone
/// pushing would make.
fn remote_commit(remote: &Scenario, extra: &[(&str, &str)]) -> ObjectId {
    let files: Vec<(&str, &str)> = BASE.iter().chain(extra).copied().collect();
    remote.commit(&files)
}

/// A clone of `remote` with an identity to commit as. Each clone commits
/// as someone else, so two puts of one record in one second differ.
fn clone(remote: &Scenario) -> Scenario {
    static CLONES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = CLONES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let clone = Scenario::clone_of(remote);
    clone.write(
        ".git/config",
        Item::Appended(&format!(
            "[user]\n\tname = Board Test {number}\n\temail = board@example.com\n"
        )),
    );
    clone
}

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

/// Puts a project record at `at` in `scenario`'s board and returns its
/// commit.
fn put(scenario: &Scenario, at: &str) -> ObjectId {
    open(scenario)
        .put(&path(at), crate::Expect::Absent, PROJECT.as_bytes())
        .unwrap()
        .commit
        .unwrap()
}

fn sync(scenario: &Scenario, push: bool) -> Result<Synced, SyncError> {
    open(scenario).sync(push, board_tree::GIT_DEADLINE)
}

fn refused(scenario: &Scenario, push: bool) -> (Code, String) {
    let error = sync(scenario, push).unwrap_err();
    (error.code(), error.to_string())
}

#[test]
fn two_clones_that_each_put_a_record_both_hold_both_after_syncing() {
    let remote = remote();
    let (a, b) = (clone(&remote), clone(&remote));
    let from_a = put(&a, "/projects/a");
    let from_b = put(&b, "/projects/b");
    let synced_a = sync(&a, true).unwrap();
    assert_eq!(synced_a.new, from_a);
    assert!(!synced_a.merged && synced_a.pushed, "{synced_a:?}");
    assert_eq!(remote.head().unwrap().id, from_a);
    let synced_b = sync(&b, true).unwrap();
    assert!(
        synced_b.merged && synced_b.conflicts.is_empty(),
        "{synced_b:?}"
    );
    let merged = synced_b.new;
    assert_eq!((synced_b.fetched, synced_b.old), (from_a, Some(from_b)));
    assert!(synced_b.pushed, "{synced_b:?}");
    let head = b.head().unwrap();
    assert_eq!((head.id, head.parents), (merged, vec![from_b, from_a]));
    assert!(
        head.message.starts_with("board sync: merge"),
        "{}",
        head.message
    );
    assert!(
        head.files.contains_key("projects/a.json") && head.files.contains_key("projects/b.json")
    );
    assert!(b.history().iter().any(|(id, _)| *id == from_b));
    assert_eq!(remote.head().unwrap().id, merged);
    let synced_a = sync(&a, true).unwrap();
    assert_eq!(
        (synced_a.old, synced_a.new, synced_a.pushed, synced_a.merged),
        (Some(from_a), merged, false, false)
    );
    assert_eq!(
        std::fs::read(a.workdir().join("projects/b.json")).unwrap(),
        std::fs::read(b.workdir().join("projects/b.json")).unwrap()
    );
    assert_eq!(
        a.index().get("projects/b.json"),
        b.index().get("projects/b.json")
    );
}

#[test]
fn a_record_whose_bytes_the_remote_already_holds_merges_without_a_conflict() {
    let remote = remote();
    let (a, b) = (clone(&remote), clone(&remote));
    put(&a, "/projects/same");
    let from_b = put(&b, "/projects/same");
    sync(&a, true).unwrap();
    let synced = sync(&b, true).unwrap();
    assert!(synced.conflicts.is_empty(), "{synced:?}");
    assert_eq!(b.head().unwrap().parents, [from_b, synced.fetched]);
    assert_eq!(
        b.head().unwrap().files["projects/same.json"],
        a.head().unwrap().files["projects/same.json"]
    );
}

#[test]
fn a_sync_without_push_moves_head_and_pushes_nothing() {
    let remote = remote();
    let a = clone(&remote);
    let moved = remote_commit(&remote, &[("projects/r.json", PROJECT)]);
    let from_a = put(&a, "/projects/a");
    let synced = sync(&a, false).unwrap();
    assert_eq!(
        (synced.fetched, synced.old, synced.pushed),
        (moved, Some(from_a), false)
    );
    assert_eq!(a.head().unwrap().parents, [from_a, moved]);
    assert_eq!(remote.head().unwrap().id, moved);
    assert!(a.workdir().join("projects/r.json").exists());
    let again = sync(&a, false).unwrap();
    assert_eq!(
        (again.old, again.new, again.merged),
        (Some(synced.new), synced.new, false)
    );
}

#[test]
fn a_file_changed_here_and_on_the_remote_takes_the_remotes_version_and_records_the_conflict() {
    let remote = remote();
    let a = clone(&remote);
    let b = clone(&remote);
    let from_a = put(&a, "/projects/a");
    let theirs = r#"{"$type": "lr/project/v1", "x": 1}"#;
    let from_remote = remote_commit(&remote, &[("projects/a.json", theirs)]);
    let synced = sync(&a, true).unwrap();
    assert!(synced.merged && synced.pushed, "{synced:?}");
    assert_eq!(synced.conflicts.len(), 1, "{synced:?}");
    assert_eq!(synced.conflicts[0].path, "projects/a.json");
    let head = a.head().unwrap();
    assert_eq!(head.parents, [from_a, from_remote]);
    assert_eq!(head.files["projects/a.json"], theirs.as_bytes());
    assert_eq!(
        head.files
            .keys()
            .filter(|path| path.starts_with("conflicts/"))
            .count(),
        1
    );
    put(&b, "/projects/b");
    assert!(sync(&b, true).unwrap().pushed);
}

#[test]
fn a_file_edited_here_that_the_remote_changed_stops_the_sync_before_it_writes() {
    let remote = remote();
    let a = clone(&remote);
    let before = a.head().unwrap().id;
    remote_commit(
        &remote,
        &[("projects/p.json", r#"{"$type": "lr/project/v1", "x": 1}"#)],
    );
    a.write("projects/p.json", Item::File("edited"));
    let (code, message) = refused(&a, true);
    assert_eq!(code, Code::SyncEdited);
    assert_eq!(
        message,
        "projects/p.json is edited here and changed on the remote"
    );
    assert_eq!(a.head().unwrap().id, before);
    assert_eq!(
        std::fs::read_to_string(a.workdir().join("projects/p.json")).unwrap(),
        "edited"
    );
}

#[test]
fn a_branch_without_an_upstream_is_refused() {
    let remote = remote();
    let a = clone(&remote);
    a.write(
        ".git/config",
        Item::Appended("[branch \"main\"]\n\tremote = \n"),
    );
    let (code, message) = refused(&a, true);
    assert_eq!(
        (code, message.as_str()),
        (Code::SyncNoRemote, "main follows no remote branch")
    );
}

#[test]
fn a_remote_git_cannot_reach_fails_the_sync_with_gits_stderr() {
    let remote = remote();
    let a = clone(&remote);
    a.unreachable_origin();
    let error = sync(&a, true).unwrap_err();
    assert_eq!(error.code(), Code::SyncFailed);
    assert!(
        error
            .to_string()
            .starts_with("git could not fetch origin (exit status"),
        "{error}"
    );
    let stderr = String::from_utf8(error.refusal().stderr.unwrap().into_vec()).unwrap();
    assert!(stderr.contains("/nowhere/at/all"), "{stderr}");
}

#[test]
fn a_remote_that_refuses_every_push_gives_up_after_three_and_keeps_the_commits() {
    let remote = remote();
    remote.write(
        ".git/hooks/pre-receive",
        Item::Executable("#!/bin/sh\nexit 1\n"),
    );
    let a = clone(&remote);
    let from_a = put(&a, "/projects/a");
    let (code, message) = refused(&a, true);
    assert_eq!(code, Code::SyncGaveUp);
    assert_eq!(
        message,
        format!(
            "the remote refused the push {ATTEMPTS} times, the last time with [remote rejected] (pre-receive hook declined)"
        )
    );
    assert_eq!(a.head().unwrap().id, from_a);
    let synced = sync(&a, false).unwrap();
    assert_eq!(
        (synced.new, synced.pushed, synced.attempts),
        (from_a, false, 1)
    );
}

/// Makes `notes` in `clone` a symlink to `outside`, a directory outside the
/// clone, when `linked`, and a directory holding `kept.txt` otherwise.
fn notes(clone: &Scenario, outside: &Scenario, linked: bool) {
    if linked {
        if clone.workdir().join("notes").exists() {
            clone.write("notes", Item::Deleted);
        }
        clone.write("notes", Item::Symlink(outside.workdir().to_str().unwrap()));
    } else {
        clone.write("notes/kept.txt", Item::File("kept"));
    }
}

#[test]
fn a_file_the_remote_adds_beneath_a_symlinked_directory_stops_the_sync_and_one_beneath_a_directory_is_admitted()
 {
    for linked in [true, false] {
        let remote = remote();
        let a = clone(&remote);
        let outside = Scenario::new();
        notes(&a, &outside, linked);
        let before = a.head().unwrap().id;
        remote_commit(&remote, &[("notes/n.json", PROJECT)]);
        if linked {
            let (code, message) = refused(&a, true);
            assert_eq!(code, Code::PutSymlink);
            assert_eq!(
                message,
                "notes/n.json cannot be written: notes is a symlink"
            );
            assert_eq!(a.head().unwrap().id, before);
            assert!(!outside.workdir().join("n.json").exists());
        } else {
            sync(&a, true).unwrap();
            assert_eq!(
                std::fs::read_to_string(a.workdir().join("notes/n.json")).unwrap(),
                PROJECT
            );
        }
    }
}

#[test]
fn a_file_the_remote_turns_into_a_directory_is_replaced_and_a_symlinked_directory_is_refused() {
    for linked in [true, false] {
        let remote = remote();
        remote_commit(&remote, &[("notes", "plain")]);
        let a = clone(&remote);
        let outside = Scenario::new();
        if linked {
            notes(&a, &outside, true);
        }
        remote_commit(&remote, &[("notes/n.json", PROJECT)]);
        if linked {
            let (code, _) = refused(&a, true);
            assert_eq!(code, Code::PutSymlink);
            assert!(!outside.workdir().join("n.json").exists());
        } else {
            sync(&a, true).unwrap();
            assert_eq!(
                std::fs::read_to_string(a.workdir().join("notes/n.json")).unwrap(),
                PROJECT
            );
        }
    }
}

#[test]
fn a_file_the_remote_removes_beneath_a_symlinked_directory_stops_the_sync_and_one_beneath_a_directory_is_admitted()
 {
    for linked in [true, false] {
        let remote = remote();
        remote_commit(&remote, &[("notes/n.json", PROJECT)]);
        let a = clone(&remote);
        let outside = Scenario::new();
        outside.write("n.json", Item::File(PROJECT));
        notes(&a, &outside, linked);
        remote_commit(&remote, &[]);
        if linked {
            let (code, message) = refused(&a, true);
            assert_eq!(code, Code::PutSymlink);
            assert_eq!(
                message,
                "notes/n.json cannot be written: notes is a symlink"
            );
            assert!(outside.workdir().join("n.json").exists());
        } else {
            sync(&a, true).unwrap();
            assert!(!a.workdir().join("notes/n.json").exists());
        }
    }
}

#[test]
fn a_sync_beside_a_symlink_at_a_files_temporary_path_writes_the_file_and_leaves_the_symlinks_target_alone()
 {
    for planted in [true, false] {
        let remote = remote();
        let a = clone(&remote);
        let outside = Scenario::new();
        outside.write("victim.txt", Item::File("kept"));
        let victim = outside.workdir().join("victim.txt");
        if planted {
            a.write(
                "notes/.n.json.board-tmp",
                Item::Symlink(victim.to_str().unwrap()),
            );
        }
        remote_commit(&remote, &[("notes/n.json", PROJECT)]);
        sync(&a, true).unwrap();
        assert_eq!(
            std::fs::read_to_string(a.workdir().join("notes/n.json")).unwrap(),
            PROJECT
        );
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "kept");
    }
}

#[test]
fn a_file_the_remote_changes_that_is_a_symlink_on_disk_stops_the_sync_and_one_that_is_a_file_is_admitted()
 {
    for linked in [true, false] {
        let remote = remote();
        remote_commit(&remote, &[("notes/n.json", PROJECT)]);
        let a = clone(&remote);
        let outside = Scenario::new();
        outside.write("victim.json", Item::File(PROJECT));
        let victim = outside.workdir().join("victim.json");
        if linked {
            a.write("notes/n.json", Item::Deleted);
            a.write("notes/n.json", Item::Symlink(victim.to_str().unwrap()));
        }
        let changed = r#"{"$type": "lr/project/v1", "title": "changed"}"#;
        remote_commit(&remote, &[("notes/n.json", changed)]);
        if linked {
            let (code, message) = refused(&a, true);
            assert_eq!(code, Code::PutSymlink);
            assert_eq!(
                message,
                "notes/n.json cannot be written: notes/n.json is a symlink"
            );
            assert_eq!(std::fs::read_to_string(&victim).unwrap(), PROJECT);
        } else {
            sync(&a, true).unwrap();
            assert_eq!(
                std::fs::read_to_string(a.workdir().join("notes/n.json")).unwrap(),
                changed
            );
        }
    }
}

/// A sync holds no lock across its fetch: `clone`'s fetch stops at a
/// stand-in for ssh that writes `.git/delayed-ssh.started` and waits for
/// `.git/delayed-ssh.release`. Returns once a sync can be started.
fn holding_fetch(clone: &Scenario) {
    clone.delayed_origin(0);
    clone.write(
        ".git/delayed-ssh",
        Item::Executable(
            "#!/bin/sh\ntouch \"$0.started\"\nwhile [ ! -e \"$0.release\" ]; do sleep 0.05; done\n\
             for last; do :; done\nexec sh -c \"$last\"\n",
        ),
    );
}

/// Starts a sync of `clone` on another thread and waits until its fetch is
/// held open.
fn syncing_in_background(
    clone: &Scenario,
    push: bool,
) -> std::thread::JoinHandle<Result<Synced, SyncError>> {
    let dir = clone.workdir().to_path_buf();
    let started = dir.join(".git/delayed-ssh.started");
    let handle = std::thread::spawn(move || {
        let mut board = crate::Board::open(&dir, None).unwrap();
        board.built_by("test");
        board.sync(push, board_tree::GIT_DEADLINE)
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !started.exists() {
        assert!(std::time::Instant::now() < until, "the fetch never began");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    handle
}

fn release(clone: &Scenario) {
    clone.write(".git/delayed-ssh.release", Item::File(""));
}

#[test]
fn a_put_finishes_within_a_second_while_a_fetch_is_held_open_and_the_sync_keeps_it() {
    let remote = remote();
    let a = clone(&remote);
    remote_commit(&remote, &[("projects/r.json", PROJECT)]);
    holding_fetch(&a);
    let syncing = syncing_in_background(&a, true);
    let started = std::time::Instant::now();
    let made = put(&a, "/projects/during");
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
    release(&a);
    let synced = syncing.join().unwrap().unwrap();
    assert!(synced.pushed, "{synced:?}");
    assert_eq!(synced.old, Some(made));
    let head = a.head().unwrap();
    assert!(
        head.files.contains_key("projects/during.json")
            && head.files.contains_key("projects/r.json")
    );
    assert_eq!(remote.head().unwrap().id, synced.new);
}

#[test]
fn a_second_sync_while_one_runs_exits_at_once_and_one_after_it_is_admitted() {
    let remote = remote();
    let a = clone(&remote);
    holding_fetch(&a);
    let syncing = syncing_in_background(&a, false);
    let started = std::time::Instant::now();
    let (code, message) = refused(&a, false);
    let took = started.elapsed();
    assert_eq!(code, Code::SyncBusy);
    assert!(message.contains("sync.lock"), "{message}");
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
    release(&a);
    syncing.join().unwrap().unwrap();
    assert!(sync(&a, false).is_ok());
}

#[test]
fn a_rejected_push_fetches_again_and_the_second_push_succeeds() {
    let remote = remote();
    let refusal = remote.workdir().join("refused-once");
    remote.write(
        ".git/hooks/pre-receive",
        Item::Executable(&format!(
            "#!/bin/sh\n[ -e '{0}' ] && exit 0\ntouch '{0}'\nexit 1\n",
            refusal.display()
        )),
    );
    let a = clone(&remote);
    let made = put(&a, "/projects/a");
    let synced = sync(&a, true).unwrap();
    assert_eq!((synced.pushed, synced.attempts), (true, 2));
    assert_eq!(synced.new, made);
    assert_eq!(remote.head().unwrap().id, made);
}

/// A file edited during the push is not the sync's to keep: the push
/// comes after the working tree moved, so the edit stays beside the new
/// HEAD.
#[test]
fn a_file_edited_during_the_push_stays_as_edited() {
    let remote = remote();
    let a = clone(&remote);
    put(&a, "/projects/a");
    remote_commit(
        &remote,
        &[("projects/p.json", r#"{"$type": "lr/project/v1", "x": 1}"#)],
    );
    a.write(
        ".git/config",
        Item::Appended("[core]\n\thooksPath = .git/hooks\n"),
    )
    .write(
        ".git/hooks/pre-push",
        Item::Executable("#!/bin/sh\nprintf '%s' 'edited' > projects/p.json\n"),
    );
    let synced = sync(&a, true).unwrap();
    assert!(synced.pushed && synced.kept.is_empty(), "{synced:?}");
    assert_eq!(
        std::fs::read_to_string(a.workdir().join("projects/p.json")).unwrap(),
        "edited"
    );
}

/// A file the remote added that is edited after the sync compared it and
/// before it writes it is kept as edited. The edit is made while the sync
/// is held at an earlier file: a FIFO stands where its temporary file goes,
/// so opening it for writing waits for this test to read it.
#[test]
fn a_file_edited_inside_the_integrate_step_is_kept_and_reported() {
    let remote = remote();
    let a = clone(&remote);
    remote_commit(
        &remote,
        &[("projects/a.json", PROJECT), ("projects/z.json", PROJECT)],
    );
    a.write("projects/.a.json.board-tmp", Item::Fifo);
    let dir = a.workdir().to_path_buf();
    let syncing = std::thread::spawn({
        let dir = dir.clone();
        move || {
            let mut board = crate::Board::open(&dir, None).unwrap();
            board.built_by("test");
            board.sync(false, board_tree::GIT_DEADLINE)
        }
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !dir.join(".git/index.lock").exists() {
        assert!(std::time::Instant::now() < until, "the sync never began");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    a.write("projects/z.json", Item::File("edited"));
    release_writer(&dir.join("projects/.a.json.board-tmp"));
    let synced = finished(syncing).unwrap();
    assert_eq!(synced.kept, [Fields::at(&path("/projects/z"))]);
    assert_eq!(
        std::fs::read_to_string(dir.join("projects/z.json")).unwrap(),
        "edited"
    );
    assert_eq!(a.index()["projects/z.json"], a.blob(PROJECT));
    assert_eq!(a.head().unwrap().id, synced.new);
}

#[test]
fn a_second_sync_waits_for_the_first_within_its_wait_and_is_refused_busy_after_it() {
    let remote = remote();
    let a = clone(&remote);
    holding_fetch(&a);
    let syncing = syncing_in_background(&a, false);
    let dir = a.workdir().to_path_buf();
    let waiting = |wait| {
        let started = std::time::Instant::now();
        let mut board = crate::Board::open(&dir, None).unwrap();
        board.built_by("test");
        let result = board.sync_waiting(false, board_tree::GIT_DEADLINE, wait);
        (result, started.elapsed())
    };
    let (refused, took) = waiting(std::time::Duration::from_millis(300));
    assert_eq!(refused.unwrap_err().code(), Code::SyncBusy);
    assert!(took >= std::time::Duration::from_millis(300), "{took:?}");
    std::thread::scope(|scope| {
        let admitted = scope.spawn(|| waiting(std::time::Duration::from_secs(10)).0);
        std::thread::sleep(std::time::Duration::from_millis(200));
        release(&a);
        assert!(admitted.join().unwrap().is_ok());
    });
    syncing.join().unwrap().unwrap();
}

/// The commit on the remote with `subject`, which must be there once.
fn once(remote: &Scenario, subject: &str) -> String {
    let found: Vec<_> = remote
        .history()
        .into_iter()
        .filter(|(_, got)| got == subject)
        .collect();
    assert_eq!(found.len(), 1, "{subject}: {found:?}");
    found[0].0.to_string()
}

/// Every put in `made` is on the remote once, under the commit id it had
/// here: a merge never rewrites a local commit.
fn assert_each_landed_once(remote: &Scenario, made: &[(&str, ObjectId)]) {
    for (at, original) in made {
        let landed = once(remote, &format!("board put {at}"));
        assert_eq!(landed, original.to_string(), "{at}");
    }
}

/// A hook of `clone` that runs just before its push connects, writes
/// `.git/pre-push.started`, and waits for `.git/pre-push.release`.
fn holding_push(clone: &Scenario) {
    clone
        .write(
            ".git/config",
            Item::Appended("[core]\n\thooksPath = .git/hooks\n"),
        )
        .write(
            ".git/hooks/pre-push",
            Item::Executable(
                "#!/bin/sh\ntouch .git/pre-push.started\n\
                 while [ ! -e .git/pre-push.release ]; do sleep 0.05; done\n",
            ),
        );
}

/// How long a test waits on a seam before it fails: a seam that never
/// opens means a broken test, which should fail and not hang the suite.
const SEAM_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Opens the read end of the FIFO at `fifo`, which the sync's writer is
/// blocked opening, and reads what it writes to its end. Panics when no
/// writer comes within `SEAM_WAIT`.
fn release_writer(fifo: &std::path::Path) {
    let (done, finished) = std::sync::mpsc::channel();
    let fifo = fifo.to_path_buf();
    // The open waits for a writer, so it runs where a timeout can abandon it.
    std::thread::spawn(move || {
        let mut sink = Vec::new();
        let read = std::fs::File::open(&fifo)
            .and_then(|mut file| std::io::Read::read_to_end(&mut file, &mut sink));
        let _ = done.send(read.map(|_| ()));
    });
    finished
        .recv_timeout(SEAM_WAIT)
        .expect("the sync never opened the FIFO to write")
        .unwrap();
}

/// The result of the sync on `syncing`, waiting at most `SEAM_WAIT` for it.
fn finished(
    syncing: std::thread::JoinHandle<Result<Synced, SyncError>>,
) -> Result<Synced, SyncError> {
    let until = std::time::Instant::now() + SEAM_WAIT;
    while !syncing.is_finished() {
        assert!(std::time::Instant::now() < until, "the sync never finished");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    syncing.join().unwrap()
}

/// Lets the first fetch of a sync through and holds the second, which
/// touches `.git/delayed-ssh.started` and waits for `.git/delayed-ssh.release`.
fn holding_second_fetch(clone: &Scenario) {
    clone.delayed_origin(0);
    clone.write(
        ".git/delayed-ssh",
        Item::Executable(
            "#!/bin/sh\nfor last; do :; done\n\
             case \"$last\" in *upload-pack*) \
             if [ -e \"$0.first\" ]; then touch \"$0.started\"; \
             while [ ! -e \"$0.release\" ]; do sleep 0.05; done; \
             else touch \"$0.first\"; fi;; esac\nexec sh -c \"$last\"\n",
        ),
    );
}

fn wait_for(file: &std::path::Path) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !file.exists() {
        assert!(
            std::time::Instant::now() < until,
            "{} never came",
            file.display()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn syncing_pushing(clone: &Scenario) -> std::thread::JoinHandle<Result<Synced, SyncError>> {
    syncing_pushing_to(clone.workdir(), true)
}

fn syncing_pushing_to(
    dir: &std::path::Path,
    push: bool,
) -> std::thread::JoinHandle<Result<Synced, SyncError>> {
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        let mut board = crate::Board::open(&dir, None).unwrap();
        board.built_by("test");
        board.sync(push, board_tree::GIT_DEADLINE)
    })
}

/// The remote moves, and a put lands, after integrate merged the remote's
/// commits and before the push: the push is refused, the second round
/// merges the remote again, and each put lands once under its own commit.
#[test]
fn a_remote_that_moves_and_a_put_that_lands_between_integrate_and_push_each_land_once() {
    let remote = remote();
    let a = clone(&remote);
    let first = put(&a, "/projects/one");
    let second = put(&a, "/projects/two");
    remote_commit(&remote, &[("projects/r1.json", PROJECT)]);
    holding_push(&a);
    let syncing = syncing_pushing(&a);
    wait_for(&a.workdir().join(".git/pre-push.started"));
    remote_commit(
        &remote,
        &[("projects/r1.json", PROJECT), ("projects/r2.json", PROJECT)],
    );
    let between = put(&a, "/projects/between");
    a.write(".git/pre-push.release", Item::File(""));
    let synced = syncing.join().unwrap().unwrap();
    assert_eq!((synced.pushed, synced.attempts), (true, 2), "{synced:?}");
    assert_each_landed_once(
        &remote,
        &[
            ("/projects/one", first),
            ("/projects/two", second),
            ("/projects/between", between),
        ],
    );
    assert_eq!(remote.head().unwrap().id, synced.new);
    assert_eq!(a.head().unwrap().id, synced.new);
    assert_eq!(synced.old, Some(second));
}

/// A put lands after a push was refused and while the next round's fetch is
/// held, and the remote moved too: the second round merges the remote's
/// new commit and the push carries the new put with the first round's commit.
#[test]
fn a_put_between_rounds_is_pushed_with_the_first_rounds_commits_and_lands_once() {
    let remote = remote();
    let refusal = remote.workdir().join("refused-once");
    remote.write(
        ".git/hooks/pre-receive",
        Item::Executable(&format!(
            "#!/bin/sh\n[ -e '{0}' ] && exit 0\ntouch '{0}'\nexit 1\n",
            refusal.display()
        )),
    );
    let a = clone(&remote);
    let first = put(&a, "/projects/one");
    remote_commit(&remote, &[("projects/r1.json", PROJECT)]);
    let hold = a.workdir().join(".git/delayed-ssh.hold");
    a.delayed_origin(0);
    a.write(
        ".git/delayed-ssh",
        Item::Executable(&format!(
            "#!/bin/sh\nfor last; do :; done\n\
             case \"$last\" in *upload-pack*) if [ -e '{0}' ]; then touch \"$0.started\"; \
             while [ -e '{0}' ]; do sleep 0.05; done; fi;; esac\nexec sh -c \"$last\"\n",
            hold.display()
        )),
    )
    .write(
        ".git/config",
        Item::Appended("[core]\n\thooksPath = .git/hooks\n"),
    )
    .write(
        ".git/hooks/pre-push",
        Item::Executable(&format!("#!/bin/sh\ntouch '{}'\n", hold.display())),
    );
    let syncing = syncing_pushing(&a);
    wait_for(&a.workdir().join(".git/delayed-ssh.started"));
    remote_commit(
        &remote,
        &[("projects/r1.json", PROJECT), ("projects/r2.json", PROJECT)],
    );
    let between = put(&a, "/projects/between");
    a.write(".git/delayed-ssh.hold", Item::Deleted);
    let synced = syncing.join().unwrap().unwrap();
    assert_eq!((synced.pushed, synced.attempts), (true, 2), "{synced:?}");
    assert_each_landed_once(
        &remote,
        &[("/projects/one", first), ("/projects/between", between)],
    );
    assert_eq!(remote.head().unwrap().id, synced.new);
}

/// Another program moves HEAD while integrate writes the working tree, held
/// at an earlier file by a FIFO. The write of HEAD is refused, the files
/// already written stay, and the next round fetches again, merges the other
/// program's commit and accepts the files already at their new content.
#[test]
fn a_head_moved_by_another_program_during_integrate_starts_another_round_that_finishes() {
    let remote = remote();
    let a = clone(&remote);
    let tip = remote_commit(
        &remote,
        &[("projects/a.json", PROJECT), ("projects/z.json", PROJECT)],
    );
    a.write("projects/.a.json.board-tmp", Item::Fifo);
    holding_second_fetch(&a);
    let dir = a.workdir().to_path_buf();
    let syncing = syncing_pushing_to(&dir, false);
    wait_for(&dir.join(".git/index.lock"));
    // Another program's commit on the clone's branch.
    let other = a.commit(&BASE).to_string();
    release_writer(&dir.join("projects/.a.json.board-tmp"));
    // The writer renamed the FIFO onto a.json, which a read would wait on
    // for ever. The next round's fetch is held, so the content goes back
    // before that round reads a.json.
    wait_for(&dir.join(".git/delayed-ssh.started"));
    a.write("projects/a.json", Item::Deleted)
        .write("projects/a.json", Item::File(PROJECT))
        .write(".git/delayed-ssh.release", Item::File(""));
    let synced = finished(syncing).unwrap();
    assert_eq!(synced.attempts, 2, "{synced:?}");
    assert!(synced.kept.is_empty(), "{synced:?}");
    assert_eq!(synced.fetched, tip);
    assert_eq!(a.head().unwrap().id, synced.new);
    assert!(synced.merged, "{synced:?}");
    assert!(a.history().iter().any(|(id, _)| id.to_string() == other));
    let head = a.head().unwrap();
    assert!(
        head.files.contains_key("projects/a.json") && head.files.contains_key("projects/z.json")
    );
    assert_eq!(a.index()["projects/z.json"], a.blob(PROJECT));
    assert_eq!(a.index()["projects/a.json"], a.blob(PROJECT));
}

/// A file the remote removed that is edited inside the integrate step is
/// kept as an untracked file: HEAD and the index drop it.
#[test]
fn a_file_the_remote_removes_that_is_edited_inside_the_integrate_step_is_kept_untracked() {
    let remote = remote();
    remote_commit(&remote, &[("projects/z.json", PROJECT)]);
    let a = clone(&remote);
    remote_commit(&remote, &[("projects/a.json", PROJECT)]);
    a.write("projects/.a.json.board-tmp", Item::Fifo);
    let dir = a.workdir().to_path_buf();
    let syncing = syncing_pushing_to(&dir, false);
    wait_for(&dir.join(".git/index.lock"));
    a.write("projects/z.json", Item::File("edited"));
    release_writer(&dir.join("projects/.a.json.board-tmp"));
    let synced = finished(syncing).unwrap();
    assert_eq!(synced.kept, [Fields::at(&path("/projects/z"))]);
    assert!(!a.head().unwrap().files.contains_key("projects/z.json"));
    assert!(!a.index().contains_key("projects/z.json"));
    assert_eq!(
        std::fs::read_to_string(dir.join("projects/z.json")).unwrap(),
        "edited"
    );
    let hint = Code::SyncKept.hint(&synced.kept[0]);
    assert!(hint.contains("untracked, the remote removed it"), "{hint}");
}

/// Runs git with `args` in `dir`, writing `input` to its stdin, and gives
/// its trimmed output.
#[expect(
    clippy::disallowed_methods,
    reason = "the test writes and fetches as git does without Board's object checks"
)]
fn git(dir: &std::path::Path, args: &[&str], input: &str) -> String {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let mut child = Command::new("git")
        .args(args)
        .current_dir(dir)
        .envs([
            ("GIT_AUTHOR_NAME", "scenario"),
            ("GIT_COMMITTER_NAME", "scenario"),
        ])
        .envs([
            ("GIT_AUTHOR_EMAIL", "s@example.com"),
            ("GIT_COMMITTER_EMAIL", "s@example.com"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Commits on `remote` its head's tree plus `.GIT/x`, written with git's
/// plumbing, since Board's own writers refuse the name.
fn plant_in_git(remote: &Scenario) {
    let dir = remote.workdir();
    let blob = git(dir, &["hash-object", "-w", "--stdin"], "planted\n");
    let inner = git(dir, &["mktree"], &format!("100644 blob {blob}\tx\n"));
    let mut entries = git(dir, &["ls-tree", "HEAD"], "");
    entries.push_str(&format!("\n040000 tree {inner}\t.GIT\n"));
    let root = git(dir, &["mktree"], &entries);
    let commit = git(
        dir,
        &["commit-tree", &root, "-p", "HEAD", "-m", "plant"],
        "",
    );
    git(dir, &["update-ref", "HEAD", &commit], "");
}

/// Fetches `clone`'s origin with git alone, with no object checks, as a
/// fetch by an older Board did.
fn fetch_unchecked(clone: &Scenario) {
    let unchecked = [
        "-c",
        "fetch.fsckObjects=false",
        "-c",
        "transfer.fsckObjects=false",
    ];
    let args = [&unchecked[..], &["fetch", "--quiet", "origin"]].concat();
    git(clone.workdir(), &args, "");
}

#[test]
fn a_path_in_git_is_refused_with_the_syncs_own_recovery() {
    let remote = remote();
    let clone = clone(&remote);
    let before = clone.head().unwrap().id;
    plant_in_git(&remote);
    fetch_unchecked(&clone);
    let refused = sync(&clone, false).unwrap_err();
    assert_eq!(refused.code(), Code::PathMalformed);
    let hint = refused.refusal().hint.unwrap();
    assert!(
        hint.starts_with("remove the path from the remote's branch with git"),
        "{hint}"
    );
    assert_ne!(hint, Code::PathMalformed.hint(&Fields::default()));
    assert_eq!(clone.head().unwrap().id, before);
}

mod pinned;
