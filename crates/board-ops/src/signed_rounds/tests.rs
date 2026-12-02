//! The owner's file decides which boards need signed rounds. Each input
//! that reads on has a twin that reads as its content says.

#![expect(
    clippy::disallowed_methods,
    reason = "the tests write, move and swap their own fixture files and folders"
)]

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Entry, Listed, MOST_BOARDS, MOST_BYTES, Root, SignedRounds, SignedRoundsFile};

/// An owner's home with no file yet, and two board folders beside it.
struct Fixture {
    home: tempfile::TempDir,
    listed: PathBuf,
    other: PathBuf,
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

impl Fixture {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let listed = home.path().join("boards/listed");
        let other = home.path().join("boards/other");
        for each in [&listed, &other] {
            std::fs::create_dir_all(each).unwrap();
        }
        Self {
            listed: listed.canonicalize().unwrap(),
            other: other.canonicalize().unwrap(),
            home,
        }
    }

    fn folder(&self) -> PathBuf {
        self.home.path().join(".config/board")
    }

    fn file(&self) -> SignedRoundsFile {
        SignedRoundsFile::at(Some(self.folder().join("signed-rounds.json")))
    }

    /// Writes the owner's file with `boards`.
    fn list(&self, boards: &[Value]) {
        let body = json!({"$type": "changes/signed-rounds/v1", "boards": boards});
        self.write_file(body.to_string().as_bytes());
    }

    fn write_file(&self, bytes: &[u8]) {
        write(&self.folder().join("signed-rounds.json"), bytes);
    }

    fn read(&self, root: &Path) -> SignedRounds {
        SignedRounds::read(&self.file(), root)
    }
}

/// The entry `board changes signed-rounds` prints for the folder at `root`.
fn entry_of(root: &Path) -> Value {
    let found = board_plugin::descriptor::identity(root).unwrap();
    json!({"path": root.to_str().unwrap(), "device": found.device, "inode": found.inode})
}

#[test]
fn a_board_listed_by_identity_or_by_path_reads_on_and_an_unlisted_one_reads_off() {
    let fixture = Fixture::new();
    let entry = entry_of(&fixture.listed);
    fixture.list(&[
        json!({"path": "/nowhere/else", "device": entry["device"], "inode": entry["inode"]}),
    ]);
    let by_identity = fixture.read(&fixture.listed);
    assert!(by_identity.on, "{by_identity:?}");
    assert!(by_identity.doubt.is_none(), "{by_identity:?}");
    assert!(!fixture.read(&fixture.other).on);
    fixture.list(&[json!({"path": fixture.listed.to_str().unwrap(), "device": 0, "inode": 0})]);
    let by_path = fixture.read(&fixture.listed);
    assert!(by_path.on, "{by_path:?}");
    let unlisted = fixture.read(&fixture.other);
    assert!(!unlisted.on, "{unlisted:?}");
    assert_eq!(
        unlisted.entry,
        Some(serde_json::from_value::<Entry>(entry_of(&fixture.other)).unwrap())
    );
}

#[test]
fn a_missing_file_or_folder_reads_every_board_off_and_a_listing_file_reads_its_board_on() {
    let fixture = Fixture::new();
    let missing = fixture.read(&fixture.listed);
    assert!(!missing.on, "{missing:?}");
    assert!(!missing.listed);
    std::fs::create_dir_all(fixture.folder()).unwrap();
    assert!(!fixture.read(&fixture.listed).on);
    fixture.list(&[entry_of(&fixture.listed)]);
    let listed = fixture.read(&fixture.listed);
    assert!(listed.on && listed.listed, "{listed:?}");
}

#[test]
fn a_linked_file_or_folder_reads_every_board_on_and_the_plain_file_reads_as_it_says() {
    let fixture = Fixture::new();
    let elsewhere = fixture.home.path().join("dotfiles/board");
    write(
        &elsewhere.join("signed-rounds.json"),
        json!({"$type": "changes/signed-rounds/v1", "boards": []})
            .to_string()
            .as_bytes(),
    );
    std::fs::create_dir_all(fixture.home.path().join(".config")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, fixture.folder()).unwrap();
    let linked_folder = fixture.read(&fixture.other);
    assert!(linked_folder.on, "{linked_folder:?}");
    assert!(
        linked_folder
            .doubt
            .as_deref()
            .unwrap()
            .contains("symbolic link"),
        "{linked_folder:?}"
    );
    std::fs::remove_file(fixture.folder()).unwrap();
    std::fs::create_dir_all(fixture.folder()).unwrap();
    std::os::unix::fs::symlink(
        elsewhere.join("signed-rounds.json"),
        fixture.folder().join("signed-rounds.json"),
    )
    .unwrap();
    assert!(fixture.read(&fixture.other).on);
    std::fs::remove_file(fixture.folder().join("signed-rounds.json")).unwrap();
    fixture.list(&[]);
    let plain = fixture.read(&fixture.other);
    assert!(!plain.on && plain.doubt.is_none(), "{plain:?}");
}

#[test]
fn a_file_over_64_kib_reads_every_board_on_and_one_at_the_limit_reads_as_it_says() {
    let fixture = Fixture::new();
    let body = json!({"$type": "changes/signed-rounds/v1", "boards": []}).to_string();
    let padded = |size: u64| {
        let mut bytes = body.clone().into_bytes();
        bytes.resize(usize::try_from(size).unwrap(), b' ');
        bytes
    };
    fixture.write_file(&padded(MOST_BYTES + 1));
    let over = fixture.read(&fixture.other);
    assert!(over.on, "{over:?}");
    fixture.write_file(&padded(MOST_BYTES));
    let at = fixture.read(&fixture.other);
    assert!(!at.on && at.doubt.is_none(), "{at:?}");
}

#[test]
fn a_file_of_1001_entries_reads_every_board_on_and_one_of_1000_reads_as_it_says() {
    let fixture = Fixture::new();
    let entries = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|each| json!({"path": format!("/b/{each}"), "device": 1, "inode": each}))
            .collect()
    };
    fixture.list(&entries(MOST_BOARDS + 1));
    assert!(fixture.read(&fixture.other).on);
    fixture.list(&entries(MOST_BOARDS));
    let at = fixture.read(&fixture.other);
    assert!(!at.on && at.doubt.is_none(), "{at:?}");
}

#[test]
fn a_malformed_file_reads_every_board_on_and_its_well_formed_twin_reads_as_it_says() {
    let fixture = Fixture::new();
    let good = json!({"path": "/b", "device": 1, "inode": 2});
    for (refused, admitted) in [
        (
            json!({"$type": "changes/signed-rounds/v2", "boards": []}),
            json!({"$type": "changes/signed-rounds/v1", "boards": []}),
        ),
        (
            json!({"$type": "changes/signed-rounds/v1", "boards": [], "extra": 1}),
            json!({"$type": "changes/signed-rounds/v1", "boards": [good]}),
        ),
        (
            json!({"$type": "changes/signed-rounds/v1", "boards": [{"path": "/b", "device": 1, "inode": 2, "x": 1}]}),
            json!({"$type": "changes/signed-rounds/v1", "boards": [good]}),
        ),
        (
            json!({"$type": "changes/signed-rounds/v1", "boards": [{"path": "b", "device": 1, "inode": 2}]}),
            json!({"$type": "changes/signed-rounds/v1", "boards": [good]}),
        ),
        (
            json!({"$type": "changes/signed-rounds/v1", "boards": [{"path": "/b/../c", "device": 1, "inode": 2}]}),
            json!({"$type": "changes/signed-rounds/v1", "boards": [good]}),
        ),
        (
            json!({"$type": "changes/signed-rounds/v1", "boards": [{"path": "/b", "device": -1, "inode": 2}]}),
            json!({"$type": "changes/signed-rounds/v1", "boards": [{"path": "/b", "device": 18_446_744_073_709_551_615_u64, "inode": 2}]}),
        ),
        (
            json!({"$type": "changes/signed-rounds/v1"}),
            json!({"$type": "changes/signed-rounds/v1", "boards": []}),
        ),
    ] {
        fixture.write_file(refused.to_string().as_bytes());
        let read = fixture.read(&fixture.other);
        assert!(read.on, "{refused}: {read:?}");
        assert!(read.unreadable, "{refused}: {read:?}");
        fixture.write_file(admitted.to_string().as_bytes());
        let read = fixture.read(&fixture.other);
        assert!(!read.on, "{admitted}: {read:?}");
    }
    fixture.write_file(b"{\"$type\": ");
    assert!(fixture.read(&fixture.other).on);
}

#[test]
fn an_unreadable_file_reads_every_board_on_and_a_readable_twin_reads_as_it_says() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new();
    fixture.list(&[]);
    let file = fixture.folder().join("signed-rounds.json");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads a file whatever its mode says.
    if rustix_free_is_root() {
        return;
    }
    assert!(fixture.read(&fixture.other).on);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(!fixture.read(&fixture.other).on);
}

/// Whether this test runs as root, read without a direct libc call.
fn rustix_free_is_root() -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let probe = tempfile::NamedTempFile::new().unwrap();
    probe.as_file().metadata().unwrap().uid() == 0
}

#[test]
fn a_root_that_cannot_be_opened_reads_on_while_the_file_lists_a_board_and_off_with_no_file() {
    let fixture = Fixture::new();
    let gone = fixture.home.path().join("boards/gone");
    assert!(!fixture.read(&gone).on);
    fixture.list(&[json!({"path": "/b", "device": 1, "inode": 2})]);
    let read = fixture.read(&gone);
    assert!(read.on, "{read:?}");
    assert!(read.doubt.is_some(), "{read:?}");
}

#[test]
fn a_board_on_a_file_system_that_is_not_local_reads_on_while_any_board_is_listed_and_a_local_twin_reads_off()
 {
    let fixture = Fixture::new();
    let listing = Listed::Boards(vec![Entry {
        path: "/b".into(),
        device: 1,
        inode: 2,
    }]);
    let root = |file_system: &str| Root {
        path: fixture.other.clone(),
        found: Ok(board_plugin::descriptor::Identity {
            device: 9,
            inode: 9,
            file_system: file_system.to_owned(),
        }),
    };
    let network = SignedRounds::judge(&fixture.file(), listing.clone(), &root("smbfs"));
    assert!(network.on, "{network:?}");
    assert!(
        network.doubt.as_deref().unwrap().contains("smbfs"),
        "{network:?}"
    );
    for local in ["apfs", "hfs", "ext4", "xfs", "btrfs", "zfs", "tmpfs"] {
        let read = SignedRounds::judge(&fixture.file(), listing.clone(), &root(local));
        assert!(!read.on, "{local}: {read:?}");
    }
    let unlisted = SignedRounds::judge(&fixture.file(), Listed::Boards(Vec::new()), &root("smbfs"));
    assert!(!unlisted.on, "{unlisted:?}");
}

#[test]
fn a_root_whose_identity_changes_between_the_two_checks_is_moved_and_an_unchanged_one_is_not() {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let unchanged = fixture.read(&fixture.other);
    assert_eq!(unchanged.moved(), None);
    let before = fixture.read(&fixture.listed);
    assert!(before.on);
    let aside = fixture.home.path().join("boards/aside");
    std::fs::rename(&fixture.listed, &aside).unwrap();
    std::fs::rename(&fixture.other, &fixture.listed).unwrap();
    let moved = before.moved().unwrap();
    assert!(moved.contains(fixture.listed.to_str().unwrap()), "{moved}");
}

#[test]
fn with_no_board_listed_a_swapped_root_is_not_checked() {
    let fixture = Fixture::new();
    let read = fixture.read(&fixture.listed);
    std::fs::remove_dir(&fixture.listed).unwrap();
    assert_eq!(read.moved(), None);
}

#[test]
fn an_entry_whose_folder_moved_or_went_is_stale_and_one_that_still_matches_is_not() {
    let fixture = Fixture::new();
    let gone = json!({"path": "/nowhere/at/all", "device": 1, "inode": 2});
    let moved_entry = entry_of(&fixture.other);
    fixture.list(&[entry_of(&fixture.listed), gone.clone(), moved_entry.clone()]);
    std::fs::rename(&fixture.other, fixture.home.path().join("boards/moved")).unwrap();
    std::fs::create_dir(&fixture.other).unwrap();
    let read = fixture.read(&fixture.listed);
    let stale: Vec<Value> = (read.stale().into_iter())
        .map(|each| serde_json::to_value(each).unwrap())
        .collect();
    assert_eq!(stale, vec![gone, moved_entry]);
}

#[test]
fn a_change_through_a_mount_reads_on_naming_the_holding_board_while_any_board_is_listed_and_off_with_no_file()
 {
    let fixture = Fixture::new();
    let holder = fixture.other.to_str().unwrap();
    assert!(!SignedRounds::through_mount(&fixture.file(), holder).on);
    fixture.list(&[]);
    assert!(!SignedRounds::through_mount(&fixture.file(), holder).on);
    fixture.list(&[entry_of(&fixture.listed)]);
    let mounted = SignedRounds::through_mount(&fixture.file(), holder);
    assert!(mounted.on, "{mounted:?}");
    let why = mounted.doubt.unwrap();
    assert!(why.contains(&format!("board -C {holder}")), "{why}");
}

/// A host that names no owner's file, such as a later host that forgets
/// to, reads every board on. The twin: a host that names a file that is
/// missing reads every board off.
#[test]
fn a_host_that_names_no_file_reads_every_board_on_and_one_that_names_a_missing_file_reads_off() {
    let fixture = Fixture::new();
    let unnamed = SignedRounds::read(&SignedRoundsFile::default(), &fixture.listed);
    assert!(unnamed.on, "{unnamed:?}");
    assert!(unnamed.doubt.is_some(), "{unnamed:?}");
    assert!(!fixture.read(&fixture.listed).on);
}

/// A host that found no owner's home, as when a process denies itself the
/// passwd lookup, cannot tell whether the owner's file lists the board, so
/// every board reads on and the doubt says the file cannot be read. The
/// twin: a host that found the home, whose file is missing, reads off.
#[test]
fn a_host_that_found_no_owners_home_reads_every_board_on_and_one_that_found_it_reads_off() {
    let fixture = Fixture::new();
    let homeless = SignedRounds::read(&SignedRoundsFile::at(None), &fixture.listed);
    assert!(homeless.on, "{homeless:?}");
    assert!(homeless.unreadable, "{homeless:?}");
    let doubt = homeless.doubt.unwrap();
    assert!(doubt.contains("passwd"), "{doubt}");
    assert!(!fixture.read(&fixture.listed).on);
}

/// A run's root that is a symbolic link, or whose path does not
/// canonicalise to itself, is not the folder Board opened, so it reads on
/// while the file lists any board. The twin: the plain folder it names
/// reads off.
#[test]
fn a_root_reached_through_a_link_reads_on_and_the_plain_folder_it_names_reads_off() {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let link = fixture.listed.parent().unwrap().join("link");
    std::os::unix::fs::symlink(&fixture.other, &link).unwrap();
    let linked = fixture.read(&link);
    assert!(linked.on, "{linked:?}");
    assert!(
        linked.doubt.as_deref().unwrap().contains("link"),
        "{linked:?}"
    );
    let below = link.join("..").join("other");
    assert!(fixture.read(&below).on);
    let plain = fixture.read(&fixture.other);
    assert!(!plain.on, "{plain:?}");
}

/// Reviewer A's probe: the run's root is a link to an unlisted folder at
/// the reading, and is pointed at the listed board before the check after
/// the reads. The listed board's records are never judged off: the reading
/// is on, or the check refuses. The twin: a plain unlisted root left alone
/// reads off and is not moved.
#[test]
fn a_root_link_repointed_at_the_listed_board_after_the_reading_never_judges_it_off_and_a_plain_root_left_alone_reads_off()
 {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let boards = fixture.listed.parent().unwrap();
    let target = boards.join("run.real");
    std::fs::create_dir(&target).unwrap();
    let root = boards.join("run");
    std::os::unix::fs::symlink(&target, &root).unwrap();
    let read = fixture.read(&root);
    std::fs::remove_file(&root).unwrap();
    std::os::unix::fs::symlink(&fixture.listed, &root).unwrap();
    assert!(read.on || read.moved().is_some(), "{read:?}");
    let plain = fixture.read(&target);
    assert!(!plain.on, "{plain:?}");
    assert_eq!(plain.moved(), None);
}

/// Reviewer B's probe: the listed board's folder is swapped for a link to
/// an unlisted folder while the setting is read, and put back before the
/// check after the reads. The reading is on, so the listed board's records
/// are never judged off. The twin: the listed board left in place reads
/// on with no doubt.
#[test]
fn a_listed_board_swapped_for_a_link_during_the_reading_reads_on_and_one_left_in_place_reads_on_plainly()
 {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let kept = fixture.read(&fixture.listed);
    assert!(kept.on && kept.doubt.is_none(), "{kept:?}");
    let aside = fixture.listed.parent().unwrap().join("aside");
    std::fs::rename(&fixture.listed, &aside).unwrap();
    std::os::unix::fs::symlink(&fixture.other, &fixture.listed).unwrap();
    let swapped = fixture.read(&fixture.listed);
    std::fs::remove_file(&fixture.listed).unwrap();
    std::fs::rename(&aside, &fixture.listed).unwrap();
    assert!(swapped.on, "{swapped:?}");
    assert!(swapped.doubt.is_some(), "{swapped:?}");
}

/// The root's identity is taken when the host is made for the plugin call,
/// before the call reads any record, and the reading judges and checks
/// that identity. A listed board renamed into the root's place after the
/// host was made does not read on by its path; the check after the reads
/// refuses. The twin: a root left alone since the host was made is not
/// moved.
#[test]
fn the_root_identity_taken_when_the_host_is_made_is_the_one_judged_and_checked() {
    let fixture = Fixture::new();
    let root = fixture.listed.parent().unwrap().join("run");
    std::fs::create_dir(&root).unwrap();
    fixture.list(&[entry_of(&fixture.listed)]);
    let opened = fixture.file().opened_at(&root);
    let left = SignedRounds::read(&opened, &root);
    assert!(!left.on, "{left:?}");
    assert_eq!(left.moved(), None);
    let opened = fixture.file().opened_at(&root);
    std::fs::rename(&root, fixture.listed.parent().unwrap().join("run.aside")).unwrap();
    std::fs::rename(&fixture.listed, &root).unwrap();
    let swapped = SignedRounds::read(&opened, &root);
    assert!(!swapped.on, "{swapped:?}");
    assert!(swapped.moved().is_some(), "{swapped:?}");
}
