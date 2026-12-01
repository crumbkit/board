//! The marker cache: a blob's markers are read once and kept by blob id,
//! so a later scan reads only the files whose blobs changed.

use board_scenario::Scenario;
use serde_json::json;

use super::*;
use crate::check::tests::{Call, Recording, enabling};

/// The word a marker starts with, split so this file quotes no marker.
const OWED: &str = concat!("owed", ":");

/// A board that holds an obligation on /repos/lib/a.rs and mounts at
/// /repos/lib the commit of `files`, read through a host whose cache home
/// is `cache`.
fn mounted(files: &[(&str, &str)], cache: &Scenario) -> (Scenario, Scenario, Recording) {
    let library = Scenario::new();
    let commit = library.commit(files);
    let pointer = board_scenario::seed::mount_of(&library.path(), commit);
    let rule = json!({
        "$type": "rules/rule/v1", "requirement": "R.", "purpose": "P.",
        "kind": "obligation", "applies_to": ["/repos/lib/a.rs"],
    })
    .to_string();
    let (board, mut host) = enabling(
        &["rules"],
        &[("repos/lib.json", &pointer), ("rules/x/gap.json", &rule)],
    );
    host.settings.cache_home = Some(cache.workdir().to_path_buf());
    (board, library, host)
}

/// The paths each `get_each` of `host` named since it was last asked.
fn read(host: &Recording) -> Vec<Vec<String>> {
    (host.resolved().into_iter())
        .filter_map(|call| match call {
            Call::GetEach(paths) => Some(paths),
            _ => None,
        })
        .collect()
}

fn scanned(host: &Recording) -> Scan {
    let scope: LogicalPath = "/repos/lib".parse().unwrap();
    let controls = index::controls(host).unwrap();
    scan(host, &scope, &controls).unwrap()
}

#[test]
fn a_changed_blob_s_markers_are_read_again() {
    let cache = Scenario::new();
    let marked = format!("// {OWED} /rules/x/gap - do it\n// {OWED} adopted\n");
    let (_board, _library, host) = mounted(&[("a.rs", &marked), ("b.rs", "fn b() {}\n")], &cache);
    assert!(scanned(&host).passed);
    assert_eq!(read(&host), [["/repos/lib/a.rs", "/repos/lib/b.rs"]]);
    let kept = std::fs::read_dir(cache.workdir().join("board-rules/markers")).unwrap();
    assert_eq!(
        kept.count(),
        3,
        "one entry for each blob and one for the commit"
    );
    let (_board, _library, changed) =
        mounted(&[("a.rs", &marked), ("b.rs", "fn c() {}\n")], &cache);
    assert!(scanned(&changed).passed);
    assert_eq!(read(&changed), [["/repos/lib/b.rs"]]);
}

#[test]
fn an_unchanged_blob_is_read_from_the_cache() {
    let cache = Scenario::new();
    let marked = format!("// {OWED} /rules/x/gap - do it\n// {OWED} adopted\n");
    let (_board, _library, host) = mounted(&[("a.rs", &marked), ("b.json", "{}")], &cache);
    assert!(scanned(&host).passed);
    assert_eq!(
        read(&host),
        [["/repos/lib/a.rs"]],
        "a JSON file is never read"
    );
    let again = scanned(&host);
    assert!(again.passed);
    assert_eq!(read(&host), Vec::<Vec<String>>::new());
    let owed = serde_json::to_value(again.owed.unwrap()).unwrap();
    assert_eq!(
        owed["rules"][0]["markers"],
        json!([{"file": "/repos/lib/a.rs", "line": 1, "next": "do it"}])
    );
}

#[test]
fn a_commit_with_an_unreadable_file_is_read_again_on_the_next_check() {
    let cache = Scenario::new();
    let marked = format!("// {OWED} /rules/x/gap - do it\n// {OWED} adopted\n");
    let (_board, _library, host) = mounted(&[("a.rs", &marked), ("b.rs", "fn b() {}\n")], &cache);
    host.failing.borrow_mut().push("/repos/lib/a.rs".to_owned());
    let failed = scanned(&host);
    assert!(!failed.passed);
    let owed = serde_json::to_value(failed.owed.unwrap()).unwrap();
    assert_eq!(owed["rules"][0]["unreadable"][0]["file"], "/repos/lib/a.rs");
    host.failing.borrow_mut().clear();
    let _ = read(&host);
    let repaired = scanned(&host);
    assert!(
        repaired.passed,
        "the repaired file is read again the same day"
    );
    assert_eq!(
        read(&host),
        [["/repos/lib/a.rs"]],
        "only the unreadable file"
    );
}

#[test]
fn a_commit_whose_files_all_read_is_kept_and_not_read_again() {
    let cache = Scenario::new();
    let marked = format!("// {OWED} /rules/x/gap - do it\n// {OWED} adopted\n");
    let (_board, _library, host) = mounted(&[("a.rs", &marked), ("b.rs", "fn b() {}\n")], &cache);
    assert!(scanned(&host).passed);
    let _ = read(&host);
    assert!(scanned(&host).passed);
    assert_eq!(read(&host), Vec::<Vec<String>>::new());
}

#[test]
fn a_blob_cached_by_an_earlier_marker_parser_is_read_again() {
    let cache = Scenario::new();
    let marked = format!("// {OWED} /rules/x/gap - do it\n// {OWED} adopted\n");
    let (_board, _library, host) = mounted(&[("a.rs", &marked)], &cache);
    let scope: LogicalPath = "/repos/lib".parse().unwrap();
    let held = marker::held(&host, &scope).unwrap();
    let blob = &held.files[0].blob;
    host.cache(
        "board-rules/markers",
        format!("markers-v1:{blob}").as_bytes(),
        b"[]",
    )
    .unwrap();
    let _ = read(&host);
    assert!(scanned(&host).passed);
    assert_eq!(read(&host), [["/repos/lib/a.rs"]]);
}
