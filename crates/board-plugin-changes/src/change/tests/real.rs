//! A host over a real Board, which answers only queries and refs: a board
//! that mounts a clone at `/repos/work` and holds, between its own tree and
//! the clone, a record, a plain Markdown file, a degraded record, a record
//! with an uncommitted edit and a directory.

use std::time::SystemTime;

use board_model::{LogicalPath, Refusal};
use board_ops::{
    Absent, Board, DecideReport, Elsewhere, GetReport, Host, Limit, MountError, MountUpdateReport,
    PutError, PutReport, QueryError, QueryReport, ReadError, RefsError, RefsReport, Settings,
    Shown, SyncError, Synced, Variables,
};
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

/// The loose record type the fixture's records have, which requires `n`.
const SCHEMA: &str = r#"{"type": "object", "required": ["n"]}"#;
const SCHEMA_PATH: &str = ".board/types/test/note/v1.schema.json";

/// A record in the board's own tree.
pub(crate) const RECORD: &str = "/notes/kept";
/// A Markdown file that is no record.
pub(crate) const PLAIN: &str = "/notes/plain.md";
/// A record its schema refuses.
pub(crate) const DEGRADED: &str = "/notes/degraded";
/// A record committed with `n` 1 and edited to `n` 2 in the working tree.
pub(crate) const EDITED: &str = "/notes/edited";
/// A directory, which no entry holds.
pub(crate) const DIRECTORY: &str = "/notes";
/// The mount, an entry that has a type and is no record.
pub(crate) const MOUNT: &str = "/repos/work";
/// A record in the mounted clone.
pub(crate) const MOUNTED: &str = "/repos/work/tasks/mounted";
/// A Markdown file in the mounted clone.
pub(crate) const MOUNTED_PLAIN: &str = "/repos/work/tasks/plain.md";
/// A record and a file of the same bytes that share one name, so two
/// entries hold the path.
pub(crate) const TWIN: &str = "/notes/twin";
/// A path nothing holds.
pub(crate) const ABSENT: &str = "/notes/absent";

pub(crate) struct Real {
    board: Scenario,
    _remote: Scenario,
    _clone: Scenario,
    settings: Settings,
}

fn note(n: u64) -> String {
    json!({"$type": "test/note/v1", "n": n}).to_string()
}

impl Real {
    pub(crate) fn new() -> Self {
        let remote = Scenario::new();
        let mounted = note(3);
        let started = remote.commit(&[
            (".board/board.json", r#"{"$type": "board/config/v1"}"#),
            (SCHEMA_PATH, SCHEMA),
            ("tasks/mounted.json", &mounted),
            ("tasks/plain.md", "# Mounted\n\nPlain text.\n"),
        ]);
        let clone = Scenario::clone_of(&remote);
        clone.identified();
        let board = Scenario::board();
        board.identified();
        let kept = note(1);
        let degraded = json!({"$type": "test/note/v1"}).to_string();
        let mount = json!({"$type": "board/mount/v1", "repo": clone.path(), "follow": "main", "commit": started.to_string()}).to_string();
        let committed = [
            (".board/board.json", r#"{"$type": "board/config/v1"}"#),
            (SCHEMA_PATH, SCHEMA),
            ("repos/work.json", mount.as_str()),
            ("notes/kept.json", kept.as_str()),
            ("notes/plain.md", "# Plain\n\nNo record.\n"),
            ("notes/degraded.json", degraded.as_str()),
            ("notes/edited.json", kept.as_str()),
            ("notes/twin.json", kept.as_str()),
            ("notes/twin", kept.as_str()),
        ];
        board.commit(&committed);
        for (path, text) in committed {
            board.write(path, Item::File(text));
        }
        board.write("notes/edited.json", Item::Fresh(&note(2)));
        Self {
            board,
            _remote: remote,
            _clone: clone,
            settings: Settings {
                now: SystemTime::now(),
                day_start: None,
                utc_offset: 0,
                caller: None,
                environment: Variables::default(),
                cache_home: None,
            },
        }
    }

    fn open(&self) -> Board {
        Board::open(self.board.workdir(), None).unwrap()
    }

    /// The rows `sql` returns, sorted, so two queries' rows compare whatever
    /// order SQLite gives them in.
    pub(crate) fn sorted(&self, sql: &str) -> Vec<Vec<Value>> {
        let mut rows = self.query(sql, Limit::ALL).unwrap().rows;
        rows.sort_by_key(|row| Value::Array(row.clone()).to_string());
        rows
    }
}

impl Host for Real {
    fn query(&self, sql: &str, limit: Limit) -> Result<QueryReport, QueryError> {
        assert_eq!(limit, Limit::ALL);
        self.open().query(sql, usize::MAX, None, None)
    }
    fn refs(
        &self,
        paths: &[LogicalPath],
        absent: Absent,
        fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        Ok(self
            .open()
            .refs(paths, absent, fields, None, None)?
            .collect())
    }
    fn get_each(&self, _: &[LogicalPath]) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        unreachable!("referenced reads no files")
    }
    fn put(&self, _: &[Value]) -> Result<PutReport, PutError> {
        unreachable!("referenced writes nothing")
    }
    fn call(
        &self,
        _: &board_plugin::Target,
        _: &Value,
    ) -> Result<board_plugin::CallReport, Box<Refusal>> {
        unreachable!("referenced calls no plugin")
    }
    fn board(&self, _: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>> {
        unreachable!("referenced opens no other board")
    }
    fn decide(
        &self,
        _: &str,
        _: &LogicalPath,
        _: Option<&Shown>,
    ) -> Result<DecideReport, Box<Refusal>> {
        unreachable!("referenced asks the owner nothing")
    }
    fn sync(&self, _: bool, _: std::time::Duration) -> Result<Synced, SyncError> {
        unreachable!("referenced syncs nothing")
    }
    fn mount_update(
        &self,
        _: &LogicalPath,
        _: std::time::Duration,
    ) -> Result<MountUpdateReport, MountError> {
        unreachable!("referenced updates no mount")
    }
    fn settings(&self) -> &Settings {
        &self.settings
    }
}
