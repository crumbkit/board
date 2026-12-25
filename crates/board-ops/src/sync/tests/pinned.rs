//! A sync that merges a moved mount pointer fetches the mounted clone that
//! lacks the pinned commit, after it has released every lock.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use board_model::{Code, ObjectId};
use board_scenario::{Item, Scenario};

use super::{BASE, PROJECT, holding_fetch, path, put, release, remote, sync};
use crate::tests::open;

/// The record every commit of the mounted repository holds, at `/x` in it.
const NOTE: (&str, &str) = ("x.json", "1");

fn mount(repo: &Scenario, commit: ObjectId) -> String {
    format!(
        r#"{{"$type": "board/mount/v1", "repo": "{}", "follow": "main", "commit": "{commit}"}}"#,
        repo.path()
    )
}

/// A commit on `remote` of the base files and a mount of `notes` at
/// `/repos/notes` pinned to `pinned`, as another clone pushing would make.
fn pin_on_remote(remote: &Scenario, notes: &Scenario, pinned: ObjectId) -> ObjectId {
    let pointer = mount(notes, pinned);
    let files: Vec<(&str, &str)> = (BASE.iter().copied())
        .chain([("repos/notes.json", pointer.as_str())])
        .collect();
    remote.commit(&files)
}

/// Whether the repository of `scenario`, opened afresh, holds `commit`.
fn holds(scenario: &Scenario, commit: ObjectId) -> bool {
    let repositories = board_tree::Repositories::open(scenario.workdir(), None).unwrap();
    repositories.root().commit(commit).is_ok()
}

/// A notes repository with one commit, a clone of it that follows its
/// `main`, and a board clone whose remote mounts that clone at the first
/// commit.
struct Mounted {
    notes: Scenario,
    clone: Scenario,
    board_remote: Scenario,
    board: Scenario,
}

fn mounted() -> Mounted {
    let notes = Scenario::new();
    let first = notes.commit(&[NOTE]);
    let clone = Scenario::clone_of(&notes);
    let board_remote = remote();
    pin_on_remote(&board_remote, &clone, first);
    let board = super::clone(&board_remote);
    Mounted {
        notes,
        clone,
        board_remote,
        board,
    }
}

impl Mounted {
    /// A second commit on the notes repository, which its clone lacks.
    fn second(&self) -> ObjectId {
        self.notes.commit(&[NOTE, ("y.json", "2")])
    }

    /// Moves the mount pointer on the board's remote to `pinned`.
    fn pin(&self, pinned: ObjectId) {
        pin_on_remote(&self.board_remote, &self.clone, pinned);
    }

    fn holds(&self, commit: ObjectId) -> bool {
        holds(&self.clone, commit)
    }

    fn read(&self, at: &str) -> Result<(), Code> {
        (open(&self.board).get(&path(at)).map(|_| ())).map_err(|error| error.code())
    }
}

#[test]
fn a_sync_that_merges_a_moved_pin_lets_a_read_through_the_mount_succeed_at_once() {
    let mounted = mounted();
    let second = mounted.second();
    mounted.pin(second);
    sync(&mounted.board, false).unwrap();
    assert!(mounted.holds(second));
    assert_eq!(mounted.read("/repos/notes/y"), Ok(()));
}

/// The board already pins a commit the clone lacks, so only the
/// comparison of the old and new HEAD keeps the sync from fetching it.
#[test]
fn a_sync_that_moves_no_pin_fetches_no_mounted_clone() {
    let notes = Scenario::new();
    notes.commit(&[NOTE]);
    let clone = Scenario::clone_of(&notes);
    let second = notes.commit(&[NOTE, ("y.json", "2")]);
    let board_remote = remote();
    pin_on_remote(&board_remote, &clone, second);
    let board = super::clone(&board_remote);
    let pointer = mount(&clone, second);
    super::remote_commit(
        &board_remote,
        &[
            ("repos/notes.json", pointer.as_str()),
            ("projects/r.json", PROJECT),
        ],
    );
    let synced = sync(&board, false).unwrap();
    assert_ne!(synced.old, Some(synced.new));
    assert!(!holds(&clone, second));
}

#[test]
fn a_moved_pin_whose_commit_the_clone_holds_is_not_fetched() {
    let notes = Scenario::new();
    let first = notes.commit(&[NOTE]);
    let second = notes.commit(&[NOTE, ("y.json", "2")]);
    let clone = Scenario::clone_of(&notes);
    let third = notes.commit(&[NOTE, ("z.json", "3")]);
    let board_remote = remote();
    pin_on_remote(&board_remote, &clone, first);
    let board = super::clone(&board_remote);
    pin_on_remote(&board_remote, &clone, second);
    sync(&board, false).unwrap();
    assert!(!holds(&clone, third));
    assert!(open(&board).get(&path("/repos/notes/y")).is_ok());
}

#[test]
fn a_mounted_remote_that_lacks_the_pinned_commit_leaves_the_sync_succeeded_and_the_read_commit_missing()
 {
    let mounted = mounted();
    let elsewhere = Scenario::new().commit(&[NOTE, ("w.json", "4")]);
    mounted.pin(elsewhere);
    let synced = sync(&mounted.board, false).unwrap();
    assert_ne!(synced.old, Some(synced.new));
    assert_eq!(
        mounted.read("/repos/notes/x"),
        Err(Code::MountCommitMissing)
    );
}

#[test]
fn a_mounted_clone_whose_fetch_fails_leaves_the_sync_succeeded_and_the_read_commit_missing() {
    let mounted = mounted();
    let config = mounted.clone.workdir().join(".git/config");
    let text = std::fs::read_to_string(&config).unwrap();
    let (before, after) = text.split_once("\turl = ").unwrap();
    let (_, after) = after.split_once('\n').unwrap();
    let missing = mounted.clone.workdir().join("no-such-remote");
    let text = format!("{before}\turl = {}\n{after}", missing.display());
    mounted.clone.write(".git/config", Item::File(&text));
    let second = mounted.second();
    mounted.pin(second);
    let synced = sync(&mounted.board, false).unwrap();
    assert_ne!(synced.old, Some(synced.new));
    assert!(!mounted.holds(second));
    assert_eq!(
        mounted.read("/repos/notes/y"),
        Err(Code::MountCommitMissing)
    );
}

#[test]
fn a_moved_pin_to_a_clone_without_an_upstream_is_skipped_and_the_sync_succeeds() {
    let mounted = mounted();
    let config = mounted.clone.workdir().join(".git/config");
    let text = std::fs::read_to_string(&config).unwrap();
    let (kept, _) = text.split_once("[branch \"main\"]").unwrap();
    mounted.clone.write(".git/config", Item::File(kept));
    let second = mounted.second();
    mounted.pin(second);
    sync(&mounted.board, false).unwrap();
    assert!(!mounted.holds(second));
    assert_eq!(
        mounted.read("/repos/notes/y"),
        Err(Code::MountCommitMissing)
    );
}

#[test]
fn a_pin_moved_inside_a_mounted_board_starts_no_fetch() {
    let notes = Scenario::new();
    let first = notes.commit(&[NOTE]);
    let notes_clone = Scenario::clone_of(&notes);
    let second = notes.commit(&[NOTE, ("y.json", "2")]);
    let library = Scenario::new();
    let inner = |pinned| mount(&notes_clone, pinned);
    let before = library.commit(&[("notes.json", &inner(first))]);
    let after = library.commit(&[("notes.json", &inner(second)), ("l.json", "5")]);
    let board_remote = remote();
    let pointer = |pinned| mount(&library, pinned);
    let files = |pinned| -> Vec<(String, String)> {
        (BASE
            .iter()
            .map(|(at, text)| ((*at).to_owned(), (*text).to_owned())))
        .chain([("vendor/lib.json".to_owned(), pointer(pinned))])
        .collect()
    };
    let commit = |pinned| {
        let files = files(pinned);
        let files: Vec<(&str, &str)> = (files.iter())
            .map(|(at, text)| (at.as_str(), text.as_str()))
            .collect();
        board_remote.commit(&files)
    };
    commit(before);
    let board = super::clone(&board_remote);
    commit(after);
    sync(&board, false).unwrap();
    assert!(!holds(&notes_clone, second));
    assert!(open(&board).get(&path("/vendor/lib/l")).is_ok());
}

/// Holds the fetch of the mounted clone open with a stand-in for ssh, then
/// shows that a put and a second sync of the board both finish while it is
/// held: the sync took the mount fetch outside every board lock.
#[test]
fn a_put_and_a_second_sync_finish_while_the_mount_fetch_after_a_sync_is_held_open() {
    let mounted = mounted();
    let second = mounted.second();
    holding_fetch(&mounted.clone);
    mounted.pin(second);
    let dir = mounted.board.workdir().to_path_buf();
    let syncing = std::thread::spawn(move || {
        let mut board = crate::Board::open(&dir, None).unwrap();
        board.built_by("test");
        board.sync(false, board_tree::GIT_DEADLINE)
    });
    super::wait_for(&mounted.clone.workdir().join(".git/delayed-ssh.started"));
    let started = std::time::Instant::now();
    put(&mounted.board, "/projects/during");
    let second_sync = sync(&mounted.board, false);
    let took = started.elapsed();
    release(&mounted.clone);
    let first_sync = syncing.join().unwrap();
    assert!(second_sync.is_ok(), "{second_sync:?}");
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    assert!(first_sync.is_ok(), "{first_sync:?}");
    assert!(mounted.holds(second));
}

/// A server that answers every request with 401 and asks for a password,
/// so git must find a credential for it. Returns its port.
fn asking_for_a_password() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
                line.clear();
            }
            let _ = stream.write_all(
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"notes\"\r\n\
                  Content-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    port
}

/// Set in the child process that runs the askpass test in a clean
/// environment.
const CLEAN: &str = "BOARD_TEST_CLEAN_GIT_ENVIRONMENT";

/// Runs the askpass test again in a child process whose git reads no
/// config of the developer or the machine, only empty files in a temporary
/// home, and finds no askpass program named in its environment, so only the
/// stand-ins the test names can answer.
#[expect(
    clippy::disallowed_methods,
    reason = "the askpass test runs the test binary as a child with a clean environment for git"
)]
fn in_a_clean_environment(test: &str) {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("gitconfig");
    std::fs::write(&config, "").unwrap();
    let name = module_path!().split_once("::").unwrap().1;
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{name}::{test}"), "--nocapture"])
        .env(CLEAN, "1")
        .env("HOME", home.path())
        .env("GIT_CONFIG_GLOBAL", &config)
        .env("GIT_CONFIG_SYSTEM", &config)
        .env_remove("GIT_CONFIG_NOSYSTEM")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("GIT_ASKPASS")
        .env_remove("SSH_ASKPASS")
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
}

/// The mounted clone's remote needs a credential. The clone's own config
/// names a stand-in askpass program and, after clearing every helper the
/// machine's config names, a stand-in credential helper that gives an
/// invented user name and no password, so git would next ask the askpass
/// program for one. Each stand-in leaves a mark when it runs.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the child the askpass test starts is told apart by a variable"
)]
fn a_mounted_fetch_asks_for_nothing_and_keeps_the_credential_helpers() {
    if std::env::var_os(CLEAN).is_none() {
        return in_a_clean_environment(
            "a_mounted_fetch_asks_for_nothing_and_keeps_the_credential_helpers",
        );
    }
    let mounted = mounted();
    let port = asking_for_a_password();
    let git = mounted.clone.workdir().join(".git");
    mounted
        .clone
        .write(
            ".git/stand-in-askpass",
            Item::Executable("#!/bin/sh\ntouch \"$0.ran\"\necho invented-password\n"),
        )
        .write(
            ".git/stand-in-helper",
            Item::Executable(
                "#!/bin/sh\necho \"$1\" >> \"$0.ran\"\n\
                 [ \"$1\" = get ] && echo username=invented-user\nexit 0\n",
            ),
        );
    let config = std::fs::read_to_string(git.join("config")).unwrap();
    let (before, after) = config.split_once("\turl = ").unwrap();
    let (_, after) = after.split_once('\n').unwrap();
    let config = format!(
        "{before}\turl = http://127.0.0.1:{port}/notes.git\n{after}\
         [core]\n\taskPass = {askpass}\n\
         [credential]\n\thelper = \n\thelper = {helper}\n",
        askpass = git.join("stand-in-askpass").display(),
        helper = git.join("stand-in-helper").display(),
    );
    mounted.clone.write(".git/config", Item::File(&config));
    let second = mounted.second();
    mounted.pin(second);
    sync(&mounted.board, false).unwrap();
    assert!(!git.join("stand-in-askpass.ran").exists());
    let helper = std::fs::read_to_string(git.join("stand-in-helper.ran")).unwrap();
    assert!(helper.lines().any(|line| line == "get"), "{helper}");
    assert!(!mounted.holds(second));
}
