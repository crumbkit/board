//! What a change's references read as: when the tree stops one of them,
//! such as a reference beneath a mount whose repository is gone, and on a
//! real board that holds every kind of entry a reference can reach.

mod real;

use board_model::{Code, LogicalPath};
use board_ops::{Host, Limit, QueryError, QueryReport, ReadError, RefsError, Settings};
use board_tree::ResolveError;
use serde_json::{Map, Value, json};

use crate::change::{Found, NOT_FOUND, Referenced, gather_sql, referenced, referenced_in_walk};

pub(crate) const STOPPED: &str = "/repos/gone/tasks/t.md";
/// A path whose repository git cannot read, which every path meets.
pub(crate) const GIT_FAILS: &str = "/repos/failing/tasks/t.md";
const ABSENT: &str = "/tasks/absent.md";

/// A host whose index holds no entries, and whose tree stops [`STOPPED`] at
/// a mount whose repository is gone, fails in git at [`GIT_FAILS`], and
/// finds nothing at any other path.
pub(crate) struct Stopping(Settings);

impl Host for Stopping {
    fn query(&self, _sql: &str, _limit: Limit) -> Result<QueryReport, QueryError> {
        Ok(QueryReport {
            columns: vec![
                "logical".into(),
                "type".into(),
                "code".into(),
                "body".into(),
            ],
            rows: Vec::new(),
            truncated: false,
            over_budget: false,
            memory: None,
        })
    }

    fn refs(
        &self,
        paths: &[LogicalPath],
        _absent: board_ops::Absent,
        _fields: &[String],
    ) -> Result<Vec<Result<board_ops::RefsReport, RefsError>>, RefsError> {
        Ok((paths.iter())
            .map(|path| {
                let source = if path.as_str() == STOPPED {
                    ResolveError::RepoMissing {
                        path: "/repos/gone".parse().unwrap(),
                        repo: "/gone".to_owned(),
                    }
                } else if path.as_str() == GIT_FAILS {
                    ResolveError::Git(board_tree::GitError::NoWorkingTree {
                        repository: "/failing".into(),
                    })
                } else {
                    ResolveError::not_found(path, LogicalPath::root())
                };
                Err(RefsError::Read {
                    source: ReadError::Resolve { source },
                })
            })
            .collect())
    }

    fn get_each(
        &self,
        _paths: &[LogicalPath],
    ) -> Result<Vec<Result<board_ops::GetReport, ReadError>>, ReadError> {
        unreachable!("referenced reads no files")
    }

    fn put(
        &self,
        _lines: &[serde_json::Value],
    ) -> Result<board_ops::PutReport, board_ops::PutError> {
        unreachable!("referenced writes nothing")
    }

    fn call(
        &self,
        _target: &board_plugin::Target,
        _input: &serde_json::Value,
    ) -> Result<board_plugin::CallReport, Box<board_model::Refusal>> {
        unreachable!("referenced calls no plugin")
    }

    fn board(
        &self,
        _elsewhere: &board_ops::Elsewhere,
    ) -> Result<Box<dyn Host + '_>, Box<board_model::Refusal>> {
        unreachable!("referenced opens no other board")
    }

    fn decide(
        &self,
        _op: &str,
        _path: &LogicalPath,
        _shown: Option<&board_ops::Shown>,
    ) -> Result<board_ops::DecideReport, Box<board_model::Refusal>> {
        unreachable!("referenced asks the owner nothing")
    }

    fn sync(
        &self,
        _: bool,
        _: std::time::Duration,
    ) -> Result<board_ops::Synced, board_ops::SyncError> {
        unreachable!("referenced syncs nothing")
    }

    fn mount_update(
        &self,
        _: &LogicalPath,
        _: std::time::Duration,
    ) -> Result<board_ops::MountUpdateReport, board_ops::MountError> {
        unreachable!("referenced updates no mount")
    }

    fn settings(&self) -> &Settings {
        &self.0
    }
}

pub(crate) fn host() -> Stopping {
    Stopping(Settings {
        now: std::time::SystemTime::UNIX_EPOCH,
        day_start: None,
        utc_offset: 0,
        caller: None,
        environment: board_ops::Variables::default(),
        cache_home: None,
    })
}

#[test]
fn a_walk_passes_over_a_reference_the_tree_stopped_with_the_code_that_stopped_it() {
    let refs = [STOPPED.to_owned(), ABSENT.to_owned()];
    let found = referenced_in_walk(&host(), &refs).unwrap();
    assert_eq!(
        found.unreadable,
        vec![
            (
                STOPPED.to_owned(),
                Code::MountRepoMissing.as_str().to_owned()
            ),
            (ABSENT.to_owned(), NOT_FOUND.to_owned()),
        ]
    );
}

#[test]
fn one_changes_reference_the_tree_stopped_refuses_and_one_that_reaches_nothing_is_not_found() {
    let refused = referenced(&host(), &[STOPPED.to_owned()]).unwrap_err();
    assert_eq!(refused.code, "changes::board::refused");
    let found = referenced(&host(), &[ABSENT.to_owned()]).unwrap();
    assert_eq!(
        found.unreadable,
        vec![(ABSENT.to_owned(), NOT_FOUND.to_owned())]
    );
}

/// The gather query as it stood before it joined `bodies` by blob, which
/// built the whole `records` view for each call. The rewritten query must
/// agree with it.
fn old_gather_sql(refs: &[String]) -> String {
    let listed: Vec<String> = refs.iter().map(|each| board_ops::literal(each)).collect();
    format!(
        "SELECT e.logical, e.type, e.code, r.body FROM entries AS e \
         LEFT JOIN records AS r ON r.logical = e.logical AND r.blob = e.blob \
         WHERE e.logical IN ({})",
        listed.join(", ")
    )
}

fn owned(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|each| (*each).to_owned()).collect()
}

/// Every kind of reference the fixture board holds, and one it does not.
fn every_kind() -> Vec<String> {
    owned(&[
        real::RECORD,
        real::PLAIN,
        real::DEGRADED,
        real::EDITED,
        real::DIRECTORY,
        real::MOUNT,
        real::MOUNTED,
        real::MOUNTED_PLAIN,
        real::TWIN,
        real::ABSENT,
    ])
}

fn note(n: u64) -> Map<String, Value> {
    let Value::Object(body) = json!({"$type": "test/note/v1", "n": n}) else {
        unreachable!()
    };
    body
}

fn found(path: &str, kind: &str, body: Map<String, Value>) -> (String, Found) {
    (path.to_owned(), (kind.to_owned(), body))
}

/// What [`every_kind`] reads as, in its order.
fn every_kind_read() -> Referenced {
    Referenced {
        records: vec![
            found(real::RECORD, "test/note/v1", note(1)),
            found(real::PLAIN, "file", Map::new()),
            found(real::EDITED, "test/note/v1", note(2)),
            found(real::DIRECTORY, "directory", Map::new()),
            found(real::MOUNT, "board/mount/v1", Map::new()),
            found(real::MOUNTED, "test/note/v1", note(3)),
            found(real::MOUNTED_PLAIN, "file", Map::new()),
        ],
        unreadable: vec![
            (
                real::DEGRADED.to_owned(),
                "board::record::invalid".to_owned(),
            ),
            (real::TWIN.to_owned(), "board::path::shadowed".to_owned()),
            (real::ABSENT.to_owned(), NOT_FOUND.to_owned()),
        ],
        unreadable_types: [
            (real::DEGRADED.to_owned(), "test/note/v1".to_owned()),
            (real::TWIN.to_owned(), "test/note/v1".to_owned()),
        ]
        .into(),
    }
}

#[test]
fn every_kind_of_reference_reads_as_its_type_and_body_or_the_code_that_leaves_it_out() {
    let host = real::Real::new();
    let read = referenced(&host, &every_kind()).unwrap();
    assert_eq!(format!("{read:#?}"), format!("{:#?}", every_kind_read()));
}

#[test]
fn a_walk_reads_every_kind_of_reference_as_one_change_does() {
    let host = real::Real::new();
    let read = referenced_in_walk(&host, &every_kind()).unwrap();
    assert_eq!(format!("{read:#?}"), format!("{:#?}", every_kind_read()));
}

#[test]
fn a_reference_listed_twice_reads_once_with_its_body() {
    let host = real::Real::new();
    let refs = owned(&[real::MOUNTED, real::RECORD, real::MOUNTED]);
    let read = referenced(&host, &refs).unwrap();
    assert_eq!(
        format!("{:?}", read.records),
        format!(
            "{:?}",
            vec![
                found(real::MOUNTED, "test/note/v1", note(3)),
                found(real::RECORD, "test/note/v1", note(1)),
            ]
        )
    );
    assert_eq!(read.unreadable, Vec::<(String, String)>::new());
}

#[test]
fn the_gather_query_returns_the_rows_the_records_view_join_returned_for_every_readable_kind() {
    let host = real::Real::new();
    // The two entries of a shadowed path are left out with their code, so
    // their bodies are never read; the old join gave the file entry the
    // record's body because they share a blob, and the new one gives it none.
    let refs: Vec<String> = (every_kind().into_iter())
        .filter(|each| each != real::TWIN)
        .collect();
    let rows = host.sorted(&gather_sql(&refs));
    assert_eq!(rows.len(), 7);
    assert_eq!(rows, host.sorted(&old_gather_sql(&refs)));
}

#[test]
fn the_gather_query_names_no_records_view() {
    let sql = gather_sql(&owned(&[real::RECORD]));
    assert!(!sql.contains("records"), "{sql}");
    assert!(sql.contains("JOIN bodies"), "{sql}");
}
