//! Listing the foreign refs a board and its mounts hold, marking them
//! seen, and marking the references that reach one.

use std::fmt::Write as _;

use board_model::{
    Code, FOREIGN_TYPE, Fields, ForeignRecord, LogicalPath, Object, ObjectId, Refusal, parse_json,
};
use board_types::BatchLine;
use serde_json::Value;

use super::{Foreign, ForeignError, Reading, TargetState};
use crate::literal;
use crate::query::{INNER_QUERY_TIME, retried};
use crate::refs::Outgoing;

/// One foreign ref, and its target's state now.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    /// Where the board names the foreign ref.
    pub path: LogicalPath,
    pub record: ForeignRecord,
    pub reading: Reading,
}

/// What `foreign seen` wrote and refused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Each foreign ref given the target's blob now.
    pub written: Vec<LogicalPath>,
    /// Each foreign ref whose target holds the blob it keeps already.
    pub unchanged: Vec<LogicalPath>,
    /// Each path refused, with why: not a foreign ref, or a target missing
    /// or unreachable.
    pub refused: Vec<(LogicalPath, Refusal)>,
    /// The commit that wrote them, when one did.
    pub commit: Option<ObjectId>,
}

impl Foreign<'_> {
    /// Each foreign ref the board and its mounts hold, under `folder` when
    /// given, in path order, with its target's state now; with `changed`,
    /// only those whose target changed.
    pub fn list(
        &mut self,
        folder: Option<&LogicalPath>,
        changed: bool,
    ) -> Result<Vec<Listed>, ForeignError> {
        let mut sql = format!(
            "SELECT logical, body FROM records WHERE type = {} AND logical IS NOT NULL",
            literal(FOREIGN_TYPE)
        );
        if let Some(folder) = folder {
            let glob = format!("{}/*", folder.as_str().trim_end_matches('/'));
            let _ = write!(sql, " AND logical GLOB {}", literal(&glob));
        }
        sql.push_str(" ORDER BY logical");
        let report = retried(|| {
            let (view, memory) = self.board.decided(self.cache)?;
            (self.board).run_within(&view, memory, &sql, usize::MAX, None, INNER_QUERY_TIME)
        })
        .map_err(ForeignError::Query)?;
        let mut listed = Vec::new();
        for row in &report.rows {
            let path = row
                .first()
                .and_then(Value::as_str)
                .and_then(|text| text.parse().ok());
            let body = row.get(1).and_then(Value::as_str);
            let value = body.and_then(|text| parse_json(text.as_bytes()).ok());
            let record = value.and_then(|value| ForeignRecord::from_value(&value).ok());
            let (Some(path), Some(record)) = (path, record) else {
                continue;
            };
            let reading = self.read(&record);
            if !changed || reading.state == TargetState::Changed {
                listed.push(Listed {
                    path,
                    record,
                    reading,
                });
            }
        }
        Ok(listed)
    }

    /// Records, at `seen`, a time in UTC, the blob each foreign ref at
    /// `paths` finds at its target now, in one commit that expects each
    /// ref as it was read. A path that is no foreign ref, or whose target
    /// is missing or unreachable, is refused and the others are written.
    ///
    /// # Panics
    ///
    /// Never: each batch line holds strings and a JSON value, which always
    /// serialize.
    pub fn seen(&mut self, paths: &[LogicalPath], seen: &str) -> Result<Seen, ForeignError> {
        let mut report = Seen::default();
        let mut lines = Vec::new();
        for path in paths {
            let (record, held) = match self.held(path) {
                Ok(found) => found,
                Err(error) => {
                    report.refused.push((path.clone(), error.refusal()));
                    continue;
                }
            };
            let reading = self.read(&record);
            match (reading.state, reading.now) {
                (TargetState::Same, _) => report.unchanged.push(path.clone()),
                (TargetState::Changed, Some(now)) => {
                    let renewed = ForeignRecord::new(record.target().clone(), now, seen.to_owned());
                    lines.push(BatchLine::Record {
                        path: path.to_string(),
                        expect: Some(held.to_string()),
                        record: renewed.to_value(),
                    });
                    report.written.push(path.clone());
                }
                (state, _) => {
                    let code = reading.why.unwrap_or(Code::ForeignNotFound);
                    let message = format!(
                        "the target of {path}, {}, is {}, so there is no blob to record",
                        record.target(),
                        state.as_str()
                    );
                    let refusal = Refusal::new(code, message, &Fields::default()).with_hint(
                        format!("fix the target, or add a foreign ref to where it is now with `board foreign add`; `board get {path}` shows the ref"),
                    );
                    report.refused.push((path.clone(), refusal));
                }
            }
        }
        if !lines.is_empty() {
            let mut batch = String::new();
            for line in &lines {
                batch.push_str(
                    &serde_json::to_string(line)
                        .expect("a batch line serializes: it holds strings and a JSON value"),
                );
                batch.push('\n');
            }
            let put = (self.board.put_batch(&mut batch.as_bytes())).map_err(ForeignError::Put)?;
            report.commit = put.commit;
        }
        Ok(report)
    }

    /// The foreign ref at `path`, and the blob of its file.
    fn held(&self, path: &LogicalPath) -> Result<(ForeignRecord, ObjectId), ForeignError> {
        let report = self.board.get(path).map_err(ForeignError::Read)?;
        let not_foreign = || ForeignError::NotForeign { path: path.clone() };
        let Object::Blob(blob) = report.location.object else {
            return Err(not_foreign());
        };
        let value = report.record.map_err(|_| not_foreign())?;
        let record = ForeignRecord::from_value(&value).map_err(|_| not_foreign())?;
        Ok((record, blob))
    }

    /// Gives each reference in `from` that reaches a foreign ref the
    /// reading of its target.
    pub fn mark(&mut self, from: &mut [Outgoing]) {
        for outgoing in from {
            if let Some(location) = &outgoing.location {
                outgoing.foreign = self.at_location(&location.clone());
            }
        }
    }
}
