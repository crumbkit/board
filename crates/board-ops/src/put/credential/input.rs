//! gitleaks's input for one write scan, built a part at a time, and how a
//! finding is held against the lines HEAD's blob holds
//! (docs/architecture/writes/credentials/scan.md).

use std::collections::HashSet;

/// Whether `old`, the lines HEAD's blob holds, holds `span` as consecutive
/// lines in the same order. A finding is ignored only when HEAD already
/// held every line it spans, so a key whose lines HEAD held apart, out of
/// order or without its END line still counts.
pub(crate) fn held_span<T: PartialEq>(old: &[T], span: &[T]) -> bool {
    !span.is_empty() && old.windows(span.len()).any(|window| window == span)
}

/// What one part of gitleaks's input holds: a prepared file, by its index,
/// the write's new paths and its commit message, or the new paths of a
/// task the write files, by its index in the tasks scanned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::put) enum Holds {
    File(usize),
    Names,
    Task(usize),
}

/// One part of gitleaks's input: what it holds, the line it starts on, its
/// lines, and the lines HEAD's blob holds where it lands.
pub(in crate::put) struct Part {
    pub(in crate::put) holds: Holds,
    pub(in crate::put) start: u64,
    new: Vec<String>,
    old: Vec<String>,
}

impl Part {
    /// Whether HEAD's blob held lines `first` to `last` of this part, from
    /// 1, consecutive and in order. A span that runs past the part is not
    /// held.
    pub(in crate::put) fn held(&self, first: u64, last: u64) -> bool {
        let (Ok(first), Ok(last)) = (usize::try_from(first), usize::try_from(last)) else {
            return false;
        };
        (self.new.get(first.saturating_sub(1)..last)).is_some_and(|span| held_span(&self.old, span))
    }
}

/// gitleaks's input, built a part at a time.
#[derive(Default)]
pub(in crate::put) struct Input {
    pub(in crate::put) bytes: Vec<u8>,
    pub(in crate::put) parts: Vec<Part>,
    next: u64,
    /// Each line of a file still escaped after the last layer, held by
    /// HEAD's blob or not: the file's index and the line, from 1.
    pub(super) unsettled: HashSet<(usize, u64)>,
}

impl Input {
    /// Adds the whole of `text` as a part holding `holds`, unless it is
    /// what HEAD's blob, `old`, already holds. No prefilter decides: every
    /// changed text goes to gitleaks whole, since a credential that spans
    /// lines can be completed by a private key's END line, or by lines
    /// moved or removed.
    pub(in crate::put) fn add(&mut self, holds: Holds, text: &str, old: Option<&str>) {
        if old.is_some_and(|old| old.lines().eq(text.lines())) {
            return;
        }
        let new: Vec<String> = text.lines().map(str::to_owned).collect();
        let lines = u64::try_from(new.len()).unwrap_or(u64::MAX);
        self.bytes.extend_from_slice(text.as_bytes());
        if !text.ends_with('\n') {
            self.bytes.push(b'\n');
        }
        self.parts.push(Part {
            holds,
            start: self.next.max(1),
            new,
            old: old.map_or_else(Vec::new, |old| old.lines().map(str::to_owned).collect()),
        });
        self.next = self.next.max(1) + lines.max(1);
    }

    /// The part gitleaks's `line` of the input is in.
    pub(in crate::put) fn part(&self, line: u64) -> Option<&Part> {
        (self.parts.iter()).find(|part| {
            let lines = u64::try_from(part.new.len()).unwrap_or(u64::MAX);
            (part.start..part.start.saturating_add(lines.max(1))).contains(&line)
        })
    }
}
