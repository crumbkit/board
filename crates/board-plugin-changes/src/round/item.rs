//! A round's items: where a record lives, the item `changes round` builds
//! for it, and the line the owner reads. [`built`] is the one builder, so
//! the item `changes round` asks and the item `Rounds::cover` rebuilds from
//! the current records are the same when nothing changed.

use board_ops::{Host, PluginError};
use serde_json::{Map, Value};

use super::{Item, digest, root_of};
use crate::board;
use crate::change::referenced;
use crate::gates::DECISION_TYPE;
use crate::gates::kinds::ANSWER_TYPE;

/// The most characters of an item's line, counted before the parts that are
/// never cut.
const LINE: usize = 240;
/// The fewest characters of the part of a line that may be cut, so the owner
/// still sees what it is about when the uncut parts are long.
const LEAST: usize = 60;

/// Where a record lives: the root of the board that holds it, as
/// [`root_of`] names it, its path there, and whether that board is the one
/// the caller reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) root: String,
    pub(crate) inner: String,
    pub(crate) own: bool,
}

/// Where each of `paths` lives, read through `host`, whose own root is
/// `own_root`; none for a path that holds nothing. A path that crosses no
/// mount names a record of `host` itself.
pub(crate) fn located(
    host: &dyn Host,
    own_root: &str,
    paths: &[String],
) -> Result<Vec<Option<Place>>, PluginError> {
    let found = board::refs(host, paths)?;
    Ok((paths.iter().zip(found))
        .map(|(path, report)| {
            let location = report?.location;
            if location.pointers.is_empty() {
                return Some(Place {
                    root: own_root.to_owned(),
                    inner: path.clone(),
                    own: true,
                });
            }
            let file = &location.path;
            let logical = file.strip_suffix(".json").unwrap_or(file);
            Some(Place {
                root: root_of(&location.board.repository),
                inner: format!("/{logical}"),
                own: false,
            })
        })
        .collect())
}

/// Why [`built`] could not build an item.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unbuilt {
    /// Nothing readable is there; the code or reason.
    Unread(String),
    /// The record there is of this other type.
    NotOwner(String),
}

/// The item for the record at `inner` in `holder`, the board whose root is
/// `root`: its type, the digest of its content and, for an answer, the
/// digest of the question it names and the text of the option it chose, both
/// as `holder` reads them, and the line the owner reads.
pub(crate) fn built(holder: &dyn Host, root: &str, inner: &str) -> Result<Item, Unbuilt> {
    let failed = |error: PluginError| Unbuilt::Unread(error.code);
    let found = referenced(holder, &[inner.to_owned()]).map_err(failed)?;
    let Some((kind, body)) = found.get(inner).cloned() else {
        let code = found.unreadable.first();
        return Err(Unbuilt::Unread(
            code.map_or_else(|| "not found".to_owned(), |(_, code)| code.clone()),
        ));
    };
    if kind != ANSWER_TYPE && kind != DECISION_TYPE {
        return Err(Unbuilt::NotOwner(kind));
    }
    let asked = match body.get("question").and_then(Value::as_str) {
        Some(question) if kind == ANSWER_TYPE => {
            let read = referenced(holder, &[question.to_owned()]).map_err(failed)?;
            read.get(question).map(|(_, body)| body.clone())
        }
        _ => None,
    };
    let answer = kind == ANSWER_TYPE;
    Ok(Item {
        board: root.to_owned(),
        path: inner.to_owned(),
        digest: digest(&body),
        question: asked.as_ref().filter(|_| answer).map(digest),
        chosen: (answer.then(|| chosen(&body, asked.as_ref())))
            .flatten()
            .map(str::to_owned),
        line: line_of(&kind, &body, asked.as_ref()),
        kind,
    })
}

/// The text of the option of `question` whose `id` is `answer`'s `choice`.
pub(crate) fn chosen<'a>(
    answer: &Map<String, Value>,
    question: Option<&'a Map<String, Value>>,
) -> Option<&'a str> {
    let choice = answer.get("choice").and_then(Value::as_str)?;
    (question.into_iter())
        .flat_map(|question| crate::gates::objects(question, "options"))
        .find(|option| option.get("id").and_then(Value::as_str) == Some(choice))
        .and_then(|option| option.get("text")?.as_str())
}

/// The one line the owner reads for a record. An answer's line gives the
/// text of the option it chose and its words in full, then its question,
/// cut to fit. A decision's line gives what it `decides` and its `refs` in
/// full, then its text, cut to fit. Those are what the owner checks read, so
/// the owner always sees them.
pub(crate) fn line_of(
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> String {
    let field = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
    let (kept, cut) = if kind == DECISION_TYPE {
        let refs: Vec<&str> = (body.get("refs").and_then(Value::as_array))
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let kept = vec![
            labelled("decides", field("decides")),
            labelled("refs", &refs.join(", ")),
        ];
        (kept, labelled("decision", field("decision")))
    } else {
        let choice = chosen(body, question).map_or_else(
            || labelled("chose", field("choice")),
            |text| labelled("chose", text),
        );
        let asked = question.and_then(|question| question.get("question")?.as_str());
        let kept = vec![choice, labelled("words", field("words"))];
        (kept, labelled("asked", asked.unwrap_or(field("question"))))
    };
    let kept: Vec<String> = kept.into_iter().filter(|each| !each.is_empty()).collect();
    let used: usize = kept.iter().map(|each| each.chars().count() + 3).sum();
    let room = LINE.saturating_sub(used).max(LEAST);
    let cut = if cut.chars().count() > room {
        cut.chars().take(room - 1).collect::<String>() + "…"
    } else {
        cut
    };
    (kept.into_iter().chain([cut]))
        .filter(|each| !each.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// `text` with runs of whitespace made one space, after `label: `; empty
/// when `text` is.
fn labelled(label: &str, text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        String::new()
    } else {
        format!("{label}: {text}")
    }
}
