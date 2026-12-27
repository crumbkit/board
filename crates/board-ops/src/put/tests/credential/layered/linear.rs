//! A write scan's time grows in proportion to the lines still escaped
//! after four decodes, both when it refuses them and when HEAD holds them.
//! The refusing case compares two scans' times, so a slow machine slows
//! both; HEAD's case keeps a bound that leaves room for one: it took over
//! 15 seconds in a test build when its time grew with the square of the
//! lines.

use std::time::{Duration, Instant};

use board_model::{LogicalPath, canonical_json};
use serde_json::json;

use super::super::gitleaks;
use super::deep;
use super::reference::REFERENCE_LINES;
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

/// The least time of three scans by `gitleaks` of a record of `lines`
/// lines still escaped, since a loaded machine slows any one scan. Each
/// scan refuses every line.
fn least_time(gitleaks: &Gitleaks, lines: usize) -> Duration {
    let path: LogicalPath = "/notes/a".parse().unwrap();
    let bytes = record(lines, "end");
    let files = [Scanning {
        path: &path,
        file: "notes/a.json",
        bytes: &bytes,
        old: None,
    }];
    (0..3)
        .map(|_| {
            let started = Instant::now();
            let (found, _) = scan(gitleaks, &files, "", &[]).unwrap();
            let took = started.elapsed();
            assert_eq!(found.len(), lines);
            took
        })
        .min()
        .unwrap()
}

/// The lines of the record whose scan is timed against one of four times
/// as many. Both are over [`REFERENCE_LINES`], so neither scan is also
/// checked against the reference, whose own time grows with the square.
const LINES: usize = 8_000;

/// A scan of four times the lines takes at most four times as long, since
/// its fixed cost, such as starting gitleaks, does not grow with them. Its
/// time growing with the square of the lines makes it longer.
#[test]
fn a_record_with_many_lines_still_escaped_is_refused_in_linear_time_naming_each_line() {
    const { assert!(LINES > REFERENCE_LINES) };
    let state = tempfile::tempdir().unwrap();
    let gitleaks = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(60),
    );
    let path: LogicalPath = "/notes/a".parse().unwrap();
    let bytes = record(LINES, "end");
    let files = [Scanning {
        path: &path,
        file: "notes/a.json",
        bytes: &bytes,
        old: None,
    }];
    let (found, _) = scan(&gitleaks, &files, "", &[]).unwrap();
    assert_eq!(found.len(), LINES);
    assert!(found.iter().all(|(_, found)| found.rule == ESCAPE_DEPTH));
    // The strings start on line 4, after `{`, `$type` and `"lines": [`.
    let lines: Vec<u64> = found.iter().map(|(_, found)| found.line).collect();
    assert_eq!(lines, (4..8_004).collect::<Vec<u64>>());
    assert_eq!(found[0].1.pointer.as_deref(), Some("/lines/0"));
    let (short, long) = (
        least_time(&gitleaks, LINES),
        least_time(&gitleaks, 4 * LINES),
    );
    assert!(
        long < short * 5,
        "{LINES} lines took {short:?} and {} took {long:?}",
        4 * LINES
    );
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
