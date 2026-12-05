#![expect(
    clippy::disallowed_methods,
    reason = "the tests write, rename and move their own fixture files and folders"
)]

use std::os::unix::fs::{PermissionsExt as _, symlink};

use super::{Opened, Place, Unread, identity, read_below, read_below_as, read_in, walked};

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

/// An owner's home under a fresh folder, with `.config/board/list.json`
/// holding `[]`, and the file's path.
fn owners_file() -> (tempfile::TempDir, std::path::PathBuf) {
    let top = tempfile::tempdir().unwrap();
    let file = top.path().join("owner/.config/board/list.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    write(&file, b"[]");
    (top, file)
}

/// A place report that puts the folder or file whose path ends in
/// `mounted` on device 7 and leaves every other where it is.
fn mounted_at(mounted: &'static str) -> impl Fn(&std::path::Path, Place) -> Place {
    move |path, place| {
        if path.ends_with(mounted) {
            Place { device: 7, ..place }
        } else {
            place
        }
    }
}

/// A place report that puts the folder or file whose path ends in `bound`
/// on mount 7 of the same device, as a Linux bind mount of a folder on the
/// same file system leaves it, and every other where it is.
fn bound_at(bound: &'static str) -> impl Fn(&std::path::Path, Place) -> Place {
    move |path, place| {
        if path.ends_with(bound) {
            Place { mount: 7, ..place }
        } else {
            place
        }
    }
}

/// Reviewers A6 and B6: on Linux, a bind mount made in an unprivileged user
/// and mount namespace keeps the file system's device, so the device
/// check missed it. Each of the home, `.config`, `.config/board` and the
/// file on another mount than the folder above it is refused, naming it,
/// and a missing folder below one names it too. The twin: with every
/// component on one mount the file is read.
#[test]
fn a_component_on_another_mount_of_the_same_device_is_mounted_and_on_one_mount_the_file_is_read() {
    let (_top, file) = owners_file();
    for bound in ["owner", ".config", "board", "list.json"] {
        match read_below_as(&file, 3, 10, &bound_at(bound)) {
            Err(Unread::Mounted(point)) => assert!(point.ends_with(bound), "{point:?}"),
            other => panic!("{bound}: {other:?}"),
        }
    }
    assert_eq!(
        read_below_as(&file, 3, 10, &|_, place| place).unwrap(),
        b"[]"
    );
    std::fs::remove_file(&file).unwrap();
    match read_below_as(&file, 3, 10, &bound_at("board")) {
        Err(Unread::Mounted(point)) => assert!(point.ends_with("board"), "{point:?}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        read_below_as(&file, 3, 10, &|_, place| place),
        Err(Unread::Missing)
    ));
}

/// On Linux each folder's mount id comes from statx, so the walk can tell
/// a bind mount from its parent: `/proc` is on another mount than `/`, and
/// two folders made in one temporary folder share its mount.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_a_folder_reports_its_mount_and_folders_on_one_mount_report_the_same() {
    let at = |path: &std::path::Path| {
        let opened = rustix::fs::open(path, super::FOLDER, rustix::fs::Mode::empty()).unwrap();
        super::place_of(&opened).unwrap()
    };
    assert_ne!(at("/".as_ref()).mount, at("/proc".as_ref()).mount);
    let top = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(top.path().join("a/b")).unwrap();
    let (a, b) = (at(&top.path().join("a")), at(&top.path().join("a/b")));
    assert_eq!(a, b);
    assert_ne!(a.mount, 0);
}

/// Reviewer B5's probe: a disk image mounted over the owner's home,
/// `.config` or `.config/board` hides the owner's file without touching
/// it. Each of those, and the file itself, on another device than the
/// folder above it is refused, naming it. The twin: with every component
/// on one device the file is read.
#[test]
fn a_component_on_another_device_than_the_folder_above_it_is_mounted_and_on_one_device_the_file_is_read()
 {
    let (_top, file) = owners_file();
    for mounted in ["owner", ".config", "board", "list.json"] {
        match read_below_as(&file, 3, 10, &mounted_at(mounted)) {
            Err(Unread::Mounted(point)) => assert!(point.ends_with(mounted), "{point:?}"),
            other => panic!("{mounted}: {other:?}"),
        }
    }
    assert_eq!(
        read_below_as(&file, 3, 10, &|_, place| place).unwrap(),
        b"[]"
    );
    assert_eq!(read_below(&file, 3, 10).unwrap(), b"[]");
}

/// A missing component is missing only when every component above it lies
/// on its parent's device; below a mount it names the mount. The twin: the
/// same missing folder with nothing mounted above it is missing.
#[test]
fn a_missing_folder_below_a_mount_names_the_mount_and_below_one_device_is_missing() {
    let (_top, file) = owners_file();
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    match read_below_as(&file, 3, 10, &mounted_at(".config")) {
        Err(Unread::Mounted(point)) => assert!(point.ends_with(".config"), "{point:?}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        read_below_as(&file, 3, 10, &|_, place| place),
        Err(Unread::Missing)
    ));
}

/// A link at the home, `.config` or `.config/board` is refused, since the
/// walk opens each without following one. The twin: the plain folders
/// read.
#[test]
fn a_linked_component_below_the_top_is_refused_and_plain_components_are_read() {
    let (top, file) = owners_file();
    let config = top.path().join("owner/.config");
    std::fs::rename(&config, top.path().join("dotfiles")).unwrap();
    symlink(top.path().join("dotfiles"), &config).unwrap();
    assert!(matches!(read_below(&file, 3, 10), Err(Unread::Linked)));
    std::fs::remove_file(&config).unwrap();
    std::fs::rename(top.path().join("dotfiles"), &config).unwrap();
    assert_eq!(read_below(&file, 3, 10).unwrap(), b"[]");
}

/// A path with fewer folders above its file than the walk needs is
/// refused. The twin: the same file read with fewer levels.
#[test]
fn a_path_too_short_for_its_levels_is_refused_and_a_shorter_walk_reads_it() {
    assert!(matches!(
        read_below(std::path::Path::new("/list.json"), 3, 10),
        Err(Unread::Io(_))
    ));
    let (_top, file) = owners_file();
    assert_eq!(read_below(&file, 1, 10).unwrap(), b"[]");
}
