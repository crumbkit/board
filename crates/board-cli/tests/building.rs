//! The first run over a large board whose index holds nothing yet says on
//! stderr that it builds the index from nothing, and a later run says
//! nothing (docs/architecture/index.md, Building from nothing).
//!
//! Each case builds an index over 7,000 tracked files, which took 5 to 12 s
//! a case in an unoptimised test build, so the cases are ignored here and
//! run in the slow lane (.github/workflows/slow.yml).
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "the test runs and kills the real binary, because only a child process shows what it writes to stderr while it works"
)]

use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use board_scenario::{Item, Scenario};

const CONFIG: &str = r#"{"$type": "board/config/v1"}"#;

/// The note over a board whose git index tracks 7,000 files.
const NOTE: &str = "note: building this board's index from nothing (7,000 tracked files); this can take a minute or more, and later runs reuse it\n";

/// A board whose git index tracks 7,000 files: its config and 6,999
/// Markdown notes, each with its own text.
fn large() -> Scenario {
    let scenario = Scenario::board();
    let notes: Vec<(String, String)> = (0..6_999)
        .map(|n| (format!("notes/{n}.md"), format!("# Note {n}\n")))
        .collect();
    for (path, text) in &notes {
        scenario.write(path, Item::File(text));
    }
    let mut files: Vec<(&str, &str)> = notes
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    files.push((".board/board.json", CONFIG));
    let commit = scenario.commit(&files);
    scenario.track(commit);
    scenario
}

/// `board` with `arguments` in `root`, keeping its index under the cache
/// directory `cache` inside the repository's `.git`.
fn board(root: &Path, cache: &str, arguments: &[&str]) -> Command {
    let cache = root.join(".git").join(cache);
    let mut command = Command::new(env!("CARGO_BIN_EXE_board"));
    command
        .args(arguments)
        .current_dir(root)
        .env("XDG_CACHE_HOME", &cache)
        .env("XDG_STATE_HOME", &cache)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// What a finished run printed on stdout and stderr.
fn run(root: &Path, cache: &str, arguments: &[&str]) -> (String, String) {
    let output = board(root, cache, arguments).output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "board failed:\n{stderr}");
    (stdout, stderr)
}

#[test]
#[ignore = "builds an index over 7,000 files; the slow lane runs it"]
fn a_cold_run_over_7_000_tracked_files_notes_the_build_once_and_the_warm_run_after_it_notes_nothing()
 {
    let scenario = large();
    let root = scenario.workdir();
    let (cold, noted) = run(root, "cache", &["ls", "/"]);
    assert_eq!(noted, NOTE);
    let (warm, quiet) = run(root, "cache", &["ls", "/"]);
    assert_eq!(quiet, "");
    assert_eq!(warm, cold);
}

#[test]
#[ignore = "builds an index over 7,000 files; the slow lane runs it"]
fn with_json_the_note_stays_on_stderr_and_stdout_is_what_a_warm_run_prints() {
    let scenario = large();
    let root = scenario.workdir();
    let (cold, noted) = run(root, "cache", &["ls", "/", "--json"]);
    assert_eq!(noted, NOTE);
    let (warm, quiet) = run(root, "cache", &["ls", "/", "--json"]);
    assert_eq!(quiet, "");
    assert_eq!(cold, warm);
    serde_json::from_str::<serde_json::Value>(&cold).unwrap();
}

#[test]
#[ignore = "builds an index over 7,000 files; the slow lane runs it"]
fn a_run_killed_after_the_note_leaves_the_next_run_to_note_and_build_again_from_nothing() {
    let scenario = large();
    let root = scenario.workdir();
    let mut child = board(root, "killed", &["ls", "/"]).spawn().unwrap();
    let mut first = String::new();
    BufReader::new(child.stderr.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    assert_eq!(first, NOTE);
    child.kill().unwrap();
    child.wait().unwrap();
    let (again, noted) = run(root, "killed", &["ls", "/"]);
    assert_eq!(noted, NOTE);
    let (fresh, _) = run(root, "fresh", &["ls", "/"]);
    assert_eq!(again, fresh);
}

#[test]
#[ignore = "builds an index over 7,000 files; the slow lane runs it"]
fn a_build_that_waits_for_another_process_and_runs_again_notes_once() {
    let scenario = large();
    let root = scenario.workdir().canonicalize().unwrap();
    let cache = root.join(".git/held");
    // Another process holds the new index's write lock for 3 s, so the
    // build's first attempt finds it busy, and the attempt that waits
    // starts again from an index that holds nothing.
    let holder = board_index::Index::open(Some(&cache), &root)
        .unwrap()
        .write()
        .unwrap();
    let released = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        holder.decide(Vec::new()).unwrap();
    });
    let (_, noted) = run(&root, "held", &["ls", "/"]);
    released.join().unwrap();
    let log = std::fs::read_to_string(cache.join("board/usage.jsonl")).unwrap();
    assert!(log.contains(r#""lock_ms""#), "the run did not wait: {log}");
    assert_eq!(noted, NOTE);
}
