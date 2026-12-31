//! The batch line `board.put` queues for each of its forms
//! (docs/plugins/starlark/builtins.md, board): a JSON record, a whole
//! Markdown file, or a record as a Markdown file's frontmatter with text
//! after it. Each is checked against the plugin's reach before it queues.

use board_model::{frontmatter, render_frontmatter};
use serde_json::{Map, Value as Json, json};
use starlark::values::none::NoneOr;
use starlark::values::{Heap, Value};

use crate::board::{json_of, misused};
use crate::serve::{Bridge, Ended, Refusal};

/// The batch line that writes `record`, `text` or both at `path`, or the
/// run's end when the call is misused, the frontmatter does not parse, or
/// the reach check refuses the write.
pub(crate) fn line<'v>(
    bridge: &Bridge<'_>,
    heap: Heap<'v>,
    path: &str,
    record: NoneOr<Value<'v>>,
    text: NoneOr<&str>,
) -> starlark::Result<Json> {
    let (record, text) = (record.into_option(), text.into_option());
    let markdown = std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "md");
    if text.is_some() && !markdown {
        return Err(misused(format!(
            "board.put writes text only at a path ending .md, and {path} does not"
        )));
    }
    let record = match record {
        Some(record) => Some(typed(json_of(record, heap, "the record to put")?)?),
        None => None,
    };
    match (record, text) {
        (None, None) => Err(misused(
            "board.put takes a record, a Markdown text, or both".to_owned(),
        )),
        (Some((record, record_type)), None) => {
            (bridge.setup.reach.write(path, &record_type)).map_err(|error| bridge.reach(&error))?;
            Ok(json!({"path": path, "record": Json::Object(record)}))
        }
        (Some((record, record_type)), Some(prose)) => {
            (bridge.setup.reach.write(path, &record_type)).map_err(|error| bridge.reach(&error))?;
            Ok(json!({"path": path, "text": render_frontmatter(&record, prose)}))
        }
        (None, Some(text)) => {
            let claimed = frontmatter(text.as_bytes()).map_err(|error| {
                bridge.end(Ended::Refused(Refusal {
                    code: error.code().as_str().to_owned(),
                    message: format!("the text to put at {path} has {error}"),
                    hint: Some("fix the frontmatter between the --- lines".to_owned()),
                    ..Refusal::default()
                }))
            })?;
            let reach = match claimed.as_ref().map(|value| value.get("$type")) {
                None => bridge.setup.reach.write_untyped(path),
                Some(Some(Json::String(record_type))) => {
                    bridge.setup.reach.write(path, record_type)
                }
                Some(_) => {
                    return Err(misused(format!(
                        "the text to put at {path} claims a $type that is not a string"
                    )));
                }
            };
            reach.map_err(|error| bridge.reach(&error))?;
            Ok(json!({"path": path, "text": text}))
        }
    }
}

/// `record`'s members with the `$type` string it holds, or the run's
/// failure when it is no dict holding one.
fn typed(record: Json) -> starlark::Result<(Map<String, Json>, String)> {
    let record_type = record
        .get("$type")
        .and_then(Json::as_str)
        .map(str::to_owned);
    match (record, record_type) {
        (Json::Object(members), Some(record_type)) => Ok((members, record_type)),
        _ => Err(misused(
            "board.put takes a record dict with a \"$type\" string".to_owned(),
        )),
    }
}
