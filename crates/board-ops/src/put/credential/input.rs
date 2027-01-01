//! gitleaks's input for an attachment upload scan, and [`held_span`] shared
//! with `board sync`'s pre-push scan.

use crate::gitleaks::LEAD;

/// Whether `old`, the lines a parent blob holds, holds `span` as consecutive
/// lines in the same order. A finding is ignored only when a parent already
/// held every line it spans, so a key whose lines a parent held apart, out
/// of order or without its END line still counts.
pub(crate) fn held_span<T: PartialEq>(old: &[T], span: &[T]) -> bool {
    !span.is_empty() && old.windows(span.len()).any(|window| window == span)
}

/// What one part of gitleaks's input holds: the attachment's bytes or its path.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::put) enum Holds {
    File,
    Names,
}

/// One part of gitleaks's input: what it holds, the line it starts on, and
/// how many lines it has.
pub(in crate::put) struct Part {
    pub(in crate::put) holds: Holds,
    pub(in crate::put) start: u64,
    lines: u64,
}

/// gitleaks's input, built a part at a time.
#[derive(Default)]
pub(in crate::put) struct Input {
    pub(in crate::put) bytes: Vec<u8>,
    pub(in crate::put) parts: Vec<Part>,
    next: u64,
}

impl Input {
    /// Adds the whole of `text` as a part holding `holds`, separated from
    /// earlier parts by a neutral line ([`LEAD`]) outside any part.
    pub(in crate::put) fn add(&mut self, holds: Holds, text: &str) {
        if text.is_empty() {
            return;
        }
        if !self.bytes.is_empty() {
            self.bytes.extend_from_slice(LEAD.as_bytes());
            self.next = self.next.max(1) + 1;
        }
        let lines = u64::try_from(text.lines().count()).unwrap_or(u64::MAX);
        self.bytes.extend_from_slice(text.as_bytes());
        if !text.ends_with('\n') {
            self.bytes.push(b'\n');
        }
        self.parts.push(Part {
            holds,
            start: self.next.max(1),
            lines,
        });
        self.next = self.next.max(1) + lines.max(1);
    }

    /// The part gitleaks's `line` of the input is in.
    pub(in crate::put) fn part(&self, line: u64) -> Option<&Part> {
        (self.parts.iter())
            .find(|part| (part.start..part.start.saturating_add(part.lines.max(1))).contains(&line))
    }
}
