#![expect(
    clippy::disallowed_methods,
    reason = "the tests write, rename and move their own fixture files and folders"
)]

use std::os::unix::fs::{PermissionsExt as _, symlink};

use super::{Opened, Unread, identity, read_in, walked};

fn write(path: &std::path::Path, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn a_file_in_a_plain_folder_is_read_and_a_missing_file_or_folder_is_missing() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("board");
    assert!(matches!(
        read_in(&folder, "list.json", 10),
        Err(Unread::Missing)
    ));
    std::fs::create_dir(&folder).unwrap();
    assert!(matches!(
        read_in(&folder, "list.json", 10),
        Err(Unread::Missing)
    ));
    write(&folder.join("list.json"), b"{}");
    assert_eq!(read_in(&folder, "list.json", 10).unwrap(), b"{}");
}

#[test]
fn a_linked_file_or_folder_is_refused_and_its_plain_twin_is_read() {
    let home = tempfile::tempdir().unwrap();
    let real = home.path().join("real");
    std::fs::create_dir(&real).unwrap();
    write(&real.join("list.json"), b"[]");
    let linked = home.path().join("linked");
    symlink(&real, &linked).unwrap();
    assert!(matches!(
        read_in(&linked, "list.json", 10),
        Err(Unread::Linked)
    ));
    symlink(real.join("list.json"), real.join("other.json")).unwrap();
    assert!(matches!(
        read_in(&real, "other.json", 10),
        Err(Unread::Linked)
    ));
    assert_eq!(read_in(&real, "list.json", 10).unwrap(), b"[]");
}

#[test]
fn a_file_over_the_limit_is_refused_and_one_at_the_limit_is_read() {
    let home = tempfile::tempdir().unwrap();
    write(&home.path().join("at.json"), b"0123456789");
    write(&home.path().join("over.json"), b"0123456789a");
    assert_eq!(read_in(home.path(), "at.json", 10).unwrap().len(), 10);
    assert!(matches!(
        read_in(home.path(), "over.json", 10),
        Err(Unread::TooLarge(11))
    ));
}

#[test]
fn a_folder_in_place_of_the_file_is_refused_and_a_file_is_read() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("list.json")).unwrap();
    assert!(matches!(
        read_in(home.path(), "list.json", 10),
        Err(Unread::NotFile)
    ));
    write(&home.path().join("plain.json"), b"1");
    assert_eq!(read_in(home.path(), "plain.json", 10).unwrap(), b"1");
}

#[test]
fn an_unreadable_file_is_refused_and_a_readable_twin_is_read() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("list.json");
    write(&file, b"1");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads a file whatever its mode says, so the refusal shows only
    // for another user.
    if rustix::process::geteuid().as_raw() != 0 {
        assert!(matches!(
            read_in(home.path(), "list.json", 10),
            Err(Unread::Io(_))
        ));
    }
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(read_in(home.path(), "list.json", 10).unwrap(), b"1");
}

#[test]
fn a_file_renamed_and_replaced_after_its_open_is_read_as_it_was_opened() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("list.json");
    write(&file, b"first");
    let opened = Opened::open(home.path(), "list.json").unwrap();
    std::fs::rename(&file, home.path().join("moved.json")).unwrap();
    write(&file, b"second");
    assert_eq!(opened.read(10).unwrap(), b"first");
    let again = Opened::open(home.path(), "list.json").unwrap();
    assert_eq!(again.read(10).unwrap(), b"second");
}

#[test]
fn a_folder_keeps_its_identity_when_moved_and_another_folder_at_its_path_has_another() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let board = home.join("board");
    std::fs::create_dir(&board).unwrap();
    let before = identity(&board).unwrap();
    let moved = home.join("moved");
    std::fs::rename(&board, &moved).unwrap();
    std::fs::create_dir(&board).unwrap();
    let after = identity(&moved).unwrap();
    assert_eq!((after.device, after.inode), (before.device, before.inode));
    let other = identity(&board).unwrap();
    assert_ne!(other.inode, before.inode);
    assert!(!before.file_system.is_empty(), "{before:?}");
}

#[test]
fn a_link_in_place_of_a_folder_has_no_identity_and_the_folder_it_names_has_one() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let board = home.join("board");
    std::fs::create_dir(&board).unwrap();
    let link = home.join("link");
    symlink(&board, &link).unwrap();
    assert!(identity(&link).is_err());
    assert!(identity(&board).is_ok());
}

/// Reviewer A4's probe: a link put above a folder, between Board's
/// canonicalisation of the path and its open, would lead the open to
/// another folder. A path with a link at any component has no identity,
/// both through the platform's open and through the walk from `/` that
/// other platforms use. The twin: the plain path to the same folder has
/// one.
#[test]
fn a_link_above_a_folder_gives_no_identity_and_the_plain_path_to_it_gives_one() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let board = home.join("real/board");
    std::fs::create_dir_all(&board).unwrap();
    symlink(home.join("real"), home.join("linked")).unwrap();
    let through = home.join("linked/board");
    assert!(through.is_dir());
    assert!(identity(&through).is_err());
    assert!(walked(&through).is_err());
    let found = identity(&board).unwrap();
    let stat = rustix::fs::fstat(walked(&board).unwrap()).unwrap();
    assert_eq!(stat.st_ino, found.inode);
}

/// The walk from `/` opens only an absolute path of plain names. The twin:
/// the same folder named absolutely opens.
#[test]
fn the_walk_refuses_a_relative_path_or_one_naming_a_parent_and_opens_the_absolute_one() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    std::fs::create_dir(home.join("board")).unwrap();
    assert!(walked(std::path::Path::new("board")).is_err());
    assert!(walked(&home.join("board/..").join("board")).is_err());
    assert!(walked(&home.join("board")).is_ok());
}
