#![expect(
    clippy::disallowed_methods,
    reason = "the tests make the directories the files they write go in"
)]

use std::path::Path;

use super::*;

/// Writes `bytes` at `file`, readable only by its owner, in a directory only
/// its owner can enter, renamed into place so a reader never sees it half
/// written.
fn write_private(file: &Path, bytes: &[u8]) -> io::Result<()> {
    private_directory(file.parent().unwrap_or(Path::new(".")))?;
    write_durably(file, bytes, Mode::Private)
}

/// The permission bits of the file at `path`.
fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The mode `File::create` gives a new file under this process's umask:
/// 0666 less the umask.
fn umask_mode() -> u32 {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("created");
    std::fs::File::create(&file).unwrap();
    mode(&file)
}

/// Makes `directory` refuse a new file when `refused`, and accept one
/// otherwise.
fn refuse_new_files(directory: &Path, refused: bool) {
    let bits = if refused { 0o500 } else { 0o700 };
    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(bits)).unwrap();
}

#[test]
fn a_replaced_file_given_private_has_mode_0600_and_given_umask_the_umask_mode() {
    let directory = tempfile::tempdir().unwrap();
    let private = directory.path().join("digest.jsonl");
    replace_file(&private, b"one", Mode::Private).unwrap();
    assert_eq!(mode(&private), 0o600);
    let shared = directory.path().join("agent.plist");
    replace_file(&shared, b"one", Mode::Umask).unwrap();
    assert_eq!(mode(&shared), umask_mode());
}

#[test]
fn a_replaced_file_whose_directory_refuses_a_new_file_keeps_its_old_bytes_and_one_that_accepts_it_is_written()
 {
    let directory = tempfile::tempdir().unwrap();
    let shared = directory.path().join("shared");
    let file = shared.join("agent.plist");
    replace_file(&file, b"old", Mode::Umask).unwrap();
    refuse_new_files(&shared, true);
    let refused = replace_file(&file, b"new", Mode::Umask).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    let message = refused.to_string();
    assert!(message.contains("agent.plist"), "{message}");
    assert!(message.contains("Permission denied"), "{message}");
    assert_eq!(std::fs::read(&file).unwrap(), b"old");
    refuse_new_files(&shared, false);
    replace_file(&file, b"new", Mode::Umask).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
}

#[test]
fn a_state_file_has_mode_0600_in_a_directory_of_mode_0700() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("state").join("status.json");
    write_private(&file, b"{}").unwrap();
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(file.parent().unwrap()), 0o700);
}

/// Puts a directory at each of the 16 temporary names that a write of
/// `file` from this process tries, `.<name>.<pid>.<n>.tmp`, so the write
/// cannot create its temporary file.
fn take_temporary_names(file: &Path) {
    let name = file.file_name().unwrap().to_str().unwrap();
    for n in 0..16 {
        let taken = format!(".{name}.{}.{n}.tmp", std::process::id());
        std::fs::create_dir(file.with_file_name(taken)).unwrap();
    }
}

#[test]
fn a_state_file_whose_temporary_file_cannot_be_made_keeps_its_old_bytes_and_one_that_can_is_written()
 {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("state").join("status.json");
    write_private(&file, b"old").unwrap();
    take_temporary_names(&file);
    assert!(write_private(&file, b"new").is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"old");

    let other = directory.path().join("state").join("other.json");
    write_private(&other, b"old").unwrap();
    write_private(&other, b"new").unwrap();
    assert_eq!(std::fs::read(&other).unwrap(), b"new");
}

#[test]
fn a_held_lock_refuses_a_second_holder_and_is_free_once_dropped() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("state").join("run.lock");
    let held = lock_state(&file).unwrap();
    assert!(held.is_some());
    assert!(lock_state(&file).unwrap().is_none());
    drop(held);
    assert!(lock_state(&file).unwrap().is_some());
}

#[test]
fn an_appended_log_rotates_above_its_limit_and_keeps_appending() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("logs").join("a.log");
    append_state(&file, "one", 4).unwrap();
    append_state(&file, "two", 100).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\n");
    append_state(&file, "three", 4).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "three\n");
    let rotated = directory.path().join("logs").join("a.log.1");
    assert_eq!(std::fs::read_to_string(rotated).unwrap(), "one\ntwo\n");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_replaced_file_has_its_mode_and_leaves_its_directory_mode() {
    let directory = tempfile::tempdir().unwrap();
    let shared = directory.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
    let file = shared.join("agent.plist");
    replace_file(&file, b"one", Mode::Umask).unwrap();
    replace_file(&file, b"two", Mode::Umask).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"two");
    assert_eq!(mode(&file), umask_mode());
    assert_eq!(mode(&shared), 0o755);
}

#[test]
fn leftover_scratch_directories_are_removed_and_others_kept() {
    let directory = tempfile::tempdir().unwrap();
    let left = scratch_directory(directory.path(), "scan-").unwrap().keep();
    let other = directory.path().join("other");
    std::fs::create_dir(&other).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    remove_scratch_older(directory.path(), "scan-", std::time::Duration::ZERO).unwrap();
    assert!(!left.exists());
    assert!(other.exists());
    remove_scratch_older(
        &directory.path().join("absent"),
        "scan-",
        std::time::Duration::ZERO,
    )
    .unwrap();
}

#[test]
fn scratch_cleanup_removes_only_named_directories_older_than_its_age() {
    let directory = tempfile::tempdir().unwrap();
    let parent = directory.path();
    for name in ["scan-a", "other-b"] {
        std::fs::create_dir(parent.join(name)).unwrap();
    }
    std::fs::write(parent.join("scan-file"), "x").unwrap();
    remove_scratch_older(parent, "scan-", std::time::Duration::from_secs(3600)).unwrap();
    assert!(parent.join("scan-a").exists(), "a new directory is kept");
    std::thread::sleep(std::time::Duration::from_millis(5));
    remove_scratch_older(parent, "scan-", std::time::Duration::ZERO).unwrap();
    assert!(!parent.join("scan-a").exists());
    assert!(parent.join("other-b").exists() && parent.join("scan-file").exists());
    remove_scratch_older(&parent.join("absent"), "scan-", std::time::Duration::ZERO).unwrap();
}
