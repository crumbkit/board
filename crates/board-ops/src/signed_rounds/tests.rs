//! The owner's file decides which boards need signed rounds. Each input
//! that reads on has a twin that reads as its content says.

#![expect(
    clippy::disallowed_methods,
    reason = "the tests write, move and swap their own fixture files and folders"
)]

use std::path::{Path, PathBuf};

use board_plugin::descriptor::Place;
use serde_json::{Value, json};

use super::git::{Sharing, sharing_within};
use super::{
    Checked, Entry, Listed, MOST_BOARDS, MOST_BYTES, Root, Shared, SignedRounds, SignedRoundsFile,
    checked,
};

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
            std::fs::create_dir_all(each.join(".git")).unwrap();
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
        git: Ok(Shared {
            path: fixture.other.join(".git"),
            device: 9,
            inode: 10,
            parts: Vec::new(),
            linked: None,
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
    std::fs::remove_dir_all(&fixture.listed).unwrap();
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
    std::fs::create_dir_all(target.join(".git")).unwrap();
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
    std::fs::create_dir_all(root.join(".git")).unwrap();
    fixture.list(&[entry_of(&fixture.listed)]);
    let opened = fixture.file().opened_at(&root, &root.join(".git"));
    let left = SignedRounds::read(&opened, &root);
    assert!(!left.on, "{left:?}");
    assert_eq!(left.moved(), None);
    let opened = fixture.file().opened_at(&root, &root.join(".git"));
    std::fs::rename(&root, fixture.listed.parent().unwrap().join("run.aside")).unwrap();
    std::fs::rename(&fixture.listed, &root).unwrap();
    let swapped = SignedRounds::read(&opened, &root);
    assert!(!swapped.on, "{swapped:?}");
    assert!(swapped.moved().is_some(), "{swapped:?}");
}

/// A folder whose `.git` file names `git_dir`, as `git worktree add` and
/// `git init --separate-git-dir` write one.
fn alias(at: &Path, git_dir: &Path) {
    write(
        &at.join(".git"),
        format!("gitdir: {}\n", git_dir.display()).as_bytes(),
    );
}

/// A linked worktree of the repository whose main worktree is `main`, as
/// `git worktree add` lays it out: a `.git` file naming a folder under
/// the main git directory, whose `commondir` file names that directory.
fn worktree(main: &Path, at: &Path) {
    let name = at.file_name().unwrap();
    let private = main.join(".git/worktrees").join(name);
    write(&private.join("commondir"), b"../..\n");
    write(&private.join("HEAD"), b"ref: refs/heads/w\n");
    alias(at, &private);
}

/// Reviewer A3's probe: a folder whose `.git` file names the listed
/// board's git directory reads and writes the listed board's repository,
/// so it reads on. The twin: a folder whose `.git` file names an unlisted
/// board's git directory reads off.
#[test]
fn a_folder_whose_git_file_names_a_listed_boards_git_directory_reads_on_and_one_naming_an_unlisted_one_reads_off()
 {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let boards = fixture.listed.parent().unwrap();
    let shared = boards.join("shared");
    alias(&shared, &fixture.listed.join(".git"));
    let read = fixture.read(&shared);
    assert!(read.on, "{read:?}");
    assert!(read.doubt.is_none(), "{read:?}");
    assert!(read.why.contains("git directory"), "{read:?}");
    let relative = boards.join("relative");
    write(&relative.join(".git"), b"gitdir: ../listed/.git\n");
    assert!(fixture.read(&relative).on);
    let apart = boards.join("apart");
    alias(&apart, &fixture.other.join(".git"));
    let read = fixture.read(&apart);
    assert!(!read.on, "{read:?}");
}

/// A linked worktree of the listed board shares its git directory, so it
/// reads on. The twin: a linked worktree of an unlisted board reads off.
#[test]
fn a_linked_worktree_of_a_listed_board_reads_on_and_one_of_an_unlisted_board_reads_off() {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let boards = fixture.listed.parent().unwrap();
    let linked = boards.join("linked");
    worktree(&fixture.listed, &linked);
    let read = fixture.read(&linked);
    assert!(read.on, "{read:?}");
    let apart = boards.join("apart");
    worktree(&fixture.other, &apart);
    let read = fixture.read(&apart);
    assert!(!read.on, "{read:?}");
}

/// The listed board's own `.git` moved aside and replaced by a file that
/// names it: a folder naming the moved git directory still shares the
/// listed board's repository, so it reads on. A listed board whose git
/// directory Board cannot find reads every other board on. The twin: the
/// listed board with its git directory in place leaves an unlisted board
/// off.
#[test]
fn a_listed_board_whose_git_directory_moved_still_reads_its_aliases_on_and_one_with_none_reads_every_board_on()
 {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    assert!(!fixture.read(&fixture.other).on);
    let boards = fixture.listed.parent().unwrap();
    let moved = boards.join("moved.git");
    std::fs::rename(fixture.listed.join(".git"), &moved).unwrap();
    alias(&fixture.listed, &moved);
    let shared = boards.join("shared");
    alias(&shared, &moved);
    assert!(fixture.read(&shared).on);
    std::fs::remove_file(fixture.listed.join(".git")).unwrap();
    let read = fixture.read(&fixture.other);
    assert!(read.on, "{read:?}");
    assert!(
        read.doubt.as_deref().unwrap().contains("git directory"),
        "{read:?}"
    );
}

/// A run's root whose git directory Board cannot find reads on while the
/// file lists a board. The twin: one with a git directory reads off.
#[test]
fn a_root_with_no_git_directory_reads_on_while_a_board_is_listed_and_one_with_its_git_directory_reads_off()
 {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let bare = fixture.listed.parent().unwrap().join("bare");
    std::fs::create_dir(&bare).unwrap();
    let read = fixture.read(&bare);
    assert!(read.on, "{read:?}");
    assert!(read.unreadable, "{read:?}");
    assert!(!fixture.read(&fixture.other).on);
}

/// The git directory the host found is checked again after the reads: a
/// git directory swapped for the listed board's between the two checks
/// is moved. The twin: one left alone is not.
#[test]
fn a_git_directory_swapped_after_the_reading_is_moved_and_one_left_alone_is_not() {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let boards = fixture.listed.parent().unwrap();
    let run = boards.join("run");
    let own = boards.join("run.git");
    std::fs::create_dir_all(&own).unwrap();
    alias(&run, &own);
    let opened = fixture.file().opened_at(&run, &own);
    let left = SignedRounds::read(&opened, &run);
    assert!(!left.on, "{left:?}");
    assert_eq!(left.moved(), None);
    std::fs::rename(&own, boards.join("run.git.aside")).unwrap();
    std::os::unix::fs::symlink(fixture.listed.join(".git"), &own).unwrap();
    let moved = left.moved().unwrap();
    assert!(moved.contains("git directory"), "{moved}");
}

/// Board checks the listed boards under a deadline, so a listed path on a
/// volume that does not answer cannot hold a run: an entry not checked in
/// time has no result. The twin: an entry checked in time has one.
#[test]
fn an_entry_not_checked_before_the_deadline_has_no_result_and_one_checked_in_time_has_one() {
    let entries = vec![
        Entry {
            path: "/quick".into(),
            device: 1,
            inode: 1,
        },
        Entry {
            path: "/slow".into(),
            device: 2,
            inode: 2,
        },
    ];
    let results = checked(&entries, std::time::Duration::from_millis(200), |entry| {
        if entry.path == "/slow" {
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        Checked {
            root: Err("unchecked".into()),
            git: Err("unchecked".into()),
        }
    });
    assert!(results[0].is_some());
    assert!(results[1].is_none());
}

/// Board's environment sets a variable that makes the dynamic loader load
/// other code into Board, which could answer the passwd lookup with another
/// home and so another file: every board reads on, naming the variable.
/// The twin: an environment without one reads the file as it says.
#[test]
fn a_loader_variable_in_boards_environment_reads_every_board_on_and_an_environment_without_one_reads_the_file()
 {
    let fixture = Fixture::new();
    for name in [
        "DYLD_INSERT_LIBRARIES",
        "DYLD_LIBRARY_PATH",
        "DYLD_FRAMEWORK_PATH",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "LD_PRELOAD",
        "LD_AUDIT",
        "LD_LIBRARY_PATH",
    ] {
        let file = fixture.file().loaded_by(["PATH", name]);
        let read = SignedRounds::read(&file, &fixture.other);
        assert!(read.on, "{name}: {read:?}");
        assert!(read.unreadable, "{name}: {read:?}");
        assert!(read.doubt.as_deref().unwrap().contains(name), "{read:?}");
    }
    let file = fixture.file().loaded_by(["PATH", "HOME", "LD", "XDYLD_X"]);
    let read = SignedRounds::read(&file, &fixture.other);
    assert!(!read.on, "{read:?}");
}

/// A git directory at `at` with its own `HEAD`, and `refs/heads` and
/// `objects` folders, as `git init` lays one out.
fn git_dir(at: &Path) {
    write(&at.join("HEAD"), b"ref: refs/heads/main\n");
    std::fs::create_dir_all(at.join("refs/heads")).unwrap();
    std::fs::create_dir_all(at.join("objects")).unwrap();
}

/// Reviewer A4's probe: a folder with its own `.git` folder whose `refs`
/// and `objects` are links to the listed board's writes the listed board's
/// branches, so it reads on. A hard-linked `packed-refs` reads on too, and
/// a link to an unlisted board's `refs` reads on in doubt. The twin: a
/// folder whose `.git` holds its own `refs`, `objects` and `packed-refs`
/// reads off.
#[test]
fn a_git_directory_whose_refs_or_objects_lead_to_a_listed_boards_reads_on_and_one_with_its_own_reads_off()
 {
    let fixture = Fixture::new();
    let listed = fixture.listed.join(".git");
    git_dir(&listed);
    write(&listed.join("packed-refs"), b"# pack-refs\n");
    git_dir(&fixture.other.join(".git"));
    fixture.list(&[entry_of(&fixture.listed)]);
    let boards = fixture.listed.parent().unwrap();
    let linked = boards.join("linked");
    write(&linked.join(".git/HEAD"), b"ref: refs/heads/main\n");
    for part in ["refs", "objects"] {
        std::os::unix::fs::symlink(listed.join(part), linked.join(".git").join(part)).unwrap();
    }
    let read = fixture.read(&linked);
    assert!(read.on, "{read:?}");
    assert!(read.doubt.is_none(), "{read:?}");
    let packed = boards.join("packed");
    git_dir(&packed.join(".git"));
    std::fs::hard_link(listed.join("packed-refs"), packed.join(".git/packed-refs")).unwrap();
    assert!(fixture.read(&packed).on);
    let elsewhere = boards.join("elsewhere");
    write(&elsewhere.join(".git/HEAD"), b"ref: refs/heads/main\n");
    let other_refs = fixture.other.join(".git/refs");
    std::os::unix::fs::symlink(&other_refs, elsewhere.join(".git/refs")).unwrap();
    let read = fixture.read(&elsewhere);
    assert!(read.on, "{read:?}");
    assert!(
        read.doubt.as_deref().unwrap().contains("symbolic link"),
        "{read:?}"
    );
    let own = boards.join("own");
    git_dir(&own.join(".git"));
    write(&own.join(".git/packed-refs"), b"# pack-refs\n");
    let read = fixture.read(&own);
    assert!(!read.on, "{read:?}");
}

/// Reviewer B4's probe: the listed board's `.git` folder is renamed inside
/// its folder, a linked worktree is pointed at the renamed folder, and the
/// listed board gets a `.git` file naming an empty git directory. The
/// worktree writes the listed board's repository, so it reads on. The
/// twin: a repository nested deeper in the listed board's folder is
/// another repository and reads off.
#[test]
fn a_worktree_of_a_listed_boards_git_directory_renamed_in_its_folder_reads_on_and_a_nested_repository_reads_off()
 {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let boards = fixture.listed.parent().unwrap();
    let linked = boards.join("linked");
    worktree(&fixture.listed, &linked);
    let renamed = fixture.listed.join(".git-real");
    std::fs::rename(fixture.listed.join(".git"), &renamed).unwrap();
    let private = renamed.join("worktrees/linked");
    write(
        &linked.join(".git"),
        format!("gitdir: {}\n", private.display()).as_bytes(),
    );
    let decoy = boards.join("decoy.git");
    std::fs::create_dir_all(&decoy).unwrap();
    alias(&fixture.listed, &decoy);
    let read = fixture.read(&linked);
    assert!(read.on, "{read:?}");
    assert!(read.why.contains("whose folder holds"), "{read:?}");
    let nested = fixture.listed.join("repos/nested");
    git_dir(&nested.join(".git"));
    let read = fixture.read(&nested);
    assert!(!read.on, "{read:?}");
}

/// Reviewer B4's gap: a listed entry not checked within the deadline
/// leaves Board in doubt whether the run shares its git directory, so the
/// run reads on. The twin: the same entry checked in time, with another
/// git directory, shares nothing.
#[test]
fn a_listed_entry_not_checked_before_the_deadline_leaves_sharing_in_doubt_and_one_checked_in_time_shares_nothing()
 {
    let fixture = Fixture::new();
    let git = Shared::of(&fixture.other).unwrap();
    let entries = [Entry {
        path: fixture.listed.to_string_lossy().into_owned(),
        device: 1,
        inode: 1,
    }];
    let wait = std::time::Duration::from_millis(200);
    let slow = |entry: &Entry| {
        std::thread::sleep(std::time::Duration::from_secs(5));
        Checked::at(entry)
    };
    let found = sharing_within(&entries, &git, wait, slow);
    assert!(
        matches!(&found, Sharing::Doubt(why) if why.contains("could not check")),
        "{found:?}"
    );
    let found = sharing_within(&entries, &git, wait, Checked::at);
    assert!(matches!(found, Sharing::None), "{found:?}");
}

/// The owner's answer 17ba closes the copy route: while the file lists any
/// board, `github push`, `github pr-create` and `github merge` read every
/// board on, a board the file does not list included, and so does every
/// call they make, such as the `changes.next` that merge runs. The twins:
/// another capability reads an unlisted board off, and with no file or a
/// file that lists no board those effects read off as before.
#[test]
fn a_sending_github_effect_reads_every_board_on_while_any_board_is_listed_and_off_with_none_listed()
{
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    for capability in ["push", "pr-create", "merge"] {
        let file = fixture.file().called("github", capability);
        let read = SignedRounds::read(&file, &fixture.other);
        assert!(read.on, "{capability}: {read:?}");
        assert!(read.doubt.is_none(), "{read:?}");
        assert!(
            read.why.contains(&format!("`board github {capability}`")),
            "{read:?}"
        );
    }
    let nested = (fixture.file().called("github", "merge"))
        .opened_at(&fixture.other, &fixture.other.join(".git"))
        .called("changes", "next");
    let read = SignedRounds::read(&nested, &fixture.other);
    assert!(read.on, "{read:?}");
    assert!(read.why.contains("`board github merge`"), "{read:?}");
    for (plugin, capability) in [("changes", "next"), ("github", "ci"), ("git", "merge")] {
        let file = fixture.file().called(plugin, capability);
        let read = SignedRounds::read(&file, &fixture.other);
        assert!(!read.on, "{plugin}.{capability}: {read:?}");
    }
    fixture.list(&[]);
    let read = SignedRounds::read(&fixture.file().called("github", "merge"), &fixture.other);
    assert!(!read.on, "{read:?}");
    std::fs::remove_file(fixture.folder().join("signed-rounds.json")).unwrap();
    let read = SignedRounds::read(&fixture.file().called("github", "merge"), &fixture.other);
    assert!(!read.on, "{read:?}");
}

/// The owner's answer approve-and-close-carried: a reading taken in a
/// sending effect names that effect, as a nested call reads it and through
/// a mount, so the changes plugin's carried owner checks count only what
/// the owner signed; a reading taken outside one names none.
#[test]
fn a_reading_in_a_sending_effect_names_the_effect_and_one_outside_it_names_none() {
    let fixture = Fixture::new();
    fixture.list(&[entry_of(&fixture.listed)]);
    let nested = (fixture.file().called("github", "merge"))
        .opened_at(&fixture.other, &fixture.other.join(".git"))
        .called("changes", "next");
    for read in [
        SignedRounds::read(&nested, &fixture.other),
        SignedRounds::read(&nested, &fixture.listed),
        SignedRounds::through_mount(&nested, "/elsewhere"),
        SignedRounds::rootless(&nested),
    ] {
        assert_eq!(read.sending.as_deref(), Some("github merge"), "{read:?}");
    }
    let outside = fixture.file().called("changes", "next");
    for read in [
        SignedRounds::read(&outside, &fixture.listed),
        SignedRounds::read(&outside, &fixture.other),
        SignedRounds::through_mount(&outside, "/elsewhere"),
    ] {
        assert!(read.sending.is_none(), "{read:?}");
    }
}

/// What the owner's file of `fixture` says when each folder or file whose
/// path ends in `mounted` reports device 7, as a mount there would.
fn read_mounted(fixture: &Fixture, mounted: &str, root: &Path) -> SignedRounds {
    let device = |path: &Path, place: Place| {
        if path.ends_with(mounted) {
            Place { device: 7, ..place }
        } else {
            place
        }
    };
    let file = fixture.file();
    let listed = super::file::listed_as(&file, &device);
    SignedRounds::judge(&file, listed, &Root::open(root))
}

/// Reviewer B5's medium: a disk image attached over the owner's home,
/// `.config` or `.config/board` hides the file, which read every board off.
/// A home, `.config` or `.config/board` whose device differs from its
/// parent's reads every board on as unreadable, naming the mount point,
/// whether the file is missing or lists no board. The twin: on one device,
/// a missing file reads off and an empty list reads off.
#[test]
fn a_home_or_config_folder_on_another_device_reads_every_board_on_and_on_one_device_a_missing_file_reads_off()
 {
    let fixture = Fixture::new();
    let home = fixture.home.path().file_name().unwrap().to_str().unwrap();
    std::fs::create_dir_all(fixture.folder()).unwrap();
    for listing in [false, true] {
        if listing {
            fixture.list(&[]);
        }
        for mounted in [home, ".config", "board"] {
            let read = read_mounted(&fixture, mounted, &fixture.other);
            assert!(read.on && read.unreadable, "{mounted}: {read:?}");
            let doubt = read.doubt.clone().unwrap_or_default();
            assert!(doubt.contains("on another device"), "{doubt}");
            assert!(doubt.contains(mounted), "{doubt}");
        }
        let plain = read_mounted(&fixture, "nothing-mounted", &fixture.other);
        assert!(!plain.on && plain.doubt.is_none(), "{plain:?}");
    }
    std::fs::remove_dir_all(fixture.home.path().join(".config")).unwrap();
    let below = read_mounted(&fixture, home, &fixture.other);
    assert!(below.on && below.unreadable, "{below:?}");
    let missing = read_mounted(&fixture, "nothing-mounted", &fixture.other);
    assert!(!missing.on && !missing.listed, "{missing:?}");
}

/// The github plugin's merge and push checks bind while the file lists a
/// board or cannot be trusted. The twins: with no file, or a file that
/// lists no board, they do not.
#[test]
fn the_file_binds_the_sending_effects_while_it_lists_a_board_or_cannot_be_trusted_and_not_otherwise()
 {
    let fixture = Fixture::new();
    assert_eq!(fixture.file().binding(), None);
    fixture.list(&[]);
    assert_eq!(fixture.file().binding(), None);
    fixture.list(&[json!({"path": "/b", "device": 1, "inode": 2})]);
    let listed = fixture.file().binding().unwrap();
    assert!(listed.contains("lists 1 board"), "{listed}");
    fixture.write_file(b"{\"$type\": ");
    let doubtful = fixture.file().binding().unwrap();
    assert!(doubtful.contains("does not parse"), "{doubtful}");
    assert!(SignedRoundsFile::at(None).binding().is_some());
}

/// Reviewer B6's medium: on Linux a bind mount over the owner's home,
/// `.config` or `.config/board` keeps the device, so only its mount id
/// shows it. A folder on another mount of the same device reads every
/// board on as unreadable, naming it. The twin: on one mount a missing
/// file reads off.
#[test]
fn a_config_folder_on_another_mount_of_the_same_device_reads_every_board_on_and_on_one_mount_a_missing_file_reads_off()
 {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.folder()).unwrap();
    let file = fixture.file();
    for bound in [".config", "board"] {
        let place = |path: &Path, place: Place| {
            if path.ends_with(bound) {
                Place { mount: 7, ..place }
            } else {
                place
            }
        };
        let listed = super::file::listed_as(&file, &place);
        let read = SignedRounds::judge(&file, listed, &Root::open(&fixture.other));
        assert!(read.on && read.unreadable, "{bound}: {read:?}");
        assert!(read.doubt.unwrap_or_default().contains(bound), "{bound}");
    }
    let listed = super::file::listed_as(&file, &|_, place| place);
    let read = SignedRounds::judge(&file, listed, &Root::open(&fixture.other));
    assert!(!read.on && read.doubt.is_none(), "{read:?}");
}

/// Reviewers A6 and B6: in a user namespace other than the first, which an
/// unprivileged process can enter on Linux, its own mounts can hide the
/// file, so a uid map other than the first namespace's, or one Board cannot
/// read, reads every board on. The twin: the first namespace's map trusts
/// the walk.
#[test]
fn a_uid_map_other_than_the_first_namespaces_reads_every_board_on_and_the_first_namespaces_does_not()
 {
    let first = "         0          0 4294967295\n";
    assert_eq!(super::file::namespaced(Ok(first.to_owned())), None);
    let inner = super::file::namespaced(Ok("         0       1000          1\n".to_owned()));
    assert!(inner.unwrap().contains("user namespace"));
    let two = format!("{first}{first}");
    assert!(super::file::namespaced(Ok(two)).is_some());
    let unread = super::file::namespaced(Err("it is not on procfs".to_owned()));
    assert!(unread.unwrap().contains("it is not on procfs"));
}
