//! A round's items: where a record lives, the item `changes round` builds
//! for it, and the line the owner reads. [`built`] is the one builder, so
//! the item `changes round` asks and the item `Rounds::cover` rebuilds from
//! the current records are the same when nothing changed.

use board_ops::{Host, PluginError};
use serde_json::{Map, Value};

use super::{Bound, Item, digest, root_of};
use crate::board;
use crate::change::referenced;
use crate::gates::kinds::ANSWER_TYPE;
use crate::gates::{DECISION_TYPE, UNDERSTANDING_TYPE};
use crate::gates::{option_of, repeated_option};

/// The most characters of an item's line. The question, the only part a
/// line may cut, is cut to fit; when the parts that are never cut pass this
/// limit, the item is refused.
pub(crate) const LINE: usize = 1_200;
/// The most characters of each part of a line that is never cut, label
/// included: the chosen option, the words, the question's `blocks`, and a
/// decision's `decides`, `refs`, `urls` and text. An item with a longer part
/// is refused, so a line never hides text a gate reads and the owner can
/// read it before the signer times out.
pub(crate) const PART: usize = 600;
/// The fewest characters of the part of a line that may be cut, so the owner
/// still sees what it is about when the uncut parts are long.
const LEAST: usize = 60;
/// The types of the records a round binds when an item's record points at
/// one: the understanding check a data sign-off reads, and the flow draft
/// an adoption reads. Other records an item points at, such as the change,
/// its plan revisions or a task, change routinely and are bound by path
/// only; the plan's revisions are judged by `gates::revision` instead.
const BOUND_TYPES: [&str; 2] = [UNDERSTANDING_TYPE, "changes/flow/v1"];
/// The fields of a bound record that later work adds to without changing
/// what the owner signed off: an understanding check's rechecks.
const UNBOUND_FIELDS: [&str; 1] = ["rechecks"];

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
    /// The answer's question gives two options this `id`, so no single
    /// option is the one it chose.
    RepeatedOption(String),
    /// This part of the line, or the whole line, has `chars` characters,
    /// more than the `most` the owner reads.
    TooLong {
        part: String,
        chars: usize,
        most: usize,
    },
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
    if let Some(id) = asked.as_ref().filter(|_| answer).and_then(repeated_option) {
        return Err(Unbuilt::RepeatedOption(id.to_owned()));
    }
    let line = line_of(&kind, &body, asked.as_ref())?;
    let pointed = pointed_at(&kind, &body, asked.as_ref());
    let held = referenced(holder, &pointed).map_err(failed)?;
    let bound = (pointed.into_iter())
        .filter_map(|path| {
            let (found, record) = held.get(&path)?;
            BOUND_TYPES.contains(&found.as_str()).then(|| {
                let mut signed = record.clone();
                UNBOUND_FIELDS.iter().for_each(|field| {
                    signed.remove(*field);
                });
                Bound {
                    digest: digest(&signed),
                    path,
                }
            })
        })
        .collect();
    Ok(Item {
        board: root.to_owned(),
        path: inner.to_owned(),
        digest: digest(&body),
        question: asked.as_ref().filter(|_| answer).map(digest),
        chosen: (answer.then(|| chosen(&body, asked.as_ref())))
            .flatten()
            .map(str::to_owned),
        line,
        bound,
        kind,
    })
}

/// The paths a gate may read through the record `body` of type `kind`: a
/// decision's `decides`, `refs` and `urls`, and each path the chosen option
/// of an answer's `question` names, such as an understanding check. Only
/// paths of Board's own form count; a URL or a `<change>#<check>` names no
/// record.
fn pointed_at(
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let named: Vec<&str> = if kind == DECISION_TYPE {
        (body.get("decides").and_then(Value::as_str).into_iter())
            .chain(crate::gates::strings(body, "refs"))
            .chain(crate::gates::strings(body, "urls"))
            .collect()
    } else {
        (chosen(body, question)
            .unwrap_or_default()
            .split_whitespace())
        .map(|word| word.trim_matches(|each: char| "`'\"()[],.;:".contains(each)))
        .collect()
    };
    for path in named {
        let plain = path
            .chars()
            .all(|each| each.is_alphanumeric() || "-_./".contains(each));
        if path.len() > 1
            && path.starts_with('/')
            && plain
            && !found.iter().any(|seen| seen == path)
        {
            found.push(path.to_owned());
        }
    }
    found
}

/// The text of the option of `question` whose `id` is `answer`'s `choice`,
/// when the question gives that id to one option only.
pub(crate) fn chosen<'a>(
    answer: &Map<String, Value>,
    question: Option<&'a Map<String, Value>>,
) -> Option<&'a str> {
    let choice = answer.get("choice").and_then(Value::as_str)?;
    option_of(question?, choice).and_then(|option| option.get("text")?.as_str())
}

/// The one line the owner reads for a record. An answer's line gives the
/// id and text of the option it chose, its words and its question's
/// `blocks` in full, then its question, cut to fit. A decision's line gives
/// what it `decides`, its `refs`, its `urls` and its text, all in full.
/// Those are what the owner checks read, so the owner always sees them, and
/// a record with one too long to show is refused ([`PART`], [`LINE`]).
pub(crate) fn line_of(
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> Result<String, Unbuilt> {
    let field = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
    let listed = |key: &str| {
        crate::gates::strings(body, key)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (kept, cut) = if kind == DECISION_TYPE {
        let kept = vec![
            labelled("decides", field("decides")),
            labelled("refs", &listed("refs")),
            labelled("urls", &listed("urls")),
            labelled("decision", field("decision")),
        ];
        (kept, String::new())
    } else {
        let choice = field("choice");
        let chose = format!("chose [{choice}]");
        let choice = chosen(body, question)
            .map_or_else(|| labelled("chose", choice), |text| labelled(&chose, text));
        let asked = |key: &str| question.and_then(|question| question.get(key)?.as_str());
        let kept = vec![
            choice,
            labelled("words", field("words")),
            labelled("blocks", asked("blocks").unwrap_or_default()),
        ];
        let text = asked("question").unwrap_or(field("question"));
        (kept, labelled("asked", text))
    };
    let kept: Vec<String> = kept.into_iter().filter(|each| !each.is_empty()).collect();
    for each in &kept {
        let chars = each.chars().count();
        if chars > PART {
            let part = each
                .split_once(':')
                .map_or(each.as_str(), |(label, _)| label);
            return Err(Unbuilt::TooLong {
                part: part.to_owned(),
                chars,
                most: PART,
            });
        }
    }
    let used: usize = kept.iter().map(|each| each.chars().count() + 3).sum();
    if used > LINE {
        return Err(Unbuilt::TooLong {
            part: "line".to_owned(),
            chars: used,
            most: LINE,
        });
    }
    let room = LINE.saturating_sub(used).max(LEAST);
    let cut = if cut.chars().count() > room {
        cut.chars().take(room - 1).collect::<String>() + "…"
    } else {
        cut
    };
    Ok((kept.into_iter().chain([cut]))
        .filter(|each| !each.is_empty())
        .collect::<Vec<_>>()
        .join(" / "))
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
