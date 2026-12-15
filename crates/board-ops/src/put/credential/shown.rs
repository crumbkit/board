//! What a refusal or a warning shows in place of a
//! credential (docs/architecture/writes/credentials/scan.md, What a
//! refusal shows): `*` for each span gitleaks finds one in, which
//! [`crate::gitleaks::Gitleaks::redact`] cuts out, and for a key on a line a
//! finding spans. The texts below are what a redaction reads. When
//! gitleaks cannot finish its scan, nothing proves what a text holds, so
//! the caller refuses or shows each text as `*`.

use std::convert::Infallible;

use board_model::{Fields, Lined, LogicalPath, Refusal};
use serde_json::Value;

use crate::board::Board;
use crate::gitleaks::{Gitleaks, Unscanned};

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

/// Calls `each` on a batch line's message and every text of its fields.
pub(crate) fn lined_texts(lined: &mut Lined, each: &mut dyn FnMut(&mut String)) {
    each(&mut lined.message);
    field_texts(&mut lined.fields, each);
}

/// Calls `each` on `refusal`'s message, its hint and every string in its
/// fields, keys included.
pub(crate) fn refusal_texts(refusal: &mut Refusal, each: &mut dyn FnMut(&mut String)) {
    fn walk(value: &mut Value, each: &mut dyn FnMut(&mut String)) {
        match value {
            Value::String(text) => each(text),
            Value::Array(items) => items.iter_mut().for_each(|item| walk(item, each)),
            Value::Object(members) => {
                let taken = std::mem::take(members);
                for (mut key, mut member) in taken {
                    each(&mut key);
                    walk(&mut member, each);
                    members.insert(key, member);
                }
            }
            _ => {}
        }
    }
    each(&mut refusal.message);
    if let Some(hint) = &mut refusal.hint {
        each(hint);
    }
    let mut fields = Value::Object(std::mem::take(&mut refusal.fields));
    walk(&mut fields, each);
    if let Value::Object(fields) = fields {
        refusal.fields = fields;
    }
}

/// What [`Board::redacting`] calls: a function that calls the function it
/// is given on each text to show.
pub(crate) type Visit<'a> = dyn FnMut(&mut dyn FnMut(&mut String)) + 'a;

/// `text` as it is shown when no scan proves what it holds: `*`, or
/// empty when it is empty. Returns whether it changed.
fn starred(text: &mut String) -> bool {
    if text.is_empty() || text == REDACTED {
        return false;
    }
    REDACTED.clone_into(text);
    true
}

impl Board {
    /// `lines`, warnings a command prints when it succeeds, each with every
    /// span gitleaks finds a credential in shown as `*`, as a refusal shows
    /// it: the command line masks only a failed run's output.
    pub fn shown_warnings(&self, lines: &mut [String]) {
        self.redacting(&mut |each| lines.iter_mut().for_each(&mut *each));
    }

    /// `report`, with each text its warnings show, beside the warnings a
    /// write carries, with every span gitleaks finds a credential in shown
    /// as `*`: why a write is degraded, and each referrer of a removed path
    /// with where it names it.
    pub(crate) fn shown_report(&self, mut report: crate::PutReport) -> crate::PutReport {
        self.redacting(&mut |each| {
            for written in &mut report.writes {
                if let Some((_, detail)) = &mut written.degraded {
                    each(&mut detail.reason);
                    detail.pointer.iter_mut().for_each(&mut *each);
                }
            }
            for named in &mut report.referenced_softly {
                for referrer in &mut named.by {
                    each(&mut referrer.path);
                    referrer.at.iter_mut().for_each(&mut *each);
                }
            }
        });
        report
    }

    /// Calls `visit` with a function to call on every text a refusal or
    /// report shows, then, once gitleaks has read them all with one
    /// process, calls it again to write each back as it is shown. Returns
    /// whether any changed, or why the scan could not finish, in which
    /// case nothing is written back.
    pub(crate) fn try_redacting(&self, visit: &mut Visit<'_>) -> Result<bool, Unscanned> {
        // A board with no `Credentials` scans nothing, so it shows every
        // text as it is.
        let Some(credentials) = &self.credentials else {
            return Ok(false);
        };
        let mut texts = Vec::new();
        visit(&mut |text: &mut String| texts.push(text.clone()));
        if texts.iter().all(String::is_empty) || !credentials.gitleaks.redact(&mut texts)? {
            return Ok(false);
        }
        let mut shown = texts.into_iter();
        visit(&mut |text: &mut String| {
            if let Some(next) = shown.next() {
                *text = next;
            }
        });
        Ok(true)
    }

    /// [`Board::try_redacting`], showing each text as `*` whole when
    /// gitleaks cannot finish its scan. Returns whether any changed.
    pub(crate) fn redacting(&self, visit: &mut Visit<'_>) -> bool {
        if let Ok(changed) = self.try_redacting(visit) {
            return changed;
        }
        let mut changed = false;
        visit(&mut |text: &mut String| changed |= starred(text));
        changed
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

/// Calls `each` on every string of `value`, keys included.
fn value_texts(value: &mut Value, each: &mut dyn FnMut(&mut String)) {
    match value {
        Value::String(text) => each(text),
        Value::Array(items) => items.iter_mut().for_each(|item| value_texts(item, each)),
        Value::Object(members) => {
            for (mut key, mut member) in std::mem::take(members) {
                each(&mut key);
                value_texts(&mut member, each);
                members.insert(key, member);
            }
        }
        _ => {}
    }
}

/// Shows as `*` each span of `outputs`, what a run printed, that gitleaks
/// finds a credential in, with one gitleaks process: in each string of a
/// JSON document, which is printed again in the same layout, or in the
/// text. An output with nothing cut is left byte for byte. When gitleaks
/// cannot finish its scan, it returns why and leaves `outputs` as they
/// are.
pub fn try_shown_output(
    gitleaks: &Gitleaks,
    outputs: &mut [&mut Vec<u8>],
) -> Result<(), Unscanned> {
    shown_with(outputs, |texts| gitleaks.redact(texts).map(|_| ()))
}

/// [`try_shown_output`], showing each text of `outputs`, keys included,
/// as `*` when gitleaks cannot finish its scan.
pub fn shown_output(gitleaks: &Gitleaks, outputs: &mut [&mut Vec<u8>]) {
    if try_shown_output(gitleaks, outputs).is_err() {
        starred_output(outputs);
    }
}

/// `outputs`, what a run printed, with each text, keys included, shown as
/// `*`, for when no scan proves what they hold. A JSON document is
/// printed again in the same layout.
pub fn starred_output(outputs: &mut [&mut Vec<u8>]) {
    let Ok(()) = shown_with(outputs, |texts| {
        for text in texts {
            starred(text);
        }
        Ok::<(), Infallible>(())
    });
}

/// `outputs` with each text written back as `redact` shows it, or as they
/// are when `redact` fails.
fn shown_with<E>(
    outputs: &mut [&mut Vec<u8>],
    redact: impl FnOnce(&mut [String]) -> Result<(), E>,
) -> Result<(), E> {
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
    redact(&mut texts)?;
    if texts == before {
        return Ok(());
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
    Ok(())
}
