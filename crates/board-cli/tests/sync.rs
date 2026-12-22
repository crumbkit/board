//! Ctrl-C on `board sync` stops git and everything git started, and leaves
//! the board as it was, and git's auto-maintenance after a fetch outlives
//! the fetch's process group (docs/architecture/writes.md).
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "the test signals a real board process, which only a child process can show"
)]

use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use board_scenario::{Item, Scenario};

/// A stand-in for ssh that writes git's id, its own and that of the `sleep`
/// it starts, then waits on the `sleep`, as a hung remote would.
const STALLING: &str = "#!/bin/sh\necho $PPID > \"$0.pid\"\necho $$ >> \"$0.pid\"\n\
                        sleep 30 &\necho $! >> \"$0.pid\"\nwait\n";

/// A clone of a remote that has moved on, whose origin stalls.
fn stalling() -> Scenario {
    let remote = Scenario::new();
    remote.commit(&[(".board/board.json", r#"{"$type": "board/config/v1"}"#)]);
    let clone = Scenario::clone_of(&remote);
    remote.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        ("a.md", "new"),
    ]);
    clone.delayed_origin(30);
    clone.write(".git/delayed-ssh", Item::Executable(STALLING));
    clone
}

/// Starts `board sync` in `clone`, leading a new process group as a shell
/// starts a job, so Ctrl-C can be sent to that group.
fn sync(clone: &Scenario, cache: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_board"))
        .process_group(0)
        .arg("sync")
        .current_dir(clone.workdir())
        .env("XDG_CACHE_HOME", cache)
        .env("XDG_STATE_HOME", cache)
        .env("XDG_CONFIG_HOME", cache.join("config"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// The ids the stand-in for ssh wrote: git's, its own and the `sleep`'s.
fn written(clone: &Scenario, board: &mut Child) -> Vec<String> {
    let path = clone.workdir().join(".git/delayed-ssh.pid");
    loop {
        let exited = board.try_wait().unwrap();
        if let Ok(text) = std::fs::read_to_string(&path) {
            let ids: Vec<String> = text.lines().map(str::to_owned).collect();
            if ids.len() == 3 && text.ends_with('\n') {
                return ids;
            }
        }
        assert!(
            exited.is_none(),
            "board exited before git reached the remote"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the process `pid` has ended within a bounded number of checks.
fn ends(pid: &str) -> bool {
    (0..500).any(|_| {
        let output = Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&output.stdout);
        // A zombie has ended; it only waits for init to reap it.
        let ended = state.trim().is_empty() || state.trim_start().starts_with('Z');
        if !ended {
            std::thread::sleep(Duration::from_millis(10));
        }
        ended
    })
}

/// Every file under `.git` whose name ends in `.lock`.
fn locks(directory: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(locks(&path));
        } else if path
            .extension()
            .is_some_and(|extension| extension == "lock")
        {
            found.push(path.display().to_string());
        }
    }
    found
}

#[test]
fn ctrl_c_on_a_stalled_sync_stops_git_and_what_it_started_and_leaves_the_board_as_it_was() {
    let clone = stalling();
    let cache = tempfile::tempdir().unwrap();
    let before = clone.head().unwrap().id;
    let tracking =
        std::fs::read_to_string(clone.workdir().join(".git/refs/remotes/origin/main")).unwrap();
    let mut board = sync(&clone, cache.path());
    let ids = written(&clone, &mut board);
    let group = format!("-{}", board.id());
    let sent = Command::new("kill")
        .args(["-s", "INT", "--", &group])
        .status()
        .unwrap();
    assert!(sent.success());
    let output = board.wait_with_output().unwrap();
    assert_eq!(
        output.status.signal(),
        Some(2),
        "board stops on SIGINT: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (name, id) in ["git", "the stand-in for ssh", "its sleep"]
        .iter()
        .zip(&ids)
    {
        assert!(ends(id), "{name} ({id}) is still running");
    }
    assert_eq!(clone.head().unwrap().id, before);
    assert_eq!(
        std::fs::read_to_string(clone.workdir().join(".git/refs/remotes/origin/main")).unwrap(),
        tracking
    );
    assert!(!clone.workdir().join("a.md").exists());
    // sync.lock stays as a file; the kernel dropped its lock with the process.
    let mut left = locks(&clone.workdir().join(".git"));
    left.retain(|lock| !lock.ends_with("/sync.lock"));
    assert_eq!(left, Vec::<String>::new());
    drop(clone.flocked(".git/sync.lock"));
}

/// A stand-in for git, first on the PATH Board gives git. It runs the real
/// git, and stands in for the `git maintenance run --auto --detach` that a
/// fetch starts unless `maintenance.auto` is false, as git 2.56 does. The
/// stand-in maintenance takes `objects/maintenance.lock`, as git's does,
/// leaves a child in its process group that removes the lock 300 ms later,
/// and exits. With `STUB_MAINTENANCE=hang` it writes its id to `hung.pid`
/// and never exits.
const STAND_IN: &str = r#"#!/bin/sh
real=REAL
case " $* " in
*" maintenance run "*)
  : > "$STUB_DIR/started"
  if [ "$STUB_MAINTENANCE" = hang ]; then
    echo $$ > "$STUB_DIR/hung.pid"
    exec sleep 600
  fi
  lock="$2/.git/objects/maintenance.lock"
  : > "$lock"
  (sleep 0.3; rm -f "$lock") &
  exit 0 ;;
*" maintenance.auto=false "*)
  exec "$real" "$@" ;;
*" fetch "*)
  "$real" -c maintenance.auto=false "$@" || exit $?
  if [ "$("$real" "$1" "$2" config --type=bool --get maintenance.auto)" != false ]; then
    "$STUB_DIR/git" "$1" "$2" maintenance run --auto --detach
  fi
  exit 0 ;;
esac
exec "$real" "$@"
"#;

/// A remote, and a clone of it that it has moved on from. The remote must
/// outlive the sync, which fetches from it.
fn behind() -> (Scenario, Scenario) {
    let remote = Scenario::new();
    remote.commit(&[(".board/board.json", r#"{"$type": "board/config/v1"}"#)]);
    let clone = Scenario::clone_of(&remote);
    remote.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        ("a.md", "new"),
    ]);
    (remote, clone)
}

/// Runs `board sync --no-push` in `clone` with the stand-in for git first
/// on its PATH, `maintenance` as `STUB_MAINTENANCE`, and returns how long
/// it took. The sync must succeed.
fn sync_through_stand_in(clone: &Scenario, stub: &Path, maintenance: &str) -> Duration {
    let found = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    let real = String::from_utf8(found.stdout).unwrap();
    let script = STAND_IN.replace("REAL", &format!("'{}'", real.trim()));
    let git = stub.join("git");
    std::fs::write(&git, script).unwrap();
    std::fs::set_permissions(&git, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![stub.to_path_buf()];
    paths.extend(std::env::split_paths(&path));
    let cache = stub.join("cache");
    let started = Instant::now();
    let output = Command::new(env!("CARGO_BIN_EXE_board"))
        .args(["sync", "--no-push"])
        .current_dir(clone.workdir())
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("STUB_DIR", stub)
        .env("STUB_MAINTENANCE", maintenance)
        .env("XDG_CACHE_HOME", &cache)
        .env("XDG_STATE_HOME", &cache)
        .env("XDG_CONFIG_HOME", cache.join("config"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let took = started.elapsed();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(clone.workdir().join("a.md").exists());
    took
}

#[test]
fn a_fetch_leaves_no_maintenance_lock_behind() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "lock");
    assert!(stub.path().join("started").exists(), "no maintenance ran");
    let lock = clone.workdir().join(".git/objects/maintenance.lock");
    let gone = (0..200).any(|_| {
        let gone = !lock.exists();
        if !gone {
            std::thread::sleep(Duration::from_millis(10));
        }
        gone
    });
    assert!(gone, "{} is still there after 2 s", lock.display());
}

#[test]
fn a_maintenance_that_never_exits_neither_holds_the_sync_nor_is_killed() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    let took = sync_through_stand_in(&clone, stub.path(), "hang");
    let pid = std::fs::read_to_string(stub.path().join("hung.pid")).unwrap();
    let pid = pid.trim();
    let alive = Command::new("kill")
        .args(["-0", pid])
        .status()
        .unwrap()
        .success();
    let killed = Command::new("kill").arg(pid).status().unwrap();
    assert!(alive, "Board killed the maintenance ({pid})");
    assert!(killed.success());
    assert!(
        took < board_tree::MAINTENANCE_WAIT + Duration::from_secs(5),
        "the sync took {took:?}"
    );
}

#[test]
fn a_fetch_starts_no_maintenance_when_the_repository_turns_it_off() {
    let (_remote, clone) = behind();
    clone.write(
        ".git/config",
        Item::Appended("[maintenance]\n\tauto = false\n"),
    );
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "hang");
    assert!(!stub.path().join("started").exists(), "a maintenance ran");
}
