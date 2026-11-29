//! What a refusal, a warning or a pending effect shows in place of text
//! that could hold a credential: `*` for each word, key or path segment
//! the prefilter passes (docs/architecture/writes/credentials/scan.md, What
//! a refusal shows). Board shows text the prefilter passes as `*`, with no
//! gitleaks run, since the prefilter passes everything the scan would
//! flag, so a refusal raised before the scan never echoes a credential.

use std::borrow::Cow;

use board_model::{Fields, Lined, LogicalPath, Refusal};
use serde_json::Value;

use super::prefilter::{RUN, could_hold};

/// What a pointer, a path or a message shows in place of text that could
/// hold a secret.
pub(crate) const REDACTED: &str = "*";

/// A pointer segment as a refusal or an effect shows it: `*` when the key
/// is on a line gitleaks reported, whatever its length, or is long or
/// passes the prefilter, since a credential can be a key.
pub(crate) fn shown_segment(key: &str, spanned: bool) -> String {
    if spanned || key.len() >= RUN || could_hold(key) {
        REDACTED.to_owned()
    } else {
        key.replace('~', "~0").replace('/', "~1")
    }
}

/// The JSON pointer of the value on each line of `value`'s canonical JSON,
/// in order, with each key that could hold a secret shown as `*`, and
/// each key on a line `spanned` names, from 1: `canonical_json` writes
/// each scalar and empty container on its own line, after its key, and a
/// container's brackets on lines of their own.
pub(crate) fn line_pointers(value: &Value, spanned: &dyn Fn(u64) -> bool) -> Vec<String> {
    fn walk(value: &Value, pointer: &str, spanned: &dyn Fn(u64) -> bool, out: &mut Vec<String>) {
        match value {
            Value::Object(members) if !members.is_empty() => {
                out.push(pointer.to_owned());
                for (key, member) in members {
                    // The key is on the first line its member takes.
                    let line = u64::try_from(out.len()).unwrap_or(u64::MAX) + 1;
                    let segment = shown_segment(key, spanned(line));
                    walk(member, &format!("{pointer}/{segment}"), spanned, out);
                }
                out.push(pointer.to_owned());
            }
            Value::Array(items) if !items.is_empty() => {
                out.push(pointer.to_owned());
                for (at, item) in items.iter().enumerate() {
                    walk(item, &format!("{pointer}/{at}"), spanned, out);
                }
                out.push(pointer.to_owned());
            }
            _ => out.push(pointer.to_owned()),
        }
    }
    let mut out = Vec::new();
    walk(value, "", spanned, &mut out);
    out
}

/// `path` as a credential refusal shows it, with `*` for each segment the
/// prefilter passes, since a plugin can derive a path from what it
/// writes, as `tasks add` makes a path from a title.
pub(crate) fn shown_path(path: &LogicalPath) -> LogicalPath {
    if !path.segments().any(could_hold) {
        return path.clone();
    }
    let shown: Vec<&str> = (path.segments())
        .map(|segment| {
            if could_hold(segment) {
                REDACTED
            } else {
                segment
            }
        })
        .collect();
    format!("/{}", shown.join("/"))
        .parse()
        .unwrap_or_else(|_| LogicalPath::root())
}

/// `pointer`, or any `/`-separated word, with each segment the prefilter
/// passes shown as `*`, or `*` alone when what is left still passes, as a
/// URL with a password does.
pub(crate) fn shown_pointer(pointer: &str) -> String {
    if !could_hold(pointer) {
        return pointer.to_owned();
    }
    let shown: Vec<&str> = (pointer.split('/'))
        .map(|segment| {
            if could_hold(segment) {
                REDACTED
            } else {
                segment
            }
        })
        .collect();
    let shown = shown.join("/");
    if could_hold(&shown) {
        REDACTED.to_owned()
    } else {
        shown
    }
}

/// Whether `c` ends a word of a message: whitespace, a quote, a bracket
/// or a separator a message puts around a value it quotes.
fn ends_word(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | ',' | ';'
        )
}

/// `text` with each word the prefilter passes shown as `*`, a word with
/// `/` in it by segment. A line that still passes, as one with a generic
/// key and a hex value does, loses each long word, and then the whole line,
/// so what is shown never passes the prefilter.
pub(crate) fn shown_text(text: &str) -> Cow<'_, str> {
    if !text.lines().any(could_hold) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            out.push('\n');
        }
        out.push_str(&shown_line(line));
    }
    Cow::Owned(out)
}

fn shown_line(line: &str) -> String {
    let word = |word: &str| {
        if !could_hold(word) {
            word.to_owned()
        } else if word.contains('/') {
            shown_pointer(word)
        } else {
            REDACTED.to_owned()
        }
    };
    let shown = by_word(line, word);
    if !could_hold(&shown) {
        return shown;
    }
    let long = |word: &str| {
        if word.len() >= RUN {
            REDACTED.to_owned()
        } else {
            word.to_owned()
        }
    };
    let shown = by_word(&shown, long);
    if could_hold(&shown) {
        REDACTED.to_owned()
    } else {
        shown
    }
}

/// `line` with each word replaced by what `shown` makes of it.
fn by_word(line: &str, shown: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(line.len());
    let mut start = 0;
    for (at, c) in line.char_indices() {
        if ends_word(c) {
            out.push_str(&shown(&line[start..at]));
            out.push(c);
            start = at + c.len_utf8();
        }
    }
    out.push_str(&shown(&line[start..]));
    out
}

/// `fields` with each value that could hold a secret shown as `*`.
pub(crate) fn shown_fields(fields: &Fields) -> Fields {
    let text = |text: &String| shown_text(text).into_owned();
    Fields {
        path: fields.path.as_ref().map(shown_path),
        ancestor: fields.ancestor.as_ref().map(shown_path),
        nearest: fields.nearest.iter().map(text).collect(),
        pointer: fields.pointer.as_deref().map(shown_pointer),
        record_type: (fields.record_type.clone()).filter(|known| !could_hold(known.as_str())),
        schema: fields.schema.as_ref().map(text),
        directory: fields.directory.as_ref().map(text),
        refusals: fields.refusals.iter().map(shown_lined).collect(),
        target: fields.target.as_ref().map(text),
        effect: fields.effect.as_ref().map(text),
        var: fields.var.as_ref().map(text),
        ..fields.clone()
    }
}

/// A batch line's refusal, with its message and fields shown as
/// [`shown_fields`] shows them.
pub(crate) fn shown_lined(lined: &Lined) -> Lined {
    Lined {
        message: shown_text(&lined.message).into_owned(),
        fields: shown_fields(&lined.fields),
        ..lined.clone()
    }
}

/// `refusal` with its message, its hint and every text in its fields
/// shown as [`shown_text`] shows them.
pub(crate) fn shown_refusal(refusal: Refusal) -> Refusal {
    fn walk(value: &mut Value) {
        match value {
            Value::String(text) => {
                if let Cow::Owned(shown) = shown_text(text) {
                    *text = shown;
                }
            }
            Value::Array(items) => items.iter_mut().for_each(walk),
            Value::Object(members) => members.values_mut().for_each(walk),
            _ => {}
        }
    }
    let mut fields = Value::Object(refusal.fields);
    walk(&mut fields);
    let fields = match fields {
        Value::Object(fields) => fields,
        _ => serde_json::Map::new(),
    };
    Refusal {
        message: shown_text(&refusal.message).into_owned(),
        hint: (refusal.hint).map(|hint| shown_text(&hint).into_owned()),
        fields,
        ..refusal
    }
}
