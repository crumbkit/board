//! A host over a real Board whose queries, references, reads and puts are
//! Board's, and whose processes are answers a test sets: `mxv` prints what
//! the test gives it, and with no answer it is not on PATH. It records each
//! process it runs, each put and each warning.

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use board_model::{LogicalPath, Refusal};
use board_ops::{
    Absent, Board, DecideReport, Elsewhere, GetReport, Host, Limit, MountError, MountUpdateReport,
    Plugin, PutError, PutReport, QueryError, QueryReport, ReadError, RefsError, RefsReport, Run,
    Settings, Shown, SyncError, Synced, Variables,
};
use board_plugin::child::{Exited, ProcessError};
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use crate::ServiceMap;

/// How mxv ends.
#[derive(Clone, Debug)]
pub(crate) enum Answer {
    Exits {
        code: i32,
        stdout: String,
        stderr: String,
    },
    Missing,
    Timeout,
}

impl Answer {
    pub(crate) fn printing(code: i32, stdout: &str) -> Self {
        Self::Exits {
            code,
            stdout: stdout.to_owned(),
            stderr: String::new(),
        }
    }
}

pub(crate) struct Real {
    pub(crate) board: Scenario,
    settings: Settings,
    answer: RefCell<Answer>,
    pub(crate) runs: RefCell<Vec<String>>,
    pub(crate) puts: RefCell<Vec<Vec<Value>>>,
    pub(crate) warnings: RefCell<Vec<String>>,
}

impl Real {
    /// A board with the plugin's schemas, called from no directory, whose
    /// mxv is not on PATH.
    pub(crate) fn new() -> Self {
        let board = Scenario::board();
        board.identified();
        for (record_type, schema) in ServiceMap.schemas() {
            board.write(
                &format!(".board/types/{}.schema.json", record_type.as_str()),
                Item::File(board_model::canonical_json(&schema).as_str()),
            );
        }
        Self {
            board,
            settings: Settings {
                now: board_model::moment("2026-11-29T09:00:00Z").unwrap(),
                day_start: None,
                utc_offset: 0,
                caller: None,
                environment: Variables(Vec::new()),
                cache_home: None,
            },
            answer: RefCell::new(Answer::Missing),
            runs: RefCell::default(),
            puts: RefCell::default(),
            warnings: RefCell::default(),
        }
    }

    /// This host called from `directory`.
    pub(crate) fn caller(mut self, directory: PathBuf) -> Self {
        self.settings.caller = Some(directory);
        self
    }

    /// Makes mxv end as `answer` says, whatever its arguments.
    pub(crate) fn mxv(&self, answer: Answer) {
        *self.answer.borrow_mut() = answer;
    }

    /// Makes mxv print `document` and exit 0, or 1 when it lists failures,
    /// as mxv does.
    pub(crate) fn needs(&self, document: &Value) {
        let failed = document["failures"]
            .as_array()
            .is_some_and(|failures| !failures.is_empty());
        self.mxv(Answer::printing(i32::from(failed), &document.to_string()));
    }

    /// The record at `path`, or none.
    pub(crate) fn record(&self, path: &str) -> Option<Value> {
        let file = self
            .board
            .workdir()
            .join(format!("{}.json", path.trim_start_matches('/')));
        let text = std::fs::read_to_string(file).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }

    /// Writes `record` at `path` as another writer would.
    pub(crate) fn write(&self, path: &str, record: &Value) {
        self.board.write(
            &format!("{}.json", path.trim_start_matches('/')),
            Item::File(&record.to_string()),
        );
    }

    /// Every record path under `/service-map/`, in order.
    pub(crate) fn paths(&self) -> Vec<String> {
        let root = self.board.workdir().join("service-map");
        let mut found = Vec::new();
        let mut pending = vec![root];
        while let Some(directory) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&directory) else {
                continue;
            };
            for entry in entries {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else if let Some(stem) = path.to_str().and_then(|p| p.strip_suffix(".json")) {
                    let relative = stem
                        .strip_prefix(self.board.workdir().to_str().unwrap())
                        .unwrap();
                    found.push(relative.to_owned());
                }
            }
        }
        found.sort();
        found
    }

    fn open(&self) -> Board {
        Board::open(self.board.workdir(), None).unwrap()
    }
}

/// An `mxv/needs/v1` document of `rows` and `failures`.
pub(crate) fn document(rows: &[Value], failures: &[Value]) -> Value {
    json!({"schema": "mxv/needs/v1", "data": rows, "failures": failures})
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
    fn get_each(
        &self,
        paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        Ok(self.open().get_each(paths)?.collect())
    }
    fn put(&self, lines: &[Value]) -> Result<PutReport, PutError> {
        self.puts.borrow_mut().push(lines.to_vec());
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        self.open().put_batch(&mut text.join("\n").as_bytes())
    }
    fn call(
        &self,
        _: &board_plugin::Target,
        _: &Value,
    ) -> Result<board_plugin::CallReport, Box<Refusal>> {
        panic!("service-map calls no plugin")
    }
    fn board(&self, _: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>> {
        panic!("service-map opens no other board")
    }
    fn decide(
        &self,
        _: &str,
        _: &LogicalPath,
        _: Option<&Shown>,
    ) -> Result<DecideReport, Box<Refusal>> {
        panic!("service-map asks the owner nothing")
    }
    fn sync(&self, _: bool, _: Duration) -> Result<Synced, SyncError> {
        panic!("service-map syncs nothing")
    }
    fn mount_update(&self, _: &LogicalPath, _: Duration) -> Result<MountUpdateReport, MountError> {
        panic!("service-map updates no mount")
    }
    fn settings(&self) -> &Settings {
        &self.settings
    }
    fn warn(&self, refusal: &Refusal) {
        let line = format!("{}: {}", refusal.code.as_str(), refusal.message);
        let mut warnings = self.warnings.borrow_mut();
        if !warnings.contains(&line) {
            warnings.push(line);
        }
    }
    fn run_hiding(&self, run: &Run<'_>, hidden: &[&str]) -> Result<Exited, ProcessError> {
        assert_eq!(hidden, [] as [&str; 0]);
        assert_eq!(run.directory, None);
        let command = std::iter::once(run.program)
            .chain(run.arguments.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        self.runs.borrow_mut().push(command);
        match self.answer.borrow().clone() {
            Answer::Exits {
                code,
                stdout,
                stderr,
            } => Ok(Exited {
                code: Some(code),
                stdout: stdout.into_bytes(),
                stderr: stderr.into_bytes(),
            }),
            Answer::Missing => Err(ProcessError::NotStarted {
                source: io::Error::from(io::ErrorKind::NotFound),
            }),
            Answer::Timeout => Err(ProcessError::Timeout { stderr: Vec::new() }),
        }
    }
}
