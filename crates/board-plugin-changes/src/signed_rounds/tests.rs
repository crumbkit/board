#![expect(
    clippy::disallowed_methods,
    reason = "the tests write the owner's file and swap their own fixture folders"
)]

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use board_model::{LogicalPath, Refusal};
use board_ops::signed_rounds::{SignedRounds, SignedRoundsFile};
use board_ops::{
    Absent, DecideReport, Elsewhere, GetReport, Host, Limit, MountError, MountUpdateReport,
    PutError, PutReport, QueryError, QueryReport, ReadError, RefsError, RefsReport, Settings,
    Shown, SyncError, Synced, Variables,
};
use board_plugin::{CallReport, Target};
use serde_json::{Value, json};

use super::{MOVED, confirm, on_at, own, reading};

const CHANGE: &str = "/changes/t";

/// An owner's file in `home` listing the folder at `root` by identity.
fn listing(home: &Path, root: &Path) -> SignedRoundsFile {
    let found = board_plugin::descriptor::identity(root).unwrap();
    let folder = home.join(".config/board");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("signed-rounds.json");
    let body = json!({"$type": "changes/signed-rounds/v1", "boards": [
        {"path": root.canonicalize().unwrap(), "device": found.device, "inode": found.inode},
    ]});
    std::fs::write(&file, body.to_string()).unwrap();
    SignedRoundsFile::at(Some(file))
}

/// A host whose board is at `root`, or names no root, and whose `refs`
/// finds /changes/t in its own board or, once `mounted` is set, through a
/// mount of the board at `held`.
struct Holding {
    root: Option<PathBuf>,
    held: PathBuf,
    file: SignedRoundsFile,
    mounted: Cell<bool>,
    /// How many times a reading asked for the owner's file.
    reads: Cell<usize>,
    settings: Settings,
}

impl Holding {
    fn new(root: Option<PathBuf>, held: PathBuf, file: SignedRoundsFile) -> Self {
        Self {
            root,
            held,
            file,
            mounted: Cell::new(false),
            reads: Cell::new(0),
            settings: Settings {
                now: SystemTime::UNIX_EPOCH,
                day_start: None,
                utc_offset: 0,
                caller: None,
                environment: Variables::default(),
                cache_home: None,
            },
        }
    }

    fn location(repository: &Path, path: &str) -> board_model::Location {
        board_model::Location {
            board: board_model::Board {
                repository: repository.to_path_buf(),
                source: board_model::Source::WorkingTree,
            },
            path: path.to_owned(),
            object: board_model::Object::Blob(
                board_model::ObjectId::from_hex(&"1".repeat(40)).unwrap(),
            ),
            pointers: Vec::new(),
            follow: None,
        }
    }
}

impl Host for Holding {
    fn board_root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    fn signed_rounds_file(&self) -> SignedRoundsFile {
        self.reads.set(self.reads.get() + 1);
        self.file.clone()
    }

    fn query(&self, _sql: &str, _limit: Limit) -> Result<QueryReport, QueryError> {
        unreachable!("the reading queries nothing")
    }

    /// /changes/t in this board, or through the mount at /p once mounted.
    fn refs(
        &self,
        paths: &[LogicalPath],
        _absent: Absent,
        _fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        let own = self.root.clone().unwrap_or_default();
        Ok((paths.iter())
            .map(|path| {
                let mut location = Self::location(&own, "changes/t.json");
                if self.mounted.get() {
                    let mut held = Self::location(&self.held, "changes/t.json");
                    held.pointers = vec![Self::location(&own, "p.json")];
                    location = held;
                }
                Ok(RefsReport {
                    location,
                    display: path.clone(),
                    from: Vec::new(),
                    to: Vec::new(),
                    memory: None,
                    missing: None,
                })
            })
            .collect())
    }

    fn get_each(
        &self,
        _paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        unreachable!("the reading gets nothing")
    }

    fn put(&self, _lines: &[Value]) -> Result<PutReport, PutError> {
        unreachable!("the reading writes nothing")
    }

    fn call(&self, _target: &Target, _input: &Value) -> Result<CallReport, Box<Refusal>> {
        unreachable!("the reading calls no plugin")
    }

    fn board(&self, _elsewhere: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>> {
        unreachable!("the reading opens no board")
    }

    fn decide(
        &self,
        _capability: &str,
        _path: &LogicalPath,
        _shown: Option<&Shown>,
    ) -> Result<DecideReport, Box<Refusal>> {
        unreachable!("the reading asks nothing")
    }

    fn decided(
        &self,
        _capability: &str,
        _path: &LogicalPath,
        _shown: Option<&Shown>,
    ) -> Result<Option<DecideReport>, Box<Refusal>> {
        unreachable!("the reading asks nothing")
    }

    fn sync(&self, _push: bool, _deadline: Duration) -> Result<Synced, SyncError> {
        unreachable!("the reading syncs nothing")
    }

    fn mount_update(
        &self,
        _path: &LogicalPath,
        _deadline: Duration,
    ) -> Result<MountUpdateReport, MountError> {
        unreachable!("the reading updates no mount")
    }

    fn settings(&self) -> &Settings {
        &self.settings
    }
}

/// Two board folders in a scratch home, `listed` named in the owner's
/// file, and `unlisted` not.
struct Boards {
    scenario: board_scenario::Scenario,
    listed: PathBuf,
    unlisted: PathBuf,
}

impl Boards {
    fn new() -> Self {
        let scenario = board_scenario::Scenario::new();
        let home = scenario.workdir().canonicalize().unwrap();
        let listed = home.join("listed");
        let unlisted = home.join("unlisted");
        std::fs::create_dir_all(listed.join(".git")).unwrap();
        std::fs::create_dir_all(unlisted.join(".git")).unwrap();
        Self {
            scenario,
            listed,
            unlisted,
        }
    }

    fn file(&self) -> SignedRoundsFile {
        listing(self.scenario.workdir(), &self.listed)
    }
}

/// The gates refuse with `changes::signed_rounds::moved` when another
/// folder takes the board's place between the reading and the check after
/// the reads. The twin: a board left in place is confirmed.
#[test]
fn a_root_swapped_after_the_reading_refuses_with_moved_and_one_left_in_place_is_confirmed() {
    let boards = Boards::new();
    let file = boards.file();
    let host = Holding::new(Some(boards.listed.clone()), boards.unlisted.clone(), file);
    let kept = reading(&host, CHANGE).unwrap();
    assert!(kept.on, "{kept:?}");
    assert!(confirm(&host, CHANGE, &kept).is_ok());
    let home = boards.listed.parent().unwrap();
    std::fs::rename(&boards.listed, home.join("aside")).unwrap();
    std::fs::rename(&boards.unlisted, &boards.listed).unwrap();
    let refused = confirm(&host, CHANGE, &kept).unwrap_err();
    assert_eq!(refused.code, MOVED, "{}", refused.message);
    assert!(
        refused.message.contains("run the command again"),
        "{}",
        refused.message
    );
}

/// A change that Board found in the run's own board when it read the
/// setting, and that a mount of the listed board holds by the check after
/// the reads, refuses with `changes::signed_rounds::moved`, since its
/// records may come from the listed board. The twin: a change still in
/// the run's own board is confirmed.
#[test]
fn a_change_that_a_mount_holds_by_the_check_refuses_with_moved_and_one_still_held_here_is_confirmed()
 {
    let boards = Boards::new();
    let file = boards.file();
    let host = Holding::new(Some(boards.unlisted.clone()), boards.listed.clone(), file);
    let read = reading(&host, CHANGE).unwrap();
    assert!(!read.on, "{read:?}");
    assert!(confirm(&host, CHANGE, &read).is_ok());
    host.mounted.set(true);
    let refused = confirm(&host, CHANGE, &read).unwrap_err();
    assert_eq!(refused.code, MOVED, "{}", refused.message);
    assert!(refused.message.contains("mount"), "{}", refused.message);
}

/// A host that names no board root reads on, so a later host that forgets
/// one fails closed. The twin: the same host with an unlisted root reads
/// off.
#[test]
fn a_host_with_no_board_root_reads_on_and_one_with_an_unlisted_root_reads_off() {
    let boards = Boards::new();
    let rootless = Holding::new(None, boards.listed.clone(), boards.file());
    let read: SignedRounds = own(&rootless);
    assert!(read.on, "{read:?}");
    let rooted = Holding::new(
        Some(boards.unlisted.clone()),
        boards.listed.clone(),
        boards.file(),
    );
    assert!(!own(&rooted).on);
}

/// Reviewer B4's finding: `changes round` read the run's own board's state,
/// and so scanned every listed board, once per item. It now reads it once
/// per call and passes it on, so an item in the run's own board reads
/// neither the owner's file nor the listed boards. The twin: an item held
/// by a board reached through a mount reads the file for that board.
#[test]
fn an_item_in_the_runs_own_board_reads_no_file_and_one_through_a_mount_reads_it() {
    let boards = Boards::new();
    let host = Holding::new(
        Some(boards.unlisted.clone()),
        boards.listed.clone(),
        boards.file(),
    );
    let own_root = boards.unlisted.to_string_lossy();
    assert!(!on_at(&host, false, &own_root, &own_root));
    assert!(on_at(&host, true, &own_root, &own_root));
    assert_eq!(host.reads.get(), 0);
    assert!(on_at(
        &host,
        false,
        &own_root,
        &boards.listed.to_string_lossy()
    ));
    assert_eq!(host.reads.get(), 1);
}
