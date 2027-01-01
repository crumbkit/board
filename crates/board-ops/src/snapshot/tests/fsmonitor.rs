//! Integration tests for the optional `git fsmonitor--daemon` zero-walk fast path.

#![allow(
    clippy::disallowed_methods,
    reason = "integration test manages a real git fsmonitor--daemon process and temp files"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use board_index::Index;
use board_model::LogicalPath;

use crate::Board;
use crate::refs::Absent;
use crate::search::compile;
use crate::snapshot::Need;
use crate::tests::{PROJECT_SCHEMA, TASK_SCHEMA, task};

struct FsMonitorDaemon(PathBuf);

impl FsMonitorDaemon {
    fn start(dir: &Path) -> Self {
        let status = Command::new("git")
            .args(["-C", &dir.to_string_lossy(), "fsmonitor--daemon", "start"])
            .status()
            .unwrap();
        assert!(status.success(), "git fsmonitor--daemon start failed");
        Self(dir.to_path_buf())
    }

    fn stop(&self) {
        let _ = Command::new("git")
            .args(["-C", &self.0.to_string_lossy(), "fsmonitor--daemon", "stop"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

impl Drop for FsMonitorDaemon {
    fn drop(&mut self) {
        self.stop();
    }
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

fn make_board_in_tmp() -> tempfile::TempDir {
    // Keep socket path well under macOS AF_UNIX 104-byte sun_path limit.
    let dir = tempfile::Builder::new()
        .prefix("bfsm-")
        .tempdir_in("/tmp")
        .unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    for sub in [
        ".board/types/lr/task",
        ".board/types/lr/project",
        "projects",
        "tasks",
    ] {
        std::fs::create_dir_all(root.join(sub)).unwrap();
    }
    std::fs::write(
        root.join(".board/board.json"),
        r#"{"$type": "board/config/v1"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join(".board/types/lr/task/v1.schema.json"),
        TASK_SCHEMA,
    )
    .unwrap();
    std::fs::write(
        root.join(".board/types/lr/project/v1.schema.json"),
        PROJECT_SCHEMA,
    )
    .unwrap();
    std::fs::write(
        root.join("projects/p.json"),
        r#"{"$type": "lr/project/v1"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("tasks/a.json"),
        task(r#", "note": "alpha", "project": "/projects/p""#),
    )
    .unwrap();
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            "init",
        ],
    );
    dir
}

fn open_built(dir: &Path) -> Board {
    let mut board = Board::open(dir, None).unwrap();
    board.build = "test";
    board
}

fn query_rows(board: &Board, sql: &str, cache: &Path) -> Vec<Vec<serde_json::Value>> {
    board.query(sql, 100, None, Some(cache)).unwrap().rows
}

#[test]
fn fsmonitor_zero_walk_fast_path_and_command_parity() {
    let dir = make_board_in_tmp();
    let root = dir.path();
    let cache = tempfile::tempdir().unwrap();
    let cold_cache = tempfile::tempdir().unwrap();
    let baseline = open_built(root);
    let entries_sql = "SELECT path, logical, kind, status, change FROM entries ORDER BY path";
    let base_entries = query_rows(&baseline, entries_sql, cold_cache.path());
    let base_check = baseline
        .check(None, Some(cold_cache.path()))
        .unwrap()
        .entries;
    let tasks_path: LogicalPath = "/tasks".parse().unwrap();
    let base_ls = (
        baseline
            .ls(&LogicalPath::root(), Some(cold_cache.path()))
            .unwrap()
            .listed,
        baseline
            .ls(&tasks_path, Some(cold_cache.path()))
            .unwrap()
            .listed,
    );
    let alpha = compile(&crate::search::parse("alpha").unwrap(), None).unwrap();
    let base_search = baseline
        .search(&alpha, 100, None, Some(cold_cache.path()))
        .unwrap()
        .results;
    assert_eq!(base_search.len(), 1);
    let refs_paths: Vec<LogicalPath> = vec!["/tasks/a".parse().unwrap()];
    let refs_fields = vec!["/$type".to_owned()];
    let refs_of = |b: &Board, c: &Path| -> Vec<_> {
        b.refs(&refs_paths, Absent::Refuse, &refs_fields, None, Some(c))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let base_refs = refs_of(&baseline, cold_cache.path());

    let daemon = FsMonitorDaemon::start(root);
    let board1 = open_built(root);
    let snap1 = board1
        .snapshot(board1.index(Some(cache.path())).unwrap(), None, Need::VIEW)
        .unwrap();
    assert!(snap1.report.work.wrote);
    let writer = Index::open(Some(cache.path()), board1.repository().path())
        .unwrap()
        .deferred()
        .unwrap();
    assert!(writer.fsmonitor(&board1.slot_digest()).unwrap().is_some());
    drop(writer);

    let board2 = open_built(root);
    let snap2 = board2
        .snapshot(board2.index(Some(cache.path())).unwrap(), None, Need::CHECK)
        .unwrap();
    assert!(!snap2.report.work.wrote);
    assert_eq!(
        (
            snap2.report.work.decided,
            snap2.report.work.hashed,
            board2.repository().directories_listed()
        ),
        (0, 0, 0)
    );
    assert_eq!(snap2.report.entries, base_check);

    let board3 = open_built(root);
    assert_eq!(query_rows(&board3, entries_sql, cache.path()), base_entries);
    assert_eq!(
        board3
            .search(&alpha, 100, None, Some(cache.path()))
            .unwrap()
            .results,
        base_search
    );
    assert_eq!(
        (
            board3
                .ls(&LogicalPath::root(), Some(cache.path()))
                .unwrap()
                .listed,
            board3.ls(&tasks_path, Some(cache.path())).unwrap().listed,
        ),
        base_ls
    );
    assert_eq!(refs_of(&board3, cache.path()), base_refs);
    drop(daemon);
}

#[test]
fn fsmonitor_invalidates_on_edit_create_stage_and_delete() {
    let dir = make_board_in_tmp();
    let root = dir.path();
    let cache = tempfile::tempdir().unwrap();
    let daemon = FsMonitorDaemon::start(root);
    let _ = query_rows(&open_built(root), "SELECT path FROM entries", cache.path());

    // Modify existing file.
    std::fs::write(
        root.join("tasks/a.json"),
        task(r#", "note": "bravo", "project": "/projects/p""#),
    )
    .unwrap();
    let bravo = compile(&crate::search::parse("bravo").unwrap(), None).unwrap();
    assert_eq!(
        open_built(root)
            .search(&bravo, 100, None, Some(cache.path()))
            .unwrap()
            .results
            .len(),
        1
    );
    let warm = open_built(root);
    let snap = warm
        .snapshot(warm.index(Some(cache.path())).unwrap(), None, Need::VIEW)
        .unwrap();
    assert!(!snap.report.work.wrote);
    assert_eq!(warm.repository().directories_listed(), 0);

    // Create untracked file.
    std::fs::write(
        root.join("tasks/b.json"),
        task(r#", "note": "charlie", "project": "/projects/p""#),
    )
    .unwrap();
    let sql_b = "SELECT path FROM entries WHERE path = 'tasks/b.json'";
    assert_eq!(query_rows(&open_built(root), sql_b, cache.path()).len(), 1);

    // Stage (.git/index change) invalidates fast path.
    let pre = open_built(root);
    let _ = pre
        .snapshot(pre.index(Some(cache.path())).unwrap(), None, Need::VIEW)
        .unwrap();
    let stamp_before = pre.repository().git_stamp().unwrap();
    git(root, &["add", "tasks/b.json"]);
    let post = open_built(root);
    assert_ne!(post.repository().git_stamp().unwrap(), stamp_before);
    let snap_post = post
        .snapshot(post.index(Some(cache.path())).unwrap(), None, Need::VIEW)
        .unwrap();
    assert!(post.repository().directories_listed() > 0 || snap_post.report.work.wrote);

    // Delete file invalidates fast path.
    std::fs::remove_file(root.join("tasks/b.json")).unwrap();
    assert_eq!(query_rows(&open_built(root), sql_b, cache.path()).len(), 0);
    drop(daemon);
}

#[test]
fn fsmonitor_invalidates_on_excludes_gitignore_and_daemon_stop() {
    let dir = make_board_in_tmp();
    let root = dir.path();
    let cache = tempfile::tempdir().unwrap();
    let daemon = FsMonitorDaemon::start(root);
    let _ = query_rows(&open_built(root), "SELECT path FROM entries", cache.path());

    // .git/info/exclude invalidation.
    std::fs::write(root.join("tasks/c.json"), task(r#", "note": "delta""#)).unwrap();
    let sql_c = "SELECT path FROM entries WHERE path = 'tasks/c.json'";
    assert_eq!(query_rows(&open_built(root), sql_c, cache.path()).len(), 1);
    std::fs::write(root.join(".git/info/exclude"), "tasks/c.json\n").unwrap();
    assert_eq!(query_rows(&open_built(root), sql_c, cache.path()).len(), 0);

    // .gitignore invalidation.
    std::fs::write(root.join("tasks/d.json"), task(r#", "note": "echo""#)).unwrap();
    let sql_d = "SELECT path FROM entries WHERE path = 'tasks/d.json'";
    assert_eq!(query_rows(&open_built(root), sql_d, cache.path()).len(), 1);
    std::fs::write(root.join(".gitignore"), "tasks/d.json\n").unwrap();
    assert_eq!(query_rows(&open_built(root), sql_d, cache.path()).len(), 0);

    // Stopping daemon falls back transparently.
    daemon.stop();
    let sql_a = "SELECT path FROM entries WHERE path = 'tasks/a.json'";
    assert_eq!(query_rows(&open_built(root), sql_a, cache.path()).len(), 1);
}
