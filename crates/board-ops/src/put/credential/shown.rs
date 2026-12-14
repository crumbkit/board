//! What a refusal or a warning shows in place of a
//! credential (docs/architecture/writes/credentials/scan.md, What a
//! refusal shows): `*` for each span gitleaks finds one in, which
//! [`crate::gitleaks::Gitleaks::redact`] cuts out, and for a key on a line a
//! finding spans. The texts below are what a redaction reads. When
//! gitleaks cannot run, each word the prefilter passes shows as `*`
//! instead, which is a guess: the prefilter misses shapes gitleaks finds.

use std::borrow::Cow;

use board_model::{Fields, Lined, LogicalPath, Refusal};
use serde_json::Value;

use super::prefilter::{RUN, could_hold};
use crate::board::Board;
use crate::gitleaks::Gitleaks;

/// What a pointer, a path or a message shows in place of a credential.
pub(crate) const REDACTED: &str = crate::gitleaks::REDACTED;

/// A pointer segment as a refusal shows it: `*` when the key
/// is on a line a gitleaks finding spans, since gitleaks's match may take
/// in the key, and the key as it is otherwise.
pub(crate) fn shown_segment(key: &str, spanned: bool) -> String {
    if spanned {
        REDACTED.to_owned()
    } else {
        key.replace('~', "~0").replace('/', "~1")
    }
}

/// The JSON pointer of the value on each line of `value`'s canonical JSON,
/// in order, with each key on a line `spanned` names, from 1, shown as `*`: `canonical_json` writes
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

/// `pointer`, or any `/`-separated word, with each segment the prefilter
/// passes shown as `*`, or `*` alone when what is left still passes, as a
/// URL with a password does.
fn shown_pointer(pointer: &str) -> String {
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
/// `/` in it by segment, for when gitleaks cannot run. A line that still passes, as one with a generic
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

/// Calls `each` on every text of `fields` that a refusal could quote from
/// its input: its paths, the nearest names, its pointer, record type,
/// schema, directory, target and variable, and each batch line's
/// message and fields. A path or record type `each` changes is read back,
/// as the root or none when what is left no longer parses.
pub(crate) fn field_texts(fields: &mut Fields, each: &mut dyn FnMut(&mut String)) {
    for held in [&mut fields.path, &mut fields.ancestor]
        .into_iter()
        .flatten()
    {
        let mut text = held.to_string();
        each(&mut text);
        if text != held.as_str() {
            *held = text.parse().unwrap_or_else(|_| LogicalPath::root());
        }
    }
    fields.nearest.iter_mut().for_each(&mut *each);
    for fault in &mut fields.faults {
        fault_texts(&mut fault.pointer, &mut fault.fix, each);
    }
    let texts = [
        &mut fields.pointer,
        &mut fields.schema,
        &mut fields.directory,
        &mut fields.target,
        &mut fields.var,
    ];
    texts.into_iter().flatten().for_each(&mut *each);
    if let Some(known) = &fields.record_type {
        let mut text = known.as_str().to_owned();
        each(&mut text);
        if text != known.as_str() {
            fields.record_type = None;
        }
    }
    for lined in &mut fields.refusals {
        lined_texts(lined, each);
    }
}

/// Calls `each` on a schema fault as the line a refusal prints, `at
/// <pointer>: <fix>`, so a gitleaks rule that needs the property's name
/// before a value, such as generic-api-key after `api_key`, sees it, and
/// then on its pointer alone. The fix becomes what the line shows after
/// its place, or the whole line after `at ` when a span cut into the
/// place, so the fix never holds what the line's redaction cut.
pub(crate) fn fault_texts(
    pointer: &mut String,
    fix: &mut String,
    each: &mut dyn FnMut(&mut String),
) {
    let place = if pointer.is_empty() {
        "its root".to_owned()
    } else {
        pointer.clone()
    };
    let prefix = format!("at {place}: ");
    let mut line = format!("{prefix}{fix}");
    each(&mut line);
    each(pointer);
    *fix = match line.strip_prefix(&prefix) {
        Some(rest) => rest.to_owned(),
        None => line.strip_prefix("at ").unwrap_or(&line).to_owned(),
    };
}

/// Calls `each` on a batch line's message and every text of its fields.
pub(crate) fn lined_texts(lined: &mut Lined, each: &mut dyn FnMut(&mut String)) {
    each(&mut lined.message);
    field_texts(&mut lined.fields, each);
}

/// Calls `each` on `refusal`'s message, its hint and every string in its
/// fields, keys included.
pub(crate) fn refusal_texts(refusal: &mut Refusal, each: &mut dyn FnMut(&mut String)) {
    each(&mut refusal.message);
    if let Some(hint) = &mut refusal.hint {
        each(hint);
    }
    let mut fields = Value::Object(std::mem::take(&mut refusal.fields));
    value_texts(&mut fields, each);
    if let Value::Object(fields) = fields {
        refusal.fields = fields;
    }
}

/// What [`Board::redacting`] calls: a function that calls the function it
/// is given on each text to show.
pub(crate) type Visit<'a> = dyn FnMut(&mut dyn FnMut(&mut String)) + 'a;

impl Board {
    /// Shows as `*` each span of `texts` that gitleaks finds a credential
    /// in, and returns whether any changed. When gitleaks cannot run, each
    /// word the prefilter passes shows as `*` instead, since a refusal is
    /// still printed. A board with no `Credentials` shows them as they
    /// are, as it scans nothing.
    pub(crate) fn shown_texts(&self, texts: &mut [String]) -> bool {
        let Some(credentials) = &self.credentials else {
            return false;
        };
        if let Ok(changed) = credentials.gitleaks.redact(texts) {
            return changed;
        }
        let mut changed = false;
        for text in texts {
            if let Cow::Owned(shown) = shown_text(text) {
                *text = shown;
                changed = true;
            }
        }
        changed
    }

    /// Calls `visit` with a function to call on every text a refusal or
    /// report shows, then, once [`Board::shown_texts`] has read them all
    /// with one gitleaks process, calls it again to write each back as it
    /// is shown. Returns whether any changed.
    pub(crate) fn redacting(&self, visit: &mut Visit<'_>) -> bool {
        let mut texts = Vec::new();
        visit(&mut |text: &mut String| texts.push(text.clone()));
        if texts.iter().all(String::is_empty) || !self.shown_texts(&mut texts) {
            return false;
        }
        let mut shown = texts.into_iter();
        visit(&mut |text: &mut String| {
            if let Some(next) = shown.next() {
                *text = next;
            }
        });
        true
    }
}

/// One part of what a run printed: text, a JSON document and whether it
/// was printed over several lines, or the space between documents.
enum Printed {
    Text(String),
    Json(Value, bool),
    Gap(String),
}

/// `bytes` read as JSON documents when every part of it is one, and as
/// text otherwise.
fn printed(bytes: &[u8]) -> Vec<Printed> {
    let text = String::from_utf8_lossy(bytes).into_owned();
    if !text.trim_start().starts_with(['{', '[']) {
        return vec![Printed::Text(text)];
    }
    let mut parts = Vec::new();
    let mut stream = serde_json::Deserializer::from_str(&text).into_iter::<Value>();
    let mut at = 0;
    while let Some(next) = stream.next() {
        let Ok(value) = next else {
            return vec![Printed::Text(text)];
        };
        let end = stream.byte_offset();
        let document = &text[at..end];
        let start = document.len() - document.trim_start().len();
        if start > 0 {
            parts.push(Printed::Gap(document[..start].to_owned()));
        }
        parts.push(Printed::Json(value, document.trim().contains('\n')));
        at = end;
    }
    parts.push(Printed::Gap(text[at..].to_owned()));
    parts
}

/// Calls `each` on every string of `value`, keys included, whatever the
/// shape of the object that holds it. An object holding a string `pointer`
/// and a string `fix` is a schema fault: its `pointer` and `fix` are read
/// as [`fault_texts`] reads them, and every key, theirs included, and
/// every other member is read as any is.
fn value_texts(value: &mut Value, each: &mut dyn FnMut(&mut String)) {
    match value {
        Value::String(text) => each(text),
        Value::Array(items) => items.iter_mut().for_each(|item| value_texts(item, each)),
        Value::Object(members) => {
            let fault = matches!(
                (members.get("pointer"), members.get("fix")),
                (Some(Value::String(_)), Some(Value::String(_)))
            );
            for (key, mut member) in std::mem::take(members) {
                let read = fault && (key == "pointer" || key == "fix");
                let mut shown = key.clone();
                each(&mut shown);
                if !read {
                    value_texts(&mut member, each);
                }
                members.insert(if read { key } else { shown }, member);
            }
            if fault
                && let (Some(Value::String(pointer)), Some(Value::String(fix))) =
                    (members.get("pointer"), members.get("fix"))
            {
                let (mut pointer, mut fix) = (pointer.clone(), fix.clone());
                fault_texts(&mut pointer, &mut fix, each);
                members.insert("pointer".to_owned(), Value::String(pointer));
                members.insert("fix".to_owned(), Value::String(fix));
            }
        }
        _ => {}
    }
}

/// Shows as `*` each span of `outputs`, what a run printed, that gitleaks
/// finds a credential in, with one gitleaks process: in each string of a
/// JSON document, which is printed again in the same layout, or in the
/// text. When gitleaks cannot run, each word the prefilter passes shows
/// as `*` instead. An output with nothing cut is left byte for byte.
pub fn shown_output(gitleaks: &Gitleaks, outputs: &mut [&mut Vec<u8>]) {
    let mut parts: Vec<Vec<Printed>> = outputs.iter().map(|bytes| printed(bytes)).collect();
    let visit = |parts: &mut [Vec<Printed>], each: &mut dyn FnMut(&mut String)| {
        for part in parts.iter_mut().flatten() {
            match part {
                Printed::Text(text) => each(text),
                Printed::Json(value, _) => value_texts(value, each),
                Printed::Gap(_) => {}
            }
        }
    };
    let mut texts = Vec::new();
    let mut counts = Vec::with_capacity(parts.len());
    for output in &mut parts {
        let held = texts.len();
        visit(std::slice::from_mut(output), &mut |text| {
            texts.push(text.clone());
        });
        counts.push(texts.len() - held);
    }
    let before = texts.clone();
    if gitleaks.redact(&mut texts).is_err() {
        for text in &mut texts {
            if let Cow::Owned(shown) = shown_text(text) {
                *text = shown;
            }
        }
    }
    if texts == before {
        return;
    }
    let shown_texts = texts.clone();
    let mut shown = texts.into_iter();
    visit(&mut parts, &mut |text| {
        if let Some(next) = shown.next() {
            *text = next;
        }
    });
    let mut from = 0;
    for ((bytes, parts), count) in outputs.iter_mut().zip(parts).zip(counts) {
        let range = from..from + count;
        from += count;
        if before[range.clone()] == shown_texts[range] {
            continue;
        }
        let mut out = String::new();
        for part in parts {
            match part {
                Printed::Text(text) | Printed::Gap(text) => out.push_str(&text),
                Printed::Json(value, true) => {
                    out.push_str(&serde_json::to_string_pretty(&value).unwrap_or_default());
                }
                Printed::Json(value, false) => {
                    out.push_str(&serde_json::to_string(&value).unwrap_or_default());
                }
            }
        }
        **bytes = out.into_bytes();
    }
}
