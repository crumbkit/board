//! A round's items: where a record lives, the item `changes round` builds
//! for it, and the line the owner reads. [`built`] is the one builder, so
//! the item `changes round` asks and the item `Rounds::cover` rebuilds from
//! the current records are the same when nothing changed.

use board_ops::{Host, PluginError};
use serde_json::{Map, Value};

use super::bound::bound_of;
use super::{Item, READ, digest, root_of};
use crate::board;
use crate::change::referenced;
use crate::gates::DECISION_TYPE;
use crate::gates::kinds::ANSWER_TYPE;
use crate::gates::{option_of, repeated_option};

/// The most characters of an item's line, which is the most a whole round
/// shows ([`READ`]). The question, the only part a line may cut, is cut to
/// fit; when the parts that are never cut pass this limit, the item is
/// refused.
pub(crate) const LINE: usize = READ;
/// The most characters of the question a line shows, label included, so a
/// round of several answers still fits [`READ`]: the owner checks read the
/// chosen option and `blocks`, which are never cut, and the question only
/// says what was asked.
pub(crate) const ASKED: usize = 160;
/// The most characters of each part of a line that is never cut, label
/// included: the chosen option, the words, the question's `blocks`, and a
/// decision's `decides`, `refs`, `urls` and text. An item with a longer part
/// is refused, so a line never hides text a gate reads and the owner can
/// read it before the signer times out.
pub(crate) const PART: usize = 600;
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
    /// This part of the line holds a character that shows nothing or
    /// reorders the text around it, written `U+XXXX`, so the owner may read
    /// other text than a gate does.
    Hidden { part: String, character: String },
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
    let bound = bound_of(holder, &kind, &body, asked.as_ref()).map_err(failed)?;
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
/// a record with one too long to show is refused ([`PART`], [`LINE`]). Each
/// line then says who wrote the record, as its `by` and `written_by` label
/// it, which no gate reads but which helps the owner spot a record he did
/// not give. A record whose shown text holds a hidden character is refused
/// ([`hidden`]).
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
            labelled("by", &writer(body)),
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
            labelled("by", &writer(body)),
        ];
        let text = asked("question").unwrap_or(field("question"));
        (kept, labelled("asked", text))
    };
    let kept: Vec<String> = kept.into_iter().filter(|each| !each.is_empty()).collect();
    for each in kept.iter().chain([&cut]) {
        if let Some(found) = each.chars().find(|each| hidden(*each)) {
            return Err(Unbuilt::Hidden {
                part: label_of(each).to_owned(),
                character: format!("U+{:04X}", u32::from(found)),
            });
        }
    }
    for each in &kept {
        let chars = each.chars().count();
        if chars > PART {
            return Err(Unbuilt::TooLong {
                part: label_of(each).to_owned(),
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
    let room = LINE.saturating_sub(used).clamp(LEAST, ASKED);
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

/// The label of a part of a line, the text before its first `:`.
fn label_of(part: &str) -> &str {
    part.split_once(':').map_or(part, |(label, _)| label)
}

/// Who wrote `body`, as its `by` and `written_by` label it: each part of
/// `by` as `<part> <value>`, then `written_by <value>`; empty when it names
/// neither.
fn writer(body: &Map<String, Value>) -> String {
    let mut said: Vec<String> = (body.get("by").and_then(Value::as_object).into_iter())
        .flatten()
        .filter_map(|(part, value)| Some(format!("{part} {}", value.as_str()?)))
        .collect();
    if let Some(written) = body.get("written_by").and_then(Value::as_str) {
        said.push(format!("written_by {written}"));
    }
    said.join(", ")
}

/// Whether `each` shows nothing or changes how the text around it reads:
/// a control character that is not whitespace (whitespace is made one
/// space before this check), or a Unicode format character such as a
/// bidirectional override, an isolate, a mark, a zero-width space or
/// joiner, a word joiner, a soft hyphen, a byte-order mark or a tag.
///
/// This lists the format (Cf) characters of Unicode 16 by range rather
/// than reading the general category from a crate, so a format character
/// a later Unicode version adds is not refused until it is listed here;
/// a crate such as `unicode-properties` replaces the list once Board takes
/// that dependency.
pub(crate) fn hidden(each: char) -> bool {
    (each.is_control() && !each.is_whitespace())
        || matches!(
            u32::from(each),
            0xAD | 0x600..=0x605
                | 0x61C
                | 0x6DD
                | 0x70F
                | 0x890..=0x891
                | 0x8E2
                | 0x180E
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x2064
                | 0x2066..=0x206F
                | 0xFEFF
                | 0xFFF9..=0xFFFB
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0001
                | 0xE0020..=0xE007F
        )
}
