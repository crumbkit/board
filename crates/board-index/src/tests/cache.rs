//! The cache directory: what creating an index deletes and keeps beside it.

use super::*;

use crate::open::databases_first;

/// What happens between opening an index for the first board and opening
/// one for the second.
#[derive(Clone, Copy)]
enum Between {
    /// The first board's root stays.
    Kept,
    /// The first board's root is removed.
    Gone,
    /// An index for the second board is opened once, then the first
    /// board's root is removed.
    ReusedThenGone,
}

/// Opens an index for a board, does what `between` says, then opens one
/// for another board. Returns whether the first board's cache is still
/// there.
fn kept(between: Between) -> bool {
    let cache = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let file = location(cache.path(), first.path());
    drop(Index::open(Some(cache.path()), first.path()).unwrap());
    if let Between::ReusedThenGone = between {
        drop(Index::open(Some(cache.path()), second.path()).unwrap());
    }
    if let Between::Gone | Between::ReusedThenGone = between {
        drop(first);
    }
    drop(Index::open(Some(cache.path()), second.path()).unwrap());
    file.parent().unwrap().exists()
}

#[test]
fn creating_an_index_deletes_the_cache_of_a_board_whose_root_is_gone() {
    assert!(!kept(Between::Gone));
}

#[test]
fn creating_an_index_keeps_the_cache_of_a_board_whose_root_exists() {
    assert!(kept(Between::Kept));
}

#[test]
fn reusing_an_index_keeps_the_cache_of_a_board_whose_root_is_gone() {
    assert!(kept(Between::ReusedThenGone));
}

/// Writes `bytes` to `path`, making its directory.
#[expect(
    clippy::disallowed_methods,
    reason = "a test puts files where the cache keeps them"
)]
fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// Puts a cache directory for another board, recording a root that does not
/// exist when `recorded`, then creates an index. Returns whether that
/// directory is still there.
fn unrecorded_kept(recorded: bool) -> bool {
    let cache = tempfile::tempdir().unwrap();
    let other = cache.path().join("board/other");
    put(&other.join(format!("index-{INDEX_VERSION}.sqlite")), b"");
    if recorded {
        put(&other.join("root"), b"/no/such/board");
    }
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    other.exists()
}

#[test]
fn creating_an_index_keeps_a_cache_directory_that_records_no_root() {
    assert!(unrecorded_kept(false));
}

#[test]
fn creating_an_index_deletes_a_cache_directory_whose_recorded_root_is_gone() {
    assert!(!unrecorded_kept(true));
}

#[test]
fn creating_an_index_keeps_the_files_beside_a_cache_directory_it_deletes() {
    let cache = tempfile::tempdir().unwrap();
    let other = cache.path().join("board/other");
    put(&other.join("root"), b"/no/such/board");
    let logs = ["board/timings.jsonl", "board/timings.jsonl.1"].map(|log| cache.path().join(log));
    for log in &logs {
        put(log, b"{}\n");
    }
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    assert!(
        !other.exists(),
        "the cache directory of a board that is gone is deleted"
    );
    for log in &logs {
        assert!(log.is_file(), "{} is kept", log.display());
    }
}

/// Opens an index for a board inside a directory, removes the board, takes
/// away permission to look inside that directory when `hidden`, then
/// creates an index for another board. Returns whether the first board's
/// cache is still there.
fn hidden_kept(hidden: bool) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    let cache = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir_in(parent.path()).unwrap();
    let file = location(cache.path(), first.path());
    drop(Index::open(Some(cache.path()), first.path()).unwrap());
    drop(first);
    let mode = if hidden { 0o000 } else { 0o700 };
    std::fs::set_permissions(parent.path(), std::fs::Permissions::from_mode(mode)).unwrap();
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    std::fs::set_permissions(parent.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    file.parent().unwrap().exists()
}

#[test]
fn creating_an_index_keeps_the_cache_of_a_board_whose_root_cannot_be_looked_at() {
    assert!(hidden_kept(true));
}

#[test]
fn creating_an_index_deletes_the_cache_of_a_board_whose_root_can_be_seen_to_be_gone() {
    assert!(!hidden_kept(false));
}

/// The names of the files in `directory`, sorted.
fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Puts files of older index formats beside the index for `ROOT`, after
/// opening it once first when `reused`, then opens it. Returns the index
/// files left that are not of the current format.
fn formats_left(reused: bool) -> Vec<String> {
    let cache = tempfile::tempdir().unwrap();
    let file = location(cache.path(), Path::new(ROOT));
    let directory = file.parent().unwrap();
    if reused {
        drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    }
    let (previous, older) = (INDEX_VERSION - 1, INDEX_VERSION - 2);
    for name in [
        format!("index-{older}.sqlite"),
        format!("index-{older}.sqlite-shm"),
        format!("index-{previous}.sqlite"),
        format!("index-{previous}.sqlite-wal"),
    ] {
        put(&directory.join(name), b"");
    }
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    let current = format!("index-{INDEX_VERSION}.");
    names(directory)
        .into_iter()
        .filter(|name| name.starts_with("index") && !name.starts_with(&current))
        .collect()
}

#[test]
fn creating_an_index_deletes_files_older_than_the_previous_format() {
    let previous = INDEX_VERSION - 1;
    assert_eq!(
        formats_left(false),
        [
            format!("index-{previous}.sqlite"),
            format!("index-{previous}.sqlite-wal"),
        ]
    );
}

/// Sets the modification time of `path` to `hours` hours ago.
#[expect(
    clippy::disallowed_methods,
    reason = "a test ages files where the cache keeps them"
)]
fn age(path: &Path, hours: u64) {
    let time = std::time::SystemTime::now() - Duration::from_hours(hours);
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

/// Puts the database and journals of index format `format` in `directory`,
/// each last written `days` days ago.
fn put_format(directory: &Path, format: u32, days: u64) {
    for suffix in ["", "-wal", "-shm"] {
        let path = directory.join(format!("index-{format}.sqlite{suffix}"));
        put(&path, b"");
        age(&path, days * 24);
    }
}

/// The index files of `format` left in `directory`.
fn files_of(directory: &Path, format: u32) -> Vec<String> {
    let prefix = format!("index-{format}.");
    names(directory)
        .into_iter()
        .filter(|name| name.starts_with(&prefix))
        .collect()
}

/// Puts the files of the previous format, last written `days` days ago,
/// beside the index for `ROOT`, then creates that index. Returns the files
/// of the previous format left.
fn previous_left_at_creation(days: u64) -> Vec<String> {
    let cache = tempfile::tempdir().unwrap();
    let file = location(cache.path(), Path::new(ROOT));
    let directory = file.parent().unwrap();
    put_format(directory, INDEX_VERSION - 1, days);
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    files_of(directory, INDEX_VERSION - 1)
}

#[test]
fn opening_deletes_a_previous_format_file_idle_for_7_days() {
    assert_eq!(previous_left_at_creation(8), Vec::<String>::new());
}

#[test]
fn opening_keeps_a_previous_format_file_written_within_7_days() {
    assert_eq!(previous_left_at_creation(6).len(), 3);
}

#[test]
fn opening_keeps_every_file_of_a_previous_format_when_one_was_written_within_7_days() {
    let cache = tempfile::tempdir().unwrap();
    let file = location(cache.path(), Path::new(ROOT));
    let directory = file.parent().unwrap();
    let previous = INDEX_VERSION - 1;
    put_format(directory, previous, 8);
    age(&directory.join(format!("index-{previous}.sqlite-wal")), 24);
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    assert_eq!(files_of(directory, previous).len(), 3);
}

#[test]
fn opening_never_deletes_a_newer_format_file() {
    let cache = tempfile::tempdir().unwrap();
    let file = location(cache.path(), Path::new(ROOT));
    let directory = file.parent().unwrap();
    put_format(directory, INDEX_VERSION + 1, 30);
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    assert_eq!(files_of(directory, INDEX_VERSION + 1).len(), 3);
}

#[test]
fn tidy_deletes_an_idle_older_file_in_another_boards_directory() {
    let cache = tempfile::tempdir().unwrap();
    let other_root = tempfile::tempdir().unwrap();
    let other = location(cache.path(), other_root.path());
    let directory = other.parent().unwrap();
    put(
        &directory.join("root"),
        other_root.path().as_os_str().as_encoded_bytes(),
    );
    put(&other, b"");
    put_format(directory, INDEX_VERSION - 1, 8);
    put_format(directory, INDEX_VERSION - 2, 1);
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    assert_eq!(
        names(directory),
        [
            format!("index-{}.sqlite", INDEX_VERSION - 2),
            format!("index-{}.sqlite-shm", INDEX_VERSION - 2),
            format!("index-{}.sqlite-wal", INDEX_VERSION - 2),
            format!("index-{INDEX_VERSION}.sqlite"),
            "root".to_owned(),
        ]
    );
}

/// Creates the index for `ROOT`, puts idle files of the previous format and
/// newer files of the format before it beside it, makes its `root` file
/// `hours` hours old, then opens the index again. Returns the index files
/// left that are not of the current format.
fn older_left_on_reuse(hours: u64) -> Vec<String> {
    let cache = tempfile::tempdir().unwrap();
    let file = location(cache.path(), Path::new(ROOT));
    let directory = file.parent().unwrap();
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    put_format(directory, INDEX_VERSION - 1, 8);
    put_format(directory, INDEX_VERSION - 2, 1);
    age(&directory.join("root"), hours);
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    let current = format!("index-{INDEX_VERSION}.");
    names(directory)
        .into_iter()
        .filter(|name| name.starts_with("index") && !name.starts_with(&current))
        .collect()
}

#[test]
fn a_reused_index_tidies_when_root_is_a_day_old() {
    let older = INDEX_VERSION - 2;
    assert_eq!(
        older_left_on_reuse(25),
        [
            format!("index-{older}.sqlite"),
            format!("index-{older}.sqlite-shm"),
            format!("index-{older}.sqlite-wal"),
        ]
    );
}

#[test]
fn a_reused_index_does_not_tidy_when_root_is_newer() {
    assert_eq!(older_left_on_reuse(23).len(), 6);
}

#[test]
fn a_reused_index_that_tidies_keeps_the_cache_of_a_board_whose_root_is_gone() {
    let cache = tempfile::tempdir().unwrap();
    let file = location(cache.path(), Path::new(ROOT));
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    let other = cache.path().join("board/other");
    put(&other.join(format!("index-{INDEX_VERSION}.sqlite")), b"");
    put(&other.join("root"), b"/no/such/board");
    age(&file.parent().unwrap().join("root"), 25);
    drop(Index::open(Some(cache.path()), Path::new(ROOT)).unwrap());
    assert_eq!(
        names(&other),
        [format!("index-{INDEX_VERSION}.sqlite"), "root".to_owned()]
    );
}

#[test]
fn databases_are_deleted_before_the_journals() {
    let paths = ["a.sqlite-wal", "a.sqlite", "b.sqlite-shm", "b.sqlite"].map(PathBuf::from);
    assert_eq!(
        databases_first(paths.to_vec()),
        ["a.sqlite", "b.sqlite", "a.sqlite-wal", "b.sqlite-shm"].map(PathBuf::from)
    );
}
