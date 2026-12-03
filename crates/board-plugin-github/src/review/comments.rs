//! The line comments `--comments` gives as JSON text, read and checked
//! before Board judges the rest of the input, so a comment that does not
//! read is Board's `board::plugin::bad_input`.

use board_ops::Reshaped;
use board_plugin::shape::repo_file;
use serde_json::Value;

use crate::records::LineComment;

/// The comments `text` holds: a JSON array of objects with `path`, `line`,
/// an optional `start_line` before `line`, an optional `side` and a
/// `body`, or why it does not read as one.
pub(crate) fn parse(text: &str) -> Result<Vec<LineComment>, String> {
    let comments: Vec<LineComment> = serde_json::from_str(text).map_err(|error| {
        format!(
            "--comments is not a JSON array of line comments, each \
             {{\"path\", \"line\", \"start_line\"?, \"side\"?, \"body\"}}: {error}"
        )
    })?;
    for (index, comment) in comments.iter().enumerate() {
        let LineComment {
            path,
            start_line,
            line,
            body,
            ..
        } = comment;
        let why = if !repo_file(path) {
            Some(format!(
                "path {path:?} is not a file from the repository's root: a segment is empty, \
                 `.` or `..`"
            ))
        } else if *line == 0 {
            Some("line is 0; lines count from 1".to_owned())
        } else if start_line.is_some_and(|start| start == 0 || start >= *line) {
            Some("start_line must be at least 1 and before line".to_owned())
        } else if body.is_empty() {
            Some("body is empty".to_owned())
        } else {
            None
        };
        if let Some(why) = why {
            return Err(format!("--comments item {index}: {why}"));
        }
    }
    Ok(comments)
}

/// `input` as given, once its `comments` text reads as line comments.
pub(crate) fn reshape(input: Value) -> Result<Reshaped, String> {
    if let Some(text) = input.get("comments").and_then(Value::as_str) {
        parse(text)?;
    }
    Ok(Reshaped::given(input))
}
