//! A write scan's time grows in proportion to the lines still escaped
//! after four decodes, both when it refuses them and when HEAD holds them.
//! The bounds leave room for a slow machine: each case took over 15
//! seconds in a test build when its time grew with the square of the
//! lines.

use std::time::{Duration, Instant};

use board_model::{LogicalPath, canonical_json};
use serde_json::json;

use super::super::gitleaks;
use super::deep;
use crate::gitleaks::Gitleaks;
use crate::put::credential::{ESCAPE_DEPTH, Input, Scanning, scan};

/// A record with `lines` different strings, each still escaped after four
/// decodes, and a last string `last`.
fn record(lines: usize, last: &str) -> Vec<u8> {
    let mut strings: Vec<_> = (0..lines)
        .map(|at| json!(deep(&format!(" line {at}"))))
        .collect();
    strings.push(json!(last));
    canonical_json(&json!({"$type": "lr/note/v1", "lines": strings})).into_bytes()
}

#[test]
fn a_record_with_many_lines_still_escaped_is_refused_in_linear_time_naming_each_line() {
    let state = tempfile::tempdir().unwrap();
    let gitleaks = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(60),
    );
    let path: LogicalPath = "/notes/a".parse().unwrap();
    let bytes = record(8_000, "end");
    let files = [Scanning {
        path: &path,
        file: "notes/a.json",
        bytes: &bytes,
        old: None,
    }];
    let started = Instant::now();
    let (found, _) = scan(&gitleaks, &files, "", &[]).unwrap();
    let took = started.elapsed();
    assert_eq!(found.len(), 8_000);
    assert!(found.iter().all(|(_, found)| found.rule == ESCAPE_DEPTH));
    // The strings start on line 4, after `{`, `$type` and `"lines": [`.
    let lines: Vec<u64> = found.iter().map(|(_, found)| found.line).collect();
    assert_eq!(lines, (4..8_004).collect::<Vec<u64>>());
    assert_eq!(found[0].1.pointer.as_deref(), Some("/lines/0"));
    assert!(took < Duration::from_secs(5), "took {took:?}");
}

#[test]
fn heads_copy_of_many_lines_still_escaped_is_checked_in_linear_time() {
    let path: LogicalPath = "/notes/a".parse().unwrap();
    let (bytes, old) = (record(80_000, "new"), record(80_000, "old"));
    let file = Scanning {
        path: &path,
        file: "notes/a.json",
        bytes: &bytes,
        old: Some(old),
    };
    let started = Instant::now();
    let refused = Input::default().add_file(0, &file);
    let took = started.elapsed();
    // HEAD holds every line still escaped, so none is refused.
    assert_eq!(refused, Vec::<u64>::new());
    assert!(took < Duration::from_secs(4), "took {took:?}");
}
