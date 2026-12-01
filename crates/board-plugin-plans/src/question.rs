//! What `answer` and `withdraw` share: reading one question and the answers
//! that name it, and refusing with a code of the calling capability.

use board_model::parse_json;
use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::Record;
use serde_json::{Map, Value, json};

use crate::records::{ANSWER_TYPES, QUESTION_TYPES, QuestionRecord};

/// SQL for the question `q`'s path in its own board, the path a reference
/// from that board names it by.
macro_rules! own_path {
    () => {
        "'/' || CASE WHEN q.path LIKE '%.json' THEN substr(q.path, 1, length(q.path) - 5) ELSE q.path END"
    };
}

pub(crate) const OWN_PATH: &str = own_path!();

/// SQL that is true when the answer `a` names the question `q`. A reference
/// in a mounted board is read from that board's root, so an answer names a
/// question by its path in the board both are in. An answer in the root
/// board, or in the question's own board, also names it by its logical path.
pub(crate) const NAMES: &str = concat!(
    "(((a.source = 'worktree' OR a.source = q.source) AND json_extract(a.body, '$.question') = q.logical) \
     OR (a.source = q.source AND json_extract(a.body, '$.question') = ",
    own_path!(),
    "))"
);

/// True when an answer in `named` (a source and the question it names, read
/// once from each answer) names the question `q`: `NAMES`, with each way an
/// answer names a question as its own lookup. Each lookup is equalities on
/// both columns of `named`, so `SQLite` answers it from an index of `named`
/// and never scans it for a question.
pub(crate) const NAMED: &str = concat!(
    "(EXISTS (SELECT 1 FROM named n WHERE n.source = 'worktree' AND n.target = q.logical) \
     OR EXISTS (SELECT 1 FROM named n WHERE n.source = q.source AND n.target = q.logical) \
     OR EXISTS (SELECT 1 FROM named n WHERE n.source = q.source AND n.target = ",
    own_path!(),
    "))"
);

/// The question at `path`, with its path in its own board and the logical
/// path and type of the record its `blocks` names, and every answer that
/// names it, at any id, with its body. `blocks` is read from the root of the
/// question's own board, as `plans.open` reads it.
pub(crate) fn question_sql(path: &str) -> String {
    let path = literal(path);
    format!(
        "SELECT 'question' AS kind, q.logical, q.type, q.blob, q.body, {OWN_PATH}, w.logical, w.type \
         FROM records q LEFT JOIN records w \
         ON w.logical = substr(q.logical, 1, length(q.logical) - length({OWN_PATH})) \
         || json_extract(q.body, '$.blocks') \
         WHERE q.logical = {path} \
         UNION ALL SELECT 'answer', a.logical, a.type, a.blob, a.body, NULL, NULL, NULL \
         FROM records a, records q \
         WHERE q.logical = {path} AND a.type IN ('{}', '{}') AND {NAMES}",
        ANSWER_TYPES[0], ANSWER_TYPES[1]
    )
}

/// A question as `call` read it: its blob, its fields and the answers that
/// name it.
pub(crate) struct Asked {
    pub(crate) blob: String,
    /// The question's path in its own board, which an answer written there
    /// names it by; its logical path in the root board.
    pub(crate) own: String,
    pub(crate) fields: Map<String, Value>,
    /// Each answer that names the question.
    pub(crate) answers: Vec<Named>,
    /// The logical path and type of the record the question's `blocks`
    /// names, when the board holds one there.
    pub(crate) work: Option<(String, String)>,
}

/// An answer that names a question, as the question's read found it.
pub(crate) struct Named {
    /// The answer's logical path.
    pub(crate) path: String,
    /// The answer's blob; none when the query gave none, so no put can
    /// expect it.
    pub(crate) blob: Option<String>,
    /// The answer's fields; none when its body does not read as an object.
    pub(crate) fields: Option<Map<String, Value>>,
}

/// `/…/questions/<id>` with `answers` in place of `questions`; `None` when
/// `path` is not a question's path.
pub(crate) fn answer_path(path: &str) -> Option<String> {
    let segments: Vec<&str> = path.strip_prefix('/')?.split('/').collect();
    let [parents @ .., "questions", id] = &segments[..] else {
        return None;
    };
    if parents.is_empty() || segments.iter().any(|segment| segment.is_empty()) {
        return None;
    }
    Some(format!("/{}/answers/{id}", parents.join("/")))
}

/// The question at `path` and the answers that name it, refused with
/// `plans::<call>::no_question` when nothing there reads as a question.
pub(crate) fn read(host: &dyn Host, call: &str, path: &str) -> Result<Asked, PluginError> {
    let report = (host.query(&question_sql(path), Limit::ALL))
        .map_err(|error| PluginError::board_refused("plans", "query", &error.refusal()))?;
    let rows = &report.rows;
    let no_question =
        |message: String, hint: &str| refused(call, "no_question", path, message, hint);
    let row = rows
        .iter()
        .find(|row| row.first().and_then(Value::as_str) == Some("question"));
    let Some([_, _, kind, Value::String(blob), body, own @ ..]) = row.map(Vec::as_slice) else {
        return Err(no_question(
            format!("nothing at {path} is a question"),
            "list the open questions with `board plans open`",
        ));
    };
    if !kind
        .as_str()
        .is_some_and(|kind| QUESTION_TYPES.contains(&kind))
    {
        return Err(no_question(
            format!(
                "{path} is a {}, not a {}",
                kind.as_str().unwrap_or("file without a type"),
                QuestionRecord::TYPE
            ),
            "list the open questions with `board plans open`",
        ));
    }
    let record = (body.as_str()).and_then(|body| parse_json(body.as_bytes()).ok());
    let Some(Value::Object(fields)) = record else {
        return Err(no_question(
            format!("{path} does not read as a {}", QuestionRecord::TYPE),
            "run `board check` on the path and fix the question",
        ));
    };
    let answers = (rows.iter())
        .filter(|row| row.first().and_then(Value::as_str) == Some("answer"))
        .filter_map(|row| {
            let path = row.get(1).and_then(Value::as_str)?.to_owned();
            let blob = row.get(3).and_then(Value::as_str).map(str::to_owned);
            let body = row.get(4).and_then(Value::as_str);
            let fields = match body.and_then(|body| parse_json(body.as_bytes()).ok()) {
                Some(Value::Object(fields)) => Some(fields),
                _ => None,
            };
            Some(Named { path, blob, fields })
        })
        .collect();
    let text = |at: usize| own.get(at).and_then(Value::as_str);
    let work = text(1).zip(text(2));
    Ok(Asked {
        blob: blob.clone(),
        own: text(0).unwrap_or(path).to_owned(),
        fields,
        answers,
        work: work.map(|(path, kind)| (path.to_owned(), kind.to_owned())),
    })
}

impl Asked {
    /// The one answer that names the question, by its path, when its choice
    /// and words are exactly `choice` and `words`: `none` matches an answer
    /// that chose no option. `None` when there is no answer, more than one,
    /// or one that differs.
    pub(crate) fn same_answer(
        &self,
        choice: &str,
        words: &str,
    ) -> Option<(&str, &Map<String, Value>)> {
        let [
            Named {
                path,
                fields: Some(fields),
                ..
            },
        ] = self.answers.as_slice()
        else {
            return None;
        };
        let stored_choice = fields
            .get("choice")
            .and_then(Value::as_str)
            .unwrap_or("none");
        let stored_words = fields.get("words").and_then(Value::as_str);
        (stored_choice == choice && stored_words == Some(words)).then_some((path.as_str(), fields))
    }

    /// The answer stored at `answer_path`, with its blob, when it is the only
    /// answer that names the question, reads as an object and has a blob the
    /// put can expect: the current answer, which a new answer replaces.
    pub(crate) fn current(&self, answer_path: &str) -> Option<(&str, &Map<String, Value>)> {
        let [
            Named {
                path,
                blob: Some(blob),
                fields: Some(fields),
            },
        ] = self.answers.as_slice()
        else {
            return None;
        };
        (path == answer_path).then_some((blob.as_str(), fields))
    }

    /// Refuses with `plans::<call>::already_answered` when an answer names
    /// the question, and with `plans::<call>::not_open` when its status is
    /// not `open`.
    pub(crate) fn still_open(&self, call: &str, path: &str) -> Result<(), PluginError> {
        if !self.answers.is_empty() {
            return Err(refused(
                call,
                "already_answered",
                path,
                format!(
                    "{path} already has an answer at {}, so nothing was recorded",
                    (self.answers.iter())
                        .map(|answer| answer.path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "read that answer with `board get`; plans.answer replaces only the answer at the question's own id under answers/",
            ));
        }
        self.status_open(call, path)
    }

    /// Refuses with `plans::<call>::not_open` when the question's status is
    /// not `open`.
    pub(crate) fn status_open(&self, call: &str, path: &str) -> Result<(), PluginError> {
        let status = self.fields.get("status").cloned().unwrap_or(Value::Null);
        if status != "open" {
            let status = status
                .as_str()
                .map_or_else(|| status.to_string(), str::to_owned);
            return Err(refused(
                call,
                "not_open",
                path,
                format!("{path} is {status}, not open, so nothing was recorded"),
                "act on a question that `board plans open` lists",
            ));
        }
        Ok(())
    }
}

/// Refuses a `path` that is not `.../questions/<id>` with
/// `plans::<call>::not_a_question_path`, and gives its answer's path.
pub(crate) fn answer_path_of(call: &str, path: &str) -> Result<String, PluginError> {
    answer_path(path).ok_or_else(|| {
        refused(
            call,
            "not_a_question_path",
            path,
            format!("{path} is not a question's path, which ends in /questions/<id>"),
            "give the path plans.open lists for the question",
        )
    })
}

/// `plans::<call>::<reason>`, naming the question's path.
pub(crate) fn refused(
    call: &str,
    reason: &str,
    path: &str,
    message: String,
    hint: &str,
) -> PluginError {
    let mut fields = Map::new();
    fields.insert("path".to_owned(), json!(path));
    PluginError {
        code: format!("plans::{call}::{reason}"),
        message,
        fields,
        hint: Some(hint.to_owned()),
    }
}
