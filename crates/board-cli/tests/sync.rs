//! Ctrl-C on `board sync` stops git and everything git started, and leaves
//! the board as it was, and git's auto-maintenance after a fetch outlives
//! the fetch's process group and Board's (docs/architecture/writes.md).
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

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
        .env("BOARD_PLUGINS_DIR", "")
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
/// and never exits. With `STUB_MAINTENANCE=slow` it holds the lock without
/// detaching for longer than Board waits, then removes it and exits. With
/// `STUB_MAINTENANCE=old` it refuses `--detach` as git before 2.47 does,
/// and writes `undetached` when it runs without it. It writes the
/// `GIT_TERMINAL_PROMPT` it was given to `started`. A fetch writes the
/// `GIT_ASKPASS` it was given to `askpass`.
const STAND_IN: &str = r#"#!/bin/sh
real=REAL
case " $* " in *" fetch "*) echo "${GIT_ASKPASS-unset}" > "$STUB_DIR/askpass" ;; esac
case " $* " in
*" maintenance run "*)
  if [ "$STUB_MAINTENANCE" = old ]; then
    case " $* " in
    *" --detach "*)
      echo "error: unknown option \`detach'" >&2
      exit 129 ;;
    esac
    : > "$STUB_DIR/undetached"
  fi
  echo "${GIT_TERMINAL_PROMPT-unset}" > "$STUB_DIR/started"
  if [ "$STUB_MAINTENANCE" = hang ]; then
    echo $$ > "$STUB_DIR/hung.pid"
    exec sleep 600
  fi
  lock="$2/.git/objects/maintenance.lock"
  : > "$lock"
  if [ "$STUB_MAINTENANCE" = slow ]; then
    sleep 6
    rm -f "$lock"
    exit 0
  fi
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

/// How the caller of `board sync` treats Board's process group.
#[derive(Clone, Copy, PartialEq)]
enum Caller {
    /// Leaves Board's process group alone, as a shell loop does.
    Shell,
    /// Starts Board as the leader of a new process group and SIGKILLs that
    /// group as soon as Board exits, as launchd does for a job without
    /// `AbandonProcessGroup` and as `board.run` does for autosync.
    GroupKilling,
}

/// Runs `board sync --no-push` in `clone` with the stand-in for git first
/// on its PATH, `maintenance` as `STUB_MAINTENANCE`, under `caller`, and
/// returns how long it took. The sync must succeed.
fn sync_through_stand_in(
    clone: &Scenario,
    stub: &Path,
    maintenance: &str,
    caller: Caller,
) -> Duration {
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
    let mut board = Command::new(env!("CARGO_BIN_EXE_board"));
    if caller == Caller::GroupKilling {
        board.process_group(0);
    }
    let child = board
        .args(["sync", "--no-push"])
        .current_dir(clone.workdir())
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("STUB_DIR", stub)
        .env("STUB_MAINTENANCE", maintenance)
        .env("GIT_ASKPASS", "the-callers-askpass")
        .env("XDG_CACHE_HOME", &cache)
        .env("XDG_STATE_HOME", &cache)
        .env("XDG_CONFIG_HOME", cache.join("config"))
        .env("BOARD_PLUGINS_DIR", "")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let group = format!("-{}", child.id());
    let output = child.wait_with_output().unwrap();
    if caller == Caller::GroupKilling {
        // The group may already be empty, and then kill fails.
        let _ = Command::new("kill")
            .args(["-s", "KILL", "--", &group])
            .stderr(Stdio::null())
            .status()
            .unwrap();
    }
    let took = started.elapsed();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(clone.workdir().join("a.md").exists());
    took
}

/// Whether `clone`'s `objects/maintenance.lock` is gone within `within`.
fn lock_goes(clone: &Scenario, within: Duration) -> bool {
    let lock = clone.workdir().join(".git/objects/maintenance.lock");
    let until = Instant::now() + within;
    loop {
        if !lock.exists() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_fetch_leaves_no_maintenance_lock_behind() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "lock", Caller::Shell);
    assert!(stub.path().join("started").exists(), "no maintenance ran");
    assert!(
        lock_goes(&clone, Duration::from_secs(2)),
        "the lock is still there after 2 s"
    );
}

#[test]
fn a_caller_that_kills_boards_group_leaves_no_lock_from_a_maintenance_still_in_it() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "lock", Caller::GroupKilling);
    assert!(stub.path().join("started").exists(), "no maintenance ran");
    assert!(
        lock_goes(&clone, Duration::from_secs(2)),
        "the maintenance's child was killed while it held the lock"
    );
}

#[test]
fn a_caller_that_kills_boards_group_leaves_no_lock_from_a_maintenance_board_stopped_waiting_for() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "slow", Caller::GroupKilling);
    assert!(stub.path().join("started").exists(), "no maintenance ran");
    assert!(
        lock_goes(&clone, Duration::from_secs(5)),
        "the maintenance was killed while it held the lock"
    );
}

#[test]
fn a_maintenance_that_never_exits_neither_holds_the_sync_nor_is_killed() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    let took = sync_through_stand_in(&clone, stub.path(), "hang", Caller::Shell);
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
    sync_through_stand_in(&clone, stub.path(), "hang", Caller::Shell);
    assert!(!stub.path().join("started").exists(), "a maintenance ran");
}

#[test]
fn a_git_without_detach_still_gets_its_auto_maintenance() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "old", Caller::Shell);
    assert!(
        stub.path().join("undetached").exists(),
        "no maintenance ran without --detach"
    );
}

#[test]
fn the_maintenance_may_ask_nothing_at_a_terminal() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "lock", Caller::Shell);
    let prompt = std::fs::read_to_string(stub.path().join("started")).unwrap();
    assert_eq!(prompt.trim(), "0");
}

/// git keeps the caller's own askpass helper, such as the one an editor's
/// terminal sets, so a fetch over HTTPS can still ask it.
#[test]
fn a_fetch_keeps_the_callers_git_askpass() {
    let (_remote, clone) = behind();
    let stub = tempfile::tempdir().unwrap();
    sync_through_stand_in(&clone, stub.path(), "lock", Caller::Shell);
    let askpass = std::fs::read_to_string(stub.path().join("askpass")).unwrap();
    assert_eq!(askpass.trim(), "the-callers-askpass");
}
