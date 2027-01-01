//! Syncing below a board: a clone with no commit yet, and git's answer to
//! a push (docs/architecture.md, Writes).

use super::*;
use crate::transport::rejected;
use std::time::{Duration, Instant};

use crate::{Deadline, GIT_DEADLINE, LOCK_WAIT, Synced};

#[test]
fn a_clone_without_a_commit_checks_out_the_remote_branch_without_pushing() {
    let remote = Scenario::new();
    let tip = remote.commit(&[("a.json", "{}"), ("d/b.json", "[]")]);
    let clone = Scenario::clone_of(&remote);
    clone.write(".git/refs/heads/main", Item::Deleted);
    clone.write(".git/index", Item::Deleted);
    clone.write("a.json", Item::Deleted);
    clone.write("d/b.json", Item::Deleted);
    let repository = clone.open();
    let synced = repository
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert_eq!(
        synced,
        Synced {
            upstream: repository.upstream().unwrap(),
            fetched: tip,
            old: None,
            new: tip,
            merged: false,
            conflicts: Vec::new(),
            pins: Vec::new(),
            failing: Vec::new(),
            pushed: false,
            attempts: 1,
            kept: Vec::new(),
        }
    );
    assert_eq!(clone.head().unwrap().id, tip);
    assert_eq!(clone.index().len(), 2);
    assert_eq!(
        std::fs::read_to_string(clone.workdir().join("d/b.json")).unwrap(),
        "[]"
    );
}

/// An index that cannot be read stands in for one another writer is
/// rewriting: a sync that read it before taking the lock fails on it.
#[test]
fn a_held_index_lock_stops_a_sync_before_the_index_is_read_and_a_free_one_is_admitted() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let before = clone.head().unwrap().id;
    remote.commit(&[("a.json", "{}"), ("b.json", "[]")]);
    // git fetch reads the index only to find submodules to fetch.
    clone
        .write(
            ".git/config",
            Item::Appended("[fetch]\n\trecurseSubmodules = false\n"),
        )
        .write(".git/index", Item::File("not an index"))
        .write(".git/index.lock", Item::File(""));
    let repository = clone.open();
    let error = repository
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert_eq!(error.code(), Code::PutLocked, "{error}");
    assert_eq!(clone.head().unwrap().id, before);
    clone
        .write(".git/index", Item::Deleted)
        .write(".git/index.lock", Item::Deleted);
    assert!(
        repository
            .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
            .is_ok()
    );
}

#[test]
fn a_push_git_reports_as_rejected_names_the_reason_and_a_failed_one_has_none() {
    let refused = b"To /remote\n!\tabc123:refs/heads/main\t[rejected] (fetch first)\nDone\n";
    assert_eq!(
        rejected(refused),
        Some("[rejected] (fetch first)".to_owned())
    );
    assert_eq!(rejected(b"fatal: could not read from remote\n"), None);
}

/// A sync removes a file the remote deleted, is done when it is already
/// gone, and names the path it cannot remove.
#[test]
fn removing_a_file_is_done_when_it_is_gone_and_names_a_path_it_cannot_remove() {
    let scenario = Scenario::new();
    scenario.write("a.json", Item::File("{}"));
    scenario.write("d/b.json", Item::File("[]"));
    let repository = scenario.open();
    let lock = repository.lock(LOCK_WAIT).unwrap();
    repository.remove_file(&lock, "a.json").unwrap();
    assert!(!scenario.workdir().join("a.json").exists());
    repository.remove_file(&lock, "a.json").unwrap();
    let refused = repository.remove_file(&lock, "d").unwrap_err();
    assert!(
        matches!(&refused, crate::WriteError::Io { path, .. } if path.ends_with("d")),
        "{refused:?}"
    );
    assert!(scenario.workdir().join("d/b.json").exists());
}

/// A file the remote deleted leaves the working tree and the index, and
/// the other files stay in both.
#[test]
fn a_sync_removes_a_file_the_remote_deleted_and_keeps_the_rest() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}"), ("d/b.json", "[]")]);
    let clone = Scenario::clone_of(&remote);
    let tip = remote.commit(&[("d/b.json", "[]")]);
    let repository = clone.open();
    assert_eq!(
        repository
            .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
            .unwrap()
            .new,
        tip
    );
    assert!(!clone.workdir().join("a.json").exists());
    assert!(clone.workdir().join("d/b.json").exists());
    assert_eq!(
        clone.index().into_keys().collect::<Vec<_>>(),
        vec!["d/b.json".to_owned()]
    );
}

/// A path the sync must check but cannot read stops it, naming the path.
#[test]
fn a_sync_stops_at_a_path_it_cannot_read() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    remote.commit(&[("a.json", "{}"), ("d", "x")]);
    clone.write("d/x.json", Item::File("{}"));
    let repository = clone.open();
    let refused = repository
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert!(
        matches!(&refused, crate::SyncError::Git(crate::git::GitError::File { path, .. }) if path.ends_with("d")),
        "{refused:?}"
    );
    assert!(clone.workdir().join("d/x.json").exists());
}

/// A sync that a write refuses names the path the write names.
#[test]
fn a_sync_a_write_refuses_names_the_writes_path() {
    let path: LogicalPath = "/x/y".parse().unwrap();
    let refused = crate::SyncError::Write(WriteError::Symlink {
        path: path.clone(),
        symlink: "x".to_owned(),
    });
    assert_eq!(refused.fields(), board_model::Fields::at(&path));
}

/// A remote that has not answered when the deadline passes stops the sync
/// with `board::sync::timeout`: Board stops git and returns soon after the
/// deadline, so the caller lets the lock go. The same remote answering
/// within the deadline syncs.
#[test]
fn a_remote_that_stalls_past_the_deadline_times_out_and_one_that_answers_syncs() {
    let deadline = Duration::from_secs(5);
    let sync = |delay| {
        let remote = Scenario::new();
        remote.commit(&[("a.json", "{}")]);
        let clone = Scenario::clone_of(&remote);
        let tip = remote.commit(&[("a.json", "[]")]);
        clone.delayed_origin(delay);
        let repository = clone.open();
        let started = Instant::now();
        let synced = repository.sync(false, Deadline::after(deadline), Duration::ZERO);
        let took = started.elapsed();
        (synced, took, tip)
    };
    let (refused, took, _) = sync(30);
    let refused = refused.unwrap_err();
    assert_eq!(refused.code(), board_model::Code::SyncTimeout, "{refused}");
    assert!(took < Duration::from_secs(10), "{took:?}");
    let (admitted, _, tip) = sync(0);
    assert_eq!(admitted.unwrap().new, tip);
}

/// The ids of the stand-in for ssh and of the `sleep` it starts, which it
/// writes to `.git/delayed-ssh.pid` before it stalls for `delay` seconds.
fn recording_origin(clone: &Scenario, delay: u32) {
    clone.delayed_origin(delay);
    let script = format!(
        "#!/bin/sh\necho $$ > \"$0.pid\"\nsleep {delay} &\necho $! >> \"$0.pid\"\nwait\n\
         for last; do :; done\nexec sh -c \"$last\"\n"
    );
    clone.write(".git/delayed-ssh", Item::Executable(&script));
}

/// The two ids the stand-in wrote to `path`, waiting up to ten seconds for
/// both lines, since a loaded machine may start it late.
fn recorded(path: &std::path::Path) -> Vec<i32> {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let ids: Vec<i32> = text.lines().filter_map(|id| id.parse().ok()).collect();
        if (ids.len() == 2 && text.ends_with('\n')) || Instant::now() > until {
            assert_eq!(ids.len(), 2, "the stand-in wrote {text:?}");
            return ids;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the process `id` still exists, as `kill -0` answers.
fn alive(id: i32) -> bool {
    rustix::process::Pid::from_raw(id)
        .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
}

/// A sync stopped at its deadline stops git's whole process group: the
/// stand-in for ssh git started and the `sleep` that started are gone too,
/// so a stalled remote leaves nothing running.
#[test]
fn a_sync_past_its_deadline_leaves_nothing_the_stalled_remote_started_running() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    remote.commit(&[("a.json", "[]")]);
    recording_origin(&clone, 30);
    let repository = clone.open();
    let refused = repository
        .sync(
            false,
            Deadline::after(Duration::from_secs(1)),
            Duration::ZERO,
        )
        .unwrap_err();
    assert_eq!(refused.code(), Code::SyncTimeout, "{refused}");
    let ids = recorded(&clone.workdir().join(".git/delayed-ssh.pid"));
    let until = Instant::now() + Duration::from_secs(5);
    while ids.iter().any(|&id| alive(id)) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let running: Vec<_> = ids.iter().filter(|&&id| alive(id)).collect();
    assert_eq!(running, Vec::<&i32>::new(), "still running after the sync");
}

/// One deadline covers a sync's fetch and its push. A fetch that takes four
/// seconds leaves a six-second sync too little for a push that also takes
/// four, so the push is stopped and the remote keeps its commit; a
/// twenty-second sync, otherwise the same, pushes. Each margin is two
/// seconds or more, for a loaded machine.
#[test]
fn a_push_after_a_slow_fetch_is_stopped_by_what_is_left_of_the_deadline_and_a_longer_one_pushes() {
    let push = |deadline| {
        let remote = Scenario::new();
        let first = remote.commit(&[("a.json", "{}")]);
        remote.accepting_pushes();
        let clone = Scenario::clone_of(&remote);
        let made = clone.commit(&[("a.json", "[]")]);
        clone.write("a.json", Item::File("[]")).track(made);
        clone.delayed_origin(4);
        let repository = clone.open();
        let synced = repository.sync(true, Deadline::after(deadline), Duration::ZERO);
        (synced, remote.head().unwrap().id, first, made)
    };
    let (refused, tip, first, _) = push(Duration::from_secs(6));
    let refused = refused.unwrap_err();
    assert!(
        matches!(
            &refused,
            crate::SyncError::TimedOut {
                operation: "push",
                ..
            }
        ),
        "{refused}"
    );
    assert!(
        refused.to_string().contains("of its 6 seconds"),
        "{refused}"
    );
    assert_eq!(tip, first);
    let (pushed, tip, _, made) = push(Duration::from_secs(20));
    assert!(pushed.unwrap().pushed);
    assert_eq!(tip, made);
}

/// A stand-in for OpenSSH that records its arguments and git's
/// `GIT_TERMINAL_PROMPT`, then, when `.git/needs-prompt` exists, fails as
/// ssh does in batch mode, or waits as ssh asking for a passphrase does.
/// Without that file it reaches the remote.
const ASKING: &str = "#!/bin/sh\nprintf '%s\\n' \"$*\" \"GIT_TERMINAL_PROMPT=$GIT_TERMINAL_PROMPT\" \
                      > \"$0.seen\"\nif [ -e \"$0.prompt\" ]; then\n  case \" $* \" in\n    \
                      *' BatchMode=yes '*) echo 'Permission denied (publickey).' >&2; exit 255 ;;\n  \
                      esac\n  sleep 30\nfi\nfor last; do :; done\nexec sh -c \"$last\"\n";

/// A clone whose origin is reached over the recording stand-in for
/// OpenSSH, set as the owner's `core.sshCommand`, and whose remote moved.
fn asking(prompts: bool) -> (Scenario, Scenario, board_model::ObjectId) {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let tip = remote.commit(&[("a.json", "[]")]);
    clone.delayed_origin(0);
    let config = std::fs::read_to_string(clone.workdir().join(".git/config")).unwrap();
    let config = config.replace("variant = simple", "variant = ssh");
    clone.write(".git/config", Item::File(&config));
    clone.write(".git/delayed-ssh", Item::Executable(ASKING));
    if prompts {
        clone.write(".git/delayed-ssh.prompt", Item::File(""));
    }
    (remote, clone, tip)
}

/// ssh runs as the owner set it, with `-o BatchMode=yes` added, and git with
/// `GIT_TERMINAL_PROMPT=0`. A remote that would ask for a passphrase fails
/// at once with `board::sync::failed`, whose hint names ssh-agent, rather
/// than waiting for the deadline; the same remote asking nothing syncs.
#[test]
fn a_remote_that_needs_a_prompt_fails_at_once_and_one_that_asks_nothing_syncs() {
    let sync = |prompts| {
        let (_remote, clone, tip) = asking(prompts);
        let repository = clone.open();
        let started = Instant::now();
        let synced = repository.sync(
            false,
            Deadline::after(Duration::from_secs(20)),
            Duration::ZERO,
        );
        let seen = std::fs::read_to_string(clone.workdir().join(".git/delayed-ssh.seen")).unwrap();
        (synced, started.elapsed(), seen, tip)
    };
    let (refused, took, seen, _) = sync(true);
    let refused = refused.unwrap_err();
    assert_eq!(refused.code(), Code::SyncFailed, "{refused}");
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert!(
        refused
            .code()
            .hint(&board_model::Fields::default())
            .contains("ssh-agent"),
        "{refused}"
    );
    let mut lines = seen.lines();
    let arguments = lines.next().unwrap();
    assert!(arguments.starts_with("-o BatchMode=yes "), "{arguments}");
    assert_eq!(lines.next(), Some("GIT_TERMINAL_PROMPT=0"));
    let (synced, _, seen, tip) = sync(false);
    assert_eq!(synced.unwrap().new, tip);
    assert!(seen.starts_with("-o BatchMode=yes "), "{seen}");
}

/// The command git runs for ssh keeps the owner's, and adds `BatchMode` only
/// for OpenSSH: not for a `simple` variant or for `PuTTY`'s `plink`.
#[test]
fn the_ssh_command_keeps_the_owners_and_adds_batch_mode_only_for_openssh() {
    let ssh = |config: &str| {
        let scenario = Scenario::new();
        scenario.write(".git/config", Item::Appended(config));
        scenario.open().ssh()
    };
    let command = |text: &str| crate::transport::Ssh(text.to_owned());
    assert_eq!(ssh(""), command("ssh -o BatchMode=yes"));
    assert_eq!(
        ssh("[core]\n\tsshCommand = ssh -i ~/.ssh/work\n"),
        command("ssh -i ~/.ssh/work -o BatchMode=yes")
    );
    assert_eq!(
        ssh("[core]\n\tsshCommand = /bin/my-ssh\n[ssh]\n\tvariant = simple\n"),
        command("/bin/my-ssh")
    );
    assert_eq!(
        ssh("[core]\n\tsshCommand = plink -batch\n"),
        command("plink -batch")
    );
}

/// A program that `GIT_SSH` names, which git runs without a shell, is quoted
/// whole, with `BatchMode` added only for OpenSSH. An empty one names no
/// program, so git's own `ssh` runs. gix reads `GIT_SSH` as this config key.
/// The test expects neither `GIT_SSH` nor `GIT_SSH_COMMAND` in its
/// environment, because gix lets them override the repository's config.
#[test]
fn a_git_ssh_program_is_quoted_whole_and_an_empty_one_leaves_plain_ssh() {
    let ssh = |program: &str| {
        let scenario = Scenario::new();
        let config = format!("[gitoxide \"ssh\"]\n\tcommandWithoutShellFallback = {program}\n");
        scenario.write(".git/config", Item::Appended(&config));
        scenario.open().ssh()
    };
    let command = |text: &str| crate::transport::Ssh(text.to_owned());
    assert_eq!(
        ssh("/opt/it's/ssh"),
        command("'/opt/it'\\''s/ssh' -o BatchMode=yes")
    );
    assert_eq!(ssh("/usr/bin/plink"), command("'/usr/bin/plink'"));
    assert_eq!(ssh(""), command("ssh -o BatchMode=yes"));
}

/// Fetching a clone's upstream brings the remote's new commit and moves the
/// remote-tracking ref to it, and leaves HEAD where it was.
#[test]
fn fetching_the_upstream_brings_the_remote_commit_and_leaves_head() {
    let remote = Scenario::new();
    let first = remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let second = remote.commit(&[("a.json", "[]")]);
    let missing = clone.open().commit(second);
    assert!(
        matches!(missing, Err(crate::GitError::NoCommit { .. })),
        "{missing:?}"
    );
    clone
        .open()
        .fetch_upstream(Deadline::after(GIT_DEADLINE))
        .unwrap();
    assert_eq!(clone.open().commit(second).unwrap(), second);
    let tracking = clone.workdir().join(".git/refs/remotes/origin/main");
    assert_eq!(
        std::fs::read_to_string(tracking).unwrap(),
        format!("{second}\n")
    );
    assert_eq!(clone.head().unwrap().id, first);
}

/// A `sync.lock` file left by a process that was killed holds nothing: the
/// kernel dropped its lock with the process.
#[test]
fn a_sync_lock_file_left_by_a_dead_process_does_not_make_the_next_sync_busy() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    clone.write(".git/sync.lock", Item::File("999999\n"));
    let synced = clone
        .open()
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert_eq!(synced.attempts, 1);
}

/// A lock held by a live sync refuses a second at once and is admitted
/// once the first lets go.
#[test]
fn a_held_sync_lock_refuses_a_second_sync_busy_until_it_is_released() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let held = clone.flocked(".git/sync.lock");
    let busy = clone
        .open()
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert!(matches!(busy, crate::SyncError::Busy { .. }), "{busy:?}");
    drop(held);
    assert!(
        clone
            .open()
            .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
            .is_ok()
    );
}

/// A board lock held past a spent deadline is the sync timing out.
#[test]
fn a_sync_whose_deadline_is_spent_while_a_put_holds_the_board_lock_times_out() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let repository = clone.open();
    let _held = repository.lock(LOCK_WAIT).unwrap();
    let error = repository
        .sync(false, Deadline::after(Duration::ZERO), Duration::ZERO)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncTimeout, "{error}");
}

/// A repository with no commit that accepts pushes, standing in for a new
/// empty remote, and a clone of it that can commit, whose `main` follows
/// `origin/main` as `git clone` of an empty repository leaves it.
pub(super) fn empty_remote() -> (Scenario, Scenario) {
    let remote = Scenario::new();
    remote.accepting_pushes();
    let clone = Scenario::new();
    let config = format!(
        "[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
         [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n",
        remote.path()
    );
    clone.write(".git/config", Item::Appended(&config));
    clone.identified();
    (remote, clone)
}

/// The first sync of a clone of an empty remote creates the remote's
/// branch at HEAD; the next sync finds it there and changes nothing.
#[test]
fn the_first_sync_of_a_clone_of_an_empty_remote_creates_its_branch() {
    let (remote, clone) = empty_remote();
    let first = clone.commit(&[("a.json", "{}")]);
    let repository = clone.open();
    let synced = repository
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert_eq!(
        synced,
        Synced {
            upstream: repository.upstream().unwrap(),
            fetched: first,
            old: Some(first),
            new: first,
            merged: false,
            conflicts: Vec::new(),
            pins: Vec::new(),
            failing: Vec::new(),
            pushed: true,
            attempts: 1,
            kept: Vec::new(),
        }
    );
    assert_eq!(remote.head().unwrap().id, first);
    let again = repository
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert_eq!((again.new, again.pushed, again.attempts), (first, false, 1));
    assert_eq!(clone.head().unwrap().id, first);
}

/// Git's stderr from a fetch, in a refusal.
fn stderr(error: &crate::SyncError) -> String {
    String::from_utf8_lossy(error.stderr()).into_owned()
}

/// A remote git cannot reach still fails as the fetch did, with git's
/// stderr, after the check for a missing branch; the same clone pointed at a
/// reachable empty remote creates its branch.
#[test]
fn an_unreachable_remote_still_fails_with_the_fetchs_stderr_and_a_reachable_one_is_admitted() {
    let (_remote, clone) = empty_remote();
    clone.commit(&[("a.json", "{}")]);
    let (_other, reachable) = empty_remote();
    reachable.commit(&[("a.json", "{}")]);
    clone.unreachable_origin();
    let error = clone
        .open()
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncFailed, "{error}");
    assert!(error.to_string().contains("fetch"), "{error}");
    assert!(
        stderr(&error).contains("/nowhere/at/all"),
        "{}",
        stderr(&error)
    );
    let synced = reachable
        .open()
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert!(synced.pushed);
}

/// Another clone creates the branch between this sync's check and its
/// push: the push is rejected, and the next round fetches the other
/// clone's first commit, merges it from an empty base and pushes. A stand-in
/// for git-upload-pack pushes the other clone's commit right after it
/// answers the check, which is the second time git asks the remote.
#[test]
fn a_branch_another_clone_creates_after_the_check_is_merged_on_the_next_round() {
    let (remote, clone) = empty_remote();
    let other = Scenario::new();
    other.write(
        ".git/config",
        Item::Appended(&format!("[remote \"origin\"]\n\turl = {}\n", remote.path())),
    );
    let theirs = other.commit(&[("b.json", "[]")]);
    let ours = clone.commit(&[("a.json", "{}")]);
    let count = clone.workdir().join(".git/asked");
    let script = format!(
        "#!/bin/sh\n\
         n=$(( $(cat '{count}' 2>/dev/null || echo 0) + 1 ))\n\
         echo $n > '{count}'\n\
         git upload-pack \"$@\"\n\
         status=$?\n\
         if [ $n = 2 ]; then\n\
         env -u GIT_DIR -u GIT_PROTOCOL git -C '{other}' push -q origin HEAD:refs/heads/main >/dev/null 2>&1\n\
         fi\n\
         exit $status\n",
        count = count.display(),
        other = other.path(),
    );
    let upload = clone.workdir().join(".git/upload-pack");
    clone
        .write(".git/upload-pack", Item::Executable(&script))
        .write(
            ".git/config",
            Item::Appended(&format!(
                "[remote \"origin\"]\n\tuploadpack = {}\n",
                upload.display()
            )),
        );
    let synced = clone
        .open()
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert_eq!(synced.fetched, theirs);
    assert!(synced.merged && synced.pushed, "{synced:?}");
    assert_eq!(synced.attempts, 2);
    let head = clone.head().unwrap();
    assert_eq!(head.parents, vec![ours, theirs]);
    assert_eq!(remote.head().unwrap().id, head.id);
}

/// How long [`Repository::sync_unless_fetched`] counts a fetch as fresh in
/// these tests.
const WITHIN: Duration = Duration::from_secs(60);

/// A clone of a remote with one commit, synced once so its `FETCH_HEAD`
/// is fresh, and the remote's next commit, which the clone has not fetched.
fn fetched_then_moved() -> (Scenario, Scenario, ObjectId, ObjectId) {
    let remote = Scenario::new();
    let first = remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    clone
        .open()
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    let second = remote.commit(&[("a.json", "{}"), ("b.json", "[]")]);
    (remote, clone, first, second)
}

fn unless_fetched(clone: &Scenario, push: bool, within: Duration) -> Synced {
    clone
        .open()
        .sync_unless_fetched(push, within, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap()
}

#[test]
fn a_sync_within_the_window_after_a_fetch_runs_no_fetch_and_one_with_a_zero_window_fetches() {
    let (_remote, clone, first, second) = fetched_then_moved();
    let skipped = unless_fetched(&clone, false, WITHIN);
    assert_eq!(
        (skipped.fetched, skipped.old, skipped.new, skipped.attempts),
        (first, Some(first), first, 0),
        "{skipped:?}"
    );
    assert_eq!(clone.head().unwrap().id, first);
    let synced = unless_fetched(&clone, false, Duration::ZERO);
    assert_eq!((synced.new, synced.attempts), (second, 1), "{synced:?}");
    assert_eq!(clone.head().unwrap().id, second);
}

#[test]
fn a_clone_never_fetched_or_whose_last_fetch_failed_syncs_in_full() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let second = remote.commit(&[("a.json", "{}"), ("b.json", "[]")]);
    assert!(!clone.workdir().join(".git/FETCH_HEAD").exists());
    assert_eq!(unless_fetched(&clone, false, WITHIN).new, second);
    // A fetch that fails after reaching the remote leaves FETCH_HEAD empty.
    clone.write(".git/FETCH_HEAD", Item::Fresh(""));
    let third = remote.commit(&[("a.json", "{}"), ("b.json", "[]"), ("c.json", "[]")]);
    assert_eq!(unless_fetched(&clone, false, WITHIN).new, third);
}

/// `FETCH_HEAD` rewritten with the same bytes and dated an hour ago, or
/// an hour ahead when `ahead`, as [`Item::File`] and [`Item::Ahead`] date
/// a file.
fn redated(clone: &Scenario, ahead: bool) {
    let path = clone.workdir().join(".git/FETCH_HEAD");
    let text = std::fs::read_to_string(path).unwrap();
    let item = if ahead {
        Item::Ahead(&text)
    } else {
        Item::File(&text)
    };
    clone.write(".git/FETCH_HEAD", item);
}

#[test]
fn a_fetch_older_than_the_window_or_dated_ahead_syncs_in_full_and_a_younger_one_is_skipped() {
    let (remote, clone, first, second) = fetched_then_moved();
    assert_eq!(unless_fetched(&clone, false, WITHIN).new, first);
    redated(&clone, false);
    assert_eq!(unless_fetched(&clone, false, WITHIN).new, second);
    let third = remote.commit(&[("a.json", "{}"), ("b.json", "[]"), ("c.json", "[]")]);
    redated(&clone, true);
    assert_eq!(unless_fetched(&clone, false, WITHIN).new, third);
}

#[test]
fn a_fetched_commit_head_lacks_is_integrated_within_the_window_and_one_it_holds_is_not_fetched_again()
 {
    let (remote, clone, first, _) = fetched_then_moved();
    // A fetch by another program leaves the tracking ref ahead of HEAD.
    let repository = clone.open();
    let upstream = repository.upstream().unwrap();
    let deadline = Deadline::after(GIT_DEADLINE);
    crate::transport::fetch(
        clone.workdir(),
        &upstream,
        &repository.ssh(),
        repository.maintenance(),
        deadline,
    )
    .unwrap();
    let third = remote.commit(&[("a.json", "{}"), ("b.json", "[]"), ("c.json", "[]")]);
    let synced = unless_fetched(&clone, false, WITHIN);
    assert_eq!(
        (synced.old, synced.new, synced.attempts),
        (Some(first), third, 1),
        "{synced:?}"
    );
    remote.commit(&[("d.json", "[]")]);
    assert_eq!(unless_fetched(&clone, false, WITHIN).new, third);
}

#[test]
fn a_sync_that_pushes_skips_a_fresh_fetch_of_head_and_syncs_once_head_is_ahead_or_the_window_passed()
 {
    let (remote, clone, first, second) = fetched_then_moved();
    let skipped = unless_fetched(&clone, true, WITHIN);
    assert_eq!(
        (skipped.new, skipped.pushed, skipped.attempts),
        (first, false, 0),
        "{skipped:?}"
    );
    redated(&clone, false);
    let synced = unless_fetched(&clone, true, WITHIN);
    assert_eq!((synced.new, synced.attempts), (second, 1), "{synced:?}");
    // A commit to push puts HEAD ahead of the fresh fetch, so it is pushed.
    remote.accepting_pushes();
    clone.identified();
    let ours = clone.commit(&[("a.json", "{}"), ("b.json", "[]"), ("c.json", "[]")]);
    clone.write("c.json", Item::File("[]"));
    let pushed = unless_fetched(&clone, true, WITHIN);
    assert_eq!(
        (pushed.new, pushed.pushed, pushed.attempts),
        (ours, true, 1),
        "{pushed:?}"
    );
    assert_eq!(remote.head().unwrap().id, ours);
    // The push moved the tracking ref past the commit FETCH_HEAD names, so
    // the next sync fetches; without push, HEAD ahead of that fresh fetch
    // then has nothing to fetch.
    let fetched = unless_fetched(&clone, false, WITHIN);
    assert_eq!((fetched.new, fetched.attempts), (ours, 1), "{fetched:?}");
    let ahead = clone.commit(&[
        ("a.json", "{}"),
        ("b.json", "[]"),
        ("c.json", "[]"),
        ("d.json", "[]"),
    ]);
    clone.write("d.json", Item::File("[]"));
    let kept = unless_fetched(&clone, false, WITHIN);
    assert_eq!((kept.new, kept.attempts), (ahead, 0), "{kept:?}");
}

#[test]
fn a_sync_refused_as_rewound_is_refused_again_within_the_window_with_or_without_push() {
    for push in [false, true] {
        let (remote, clone, first, _) = fetched_then_moved();
        clone.identified();
        remote.write(".git/refs/heads/main", Item::Deleted);
        let rewritten = remote.commit(&[("a.json", "{\"rewritten\": true}")]);
        let refused = clone
            .open()
            .sync(push, Deadline::after(GIT_DEADLINE), Duration::ZERO)
            .unwrap_err();
        assert_eq!(refused.code(), Code::SyncRewound, "{refused}");
        // The refusal put the tracking ref back and left FETCH_HEAD naming
        // the rewritten commit, written a moment ago.
        let fetch_head = std::fs::read_to_string(clone.workdir().join(".git/FETCH_HEAD")).unwrap();
        assert!(
            fetch_head.starts_with(&rewritten.to_string()),
            "{fetch_head}"
        );
        let again = clone
            .open()
            .sync_unless_fetched(push, WITHIN, Deadline::after(GIT_DEADLINE), Duration::ZERO)
            .unwrap_err();
        assert_eq!(again.code(), Code::SyncRewound, "push {push}: {again}");
        assert_eq!(clone.head().unwrap().id, first);
    }
}

#[test]
fn a_fetch_that_failed_is_never_counted_as_fresh_and_one_that_succeeded_is() {
    let (_remote, clone, first, second) = fetched_then_moved();
    // git cannot move the tracking ref while its lock file is there, so the
    // fetch fails after it reached the remote.
    let lock = ".git/refs/remotes/origin/main.lock";
    clone.write(lock, Item::Fresh(""));
    let failed = clone
        .open()
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert_eq!(failed.code(), Code::SyncFailed, "{failed}");
    clone.write(lock, Item::Deleted);
    let synced = unless_fetched(&clone, false, WITHIN);
    assert_eq!((synced.new, synced.attempts), (second, 1), "{synced:?}");
    let skipped = unless_fetched(&clone, false, WITHIN);
    assert_eq!((skipped.new, skipped.attempts), (second, 0), "{skipped:?}");
    assert_ne!(first, second);
}

#[test]
fn a_clone_skipped_within_the_window_is_refused_as_a_full_sync_is_once_mid_merge_or_shallow() {
    for (blocker, code) in [
        (".git/MERGE_HEAD", Code::SyncMerging),
        (".git/shallow", Code::SyncShallow),
    ] {
        let (_remote, clone, first, _) = fetched_then_moved();
        let skipped = unless_fetched(&clone, false, WITHIN);
        assert_eq!((skipped.new, skipped.attempts), (first, 0), "{blocker}");
        clone.write(blocker, Item::Fresh(&format!("{first}\n")));
        let error = clone
            .open()
            .sync_unless_fetched(false, WITHIN, Deadline::after(GIT_DEADLINE), Duration::ZERO)
            .unwrap_err();
        assert_eq!(error.code(), code, "{blocker}: {error}");
    }
}

#[test]
fn a_partial_clone_skipped_within_the_window_is_refused_as_shallow_once_marked_partial() {
    let (_remote, clone, first, _) = fetched_then_moved();
    assert_eq!(unless_fetched(&clone, false, WITHIN).new, first);
    clone.write(
        ".git/config",
        Item::Appended("[remote \"origin\"]\n\tpromisor = true\n"),
    );
    let error = clone
        .open()
        .sync_unless_fetched(false, WITHIN, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncShallow, "{error}");
}

/// A remote holding a.json and b.json at "0", and a clone of it whose
/// index holds `staged` at `path` while the file on disk holds HEAD's "0",
/// as `git add` followed by putting the file back leaves it.
fn staged_at(path: &str, staged: &str) -> (Scenario, Scenario) {
    let remote = Scenario::new();
    remote.identified().accepting_pushes();
    remote.commit(&[("a.json", "0"), ("b.json", "0")]);
    let clone = Scenario::clone_of(&remote);
    clone.identified();
    let head = clone.head().unwrap().id;
    let mut files = vec![("a.json", "0"), ("b.json", "0")];
    files.retain(|(at, _)| *at != path);
    files.push((path, staged));
    clone.track(clone.commit(&files));
    clone.write(".git/refs/heads/main", Item::File(&format!("{head}\n")));
    (remote, clone)
}

fn plain_sync(clone: &Scenario) -> Result<Synced, crate::SyncError> {
    clone
        .open()
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
}

#[test]
fn a_plain_sync_refuses_a_staged_change_at_a_path_the_remote_changed_and_keeps_the_index() {
    let (remote, clone) = staged_at("a.json", "9");
    let head = clone.head().unwrap().id;
    remote.commit(&[("a.json", "1"), ("b.json", "0")]);
    let index = clone.index();
    assert_eq!(index["a.json"], clone.blob("9"));
    let error = plain_sync(&clone).unwrap_err();
    assert_eq!(error.code(), Code::SyncEdited, "{error}");
    assert_eq!(
        error.to_string(),
        "a.json has a change staged in git's index here and changed on the remote"
    );
    assert_eq!(clone.head().unwrap().id, head);
    assert_eq!(clone.index(), index);
    assert_eq!(
        std::fs::read_to_string(clone.workdir().join("a.json")).unwrap(),
        "0"
    );
}

#[test]
fn a_plain_sync_keeps_a_staged_change_at_a_path_the_remote_did_not_change() {
    let (remote, clone) = staged_at("b.json", "9");
    let tip = remote.commit(&[("a.json", "1"), ("b.json", "0")]);
    plain_sync(&clone).unwrap();
    assert_eq!(clone.head().unwrap().id, tip);
    assert_eq!(clone.index()["b.json"], clone.blob("9"));
    assert_eq!(clone.index()["a.json"], clone.blob("1"));
}

#[test]
fn a_plain_sync_admits_a_staged_blob_that_is_the_remotes_new_one() {
    let (remote, clone) = staged_at("a.json", "1");
    let tip = remote.commit(&[("a.json", "1"), ("b.json", "0")]);
    plain_sync(&clone).unwrap();
    assert_eq!(clone.head().unwrap().id, tip);
    assert_eq!(clone.index()["a.json"], clone.blob("1"));
    assert_eq!(
        std::fs::read_to_string(clone.workdir().join("a.json")).unwrap(),
        "1"
    );
}

/// Board's fetch hides every ref but branches and remote-tracking refs from
/// git's check of the fetched objects. A fetched commit whose parent the
/// clone holds only under another namespace, as another tool's `refs/t3` holds
/// commits, still passes the check: git walks on to a branch it can see.
#[test]
fn a_fetch_whose_history_joins_only_a_hidden_ref_still_succeeds() {
    let remote = Scenario::new();
    let first = remote.commit(&[("a.json", "{}")]);
    let second = remote.commit(&[("a.json", "{}"), ("b.json", "[]")]);
    let clone = Scenario::clone_of(&remote);
    // The clone holds `second`, but only `refs/t3/hidden` names it.
    clone
        .write(".git/refs/heads/main", Item::File(&format!("{first}\n")))
        .write(
            ".git/refs/remotes/origin/main",
            Item::File(&format!("{first}\n")),
        )
        .write(".git/refs/t3/hidden", Item::File(&format!("{second}\n")))
        .write("b.json", Item::Deleted)
        .track(first);
    let third = remote.commit(&[("a.json", "{}"), ("b.json", "[]"), ("c.json", "[]")]);
    let synced = clone
        .open()
        .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert_eq!((synced.fetched, synced.new), (third, third), "{synced:?}");
}

fn git_in(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// If the remote branch is rewound to an ancestor between fetch and push,
/// `--force-with-lease` rejects the push instead of fast-forwarding unscanned
/// commits: `Plain` then refuses as `board::sync::rewound`, while
/// `AcceptRewrite` re-integrates and re-checks the expanded commit range.
#[test]
fn a_remote_rewound_between_fetch_and_push_is_rejected_by_lease() {
    let remote = Scenario::new();
    remote.identified().accepting_pushes();
    let first = remote.commit(&[("a.json", "1")]);
    let second = remote.commit(&[("a.json", "1"), ("b.json", "2")]);

    // Plain mode: rewind between fetch and push -> lease rejects -> retry sees rewound.
    let clone = Scenario::clone_of(&remote);
    clone.identified();
    let third = clone.commit(&[("a.json", "1"), ("b.json", "2"), ("c.json", "3")]);
    clone.track(third);
    let mut seen: Vec<(Option<ObjectId>, ObjectId)> = Vec::new();
    let err = clone
        .open()
        .sync_in_checking(
            crate::SyncMode::Plain,
            true,
            Deadline::after(GIT_DEADLINE),
            Duration::ZERO,
            &mut |pushing| -> Result<(), std::convert::Infallible> {
                seen.push((pushing.fetched, pushing.new));
                if seen.len() == 1 {
                    // Rewind remote back to `first`, an ancestor of `third`.
                    git_in(
                        remote.workdir(),
                        &["update-ref", "refs/heads/main", &first.to_string()],
                    );
                }
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.code(), Code::SyncRewound, "{err}");
    assert_eq!(seen, vec![(Some(second), third)]);
    assert_eq!(remote.head().unwrap().id, first);

    // AcceptRewrite mode: rewind between fetch and push -> lease rejects ->
    // retry re-fetches `first`, re-runs check over `(Some(first), third)`, and pushes.
    let remote2 = Scenario::new();
    remote2.identified().accepting_pushes();
    let r_first = remote2.commit(&[("a.json", "1")]);
    let r_second = remote2.commit(&[("a.json", "1"), ("b.json", "2")]);
    let clone2 = Scenario::clone_of(&remote2);
    clone2.identified();
    let r_third = clone2.commit(&[("a.json", "1"), ("b.json", "2"), ("c.json", "3")]);
    clone2.track(r_third);
    let mut seen2: Vec<(Option<ObjectId>, ObjectId)> = Vec::new();
    let synced = clone2
        .open()
        .sync_in_checking(
            crate::SyncMode::AcceptRewrite,
            true,
            Deadline::after(GIT_DEADLINE),
            Duration::ZERO,
            &mut |pushing| -> Result<(), std::convert::Infallible> {
                seen2.push((pushing.fetched, pushing.new));
                if seen2.len() == 1 {
                    git_in(
                        remote2.workdir(),
                        &["update-ref", "refs/heads/main", &r_first.to_string()],
                    );
                }
                Ok(())
            },
        )
        .unwrap()
        .unwrap();
    assert!(synced.pushed);
    assert_eq!(synced.attempts, 2);
    assert_eq!(
        seen2,
        vec![(Some(r_second), r_third), (Some(r_first), r_third)]
    );
    assert_eq!(remote2.head().unwrap().id, r_third);
}

/// Even when `push.followTags = true` is configured in the repository,
/// `board sync` passes `-c push.followTags=false` and `--no-follow-tags` so
/// annotated tags are never pushed.
#[test]
fn push_follow_tags_in_repo_config_does_not_push_annotated_tags() {
    let remote = Scenario::new();
    remote.identified().accepting_pushes();
    remote.commit(&[("a.json", "1")]);
    let clone = Scenario::clone_of(&remote);
    clone.identified();
    clone.write(
        ".git/config",
        Item::Appended("[push]\n\tfollowTags = true\n"),
    );
    let tip = clone.commit(&[("a.json", "1"), ("b.json", "2")]);
    clone.track(tip);
    git_in(clone.workdir(), &["tag", "-a", "v1", "-m", "annotated tag"]);
    let synced = clone
        .open()
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap();
    assert!(synced.pushed);
    assert_eq!(remote.head().unwrap().id, tip);
    assert!(
        git_in(remote.workdir(), &["tag", "-l"]).is_empty(),
        "annotated tag must not be pushed"
    );
}

/// `outgoing_commits` includes added and modified gitlink (submodule) entries
/// with empty bytes so their paths are scanned, and skips unchanged gitlinks.
#[test]
fn outgoing_commits_includes_added_and_modified_gitlinks() {
    let repo = Scenario::new();
    repo.identified();
    let base = repo.commit(&[("a.json", "1")]);
    repo.track(base);

    let sub_a = "1111111111111111111111111111111111111111";
    let sub_b = "2222222222222222222222222222222222222222";
    git_in(
        repo.workdir(),
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{sub_a},deps/submod"),
        ],
    );
    git_in(repo.workdir(), &["commit", "-q", "-m", "add submodule"]);
    let added = ObjectId::from_hex(&git_in(repo.workdir(), &["rev-parse", "HEAD"])).unwrap();

    // Unchanged commit touching another file should not re-emit deps/submod.
    repo.write("b.json", Item::File("2"));
    git_in(repo.workdir(), &["add", "b.json"]);
    git_in(repo.workdir(), &["commit", "-q", "-m", "add b"]);
    let untouched = ObjectId::from_hex(&git_in(repo.workdir(), &["rev-parse", "HEAD"])).unwrap();

    // Modifying the gitlink commit OID re-emits deps/submod.
    git_in(
        repo.workdir(),
        &[
            "update-index",
            "--cacheinfo",
            &format!("160000,{sub_b},deps/submod"),
        ],
    );
    git_in(repo.workdir(), &["commit", "-q", "-m", "bump submodule"]);
    let bumped = ObjectId::from_hex(&git_in(repo.workdir(), &["rev-parse", "HEAD"])).unwrap();

    let commits = repo
        .open()
        .outgoing_commits(&crate::Pushing {
            fetched: Some(base),
            new: bumped,
        })
        .unwrap();
    assert_eq!(commits.len(), 3);
    assert_eq!(commits[0].commit, added);
    assert_eq!(commits[0].files.len(), 1);
    assert_eq!(commits[0].files[0].path, "deps/submod");
    assert!(matches!(
        commits[0].files[0].blob,
        crate::OutgoingBlob::Read {
            ref bytes,
            ref old,
        } if bytes.is_empty() && old.is_empty()
    ));

    assert_eq!(commits[1].commit, untouched);
    assert_eq!(
        commits[1]
            .files
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        vec!["b.json"]
    );

    assert_eq!(commits[2].commit, bumped);
    assert_eq!(
        commits[2]
            .files
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        vec!["deps/submod"]
    );
}
