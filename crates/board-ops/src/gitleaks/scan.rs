//! Multi-part layered input for a single `gitleaks stdin` scan, shared by
//! `board sync`'s pre-push scan and `board put --file`'s attachment upload
//! scan (docs/architecture/writes/credentials/scan.md).

use std::collections::HashSet;

use super::{Gitleaks, LEAD, Layers, decoded_layers, decoded_strings};

/// The rule a finding names when a line is still escaped after
/// [`crate::gitleaks::DECODE_LIMIT`] decodes, so no scan read it decoded.
pub(crate) const ESCAPE_DEPTH: &str = "board-escape-depth";

/// Whether `old`, the lines a parent blob holds, holds `span` as consecutive
/// lines in the same order. A finding is ignored only when a parent already
/// held every line it spans, so a key whose lines a parent held apart, out
/// of order or without its END line still counts.
pub(crate) fn held_span<T: PartialEq>(old: &[T], span: &[T]) -> bool {
    !span.is_empty() && old.windows(span.len()).any(|window| window == span)
}

/// One scanned text part, its starting line (from 1), its line count, and
/// (when parent blobs are given) its lines beside each parent's lines.
pub(crate) struct Part<H> {
    pub(crate) holds: H,
    pub(crate) start: u64,
    lines: u64,
    new: Vec<String>,
    olds: Vec<Vec<String>>,
}

impl<H> Part<H> {
    /// Whether any parent blob held lines `first..=last` (from 1)
    /// consecutively and in the same order.
    pub(crate) fn held(&self, first: u64, last: u64) -> bool {
        if self.olds.is_empty() {
            return false;
        }
        let (Ok(first), Ok(last)) = (usize::try_from(first), usize::try_from(last)) else {
            return false;
        };
        let Some(span) = self.new.get(first.saturating_sub(1)..last) else {
            return false;
        };
        self.olds.iter().any(|old| held_span(old, span))
    }
}

/// One finding mapped back to the part it came from and its 1-based line in
/// that part.
pub(crate) struct Finding<H> {
    pub(crate) holds: H,
    pub(crate) rule: String,
    pub(crate) line: u64,
}

/// Combined input for a single `gitleaks stdin` run, built a part at a time
/// with neutral separator lines ([`LEAD`]) outside any part.
pub(crate) struct ScanInput<H> {
    pub(crate) bytes: Vec<u8>,
    parts: Vec<Part<H>>,
    next: u64,
    unsettled: Vec<(H, u64)>,
}

impl<H> Default for ScanInput<H> {
    fn default() -> Self {
        Self {
            bytes: Vec::new(),
            parts: Vec::new(),
            next: 0,
            unsettled: Vec::new(),
        }
    }
}

impl<H: Copy> ScanInput<H> {
    /// Adds the whole of `text` as a part holding `holds`, separated from
    /// earlier parts by a neutral line ([`LEAD`]) outside any part, skipping
    /// parts that are empty or line-identical to any parent in `olds`.
    pub(crate) fn add(&mut self, holds: H, text: &str, olds: &[String]) {
        if text.is_empty() || olds.iter().any(|old| old.lines().eq(text.lines())) {
            return;
        }
        if !self.bytes.is_empty() {
            self.bytes.extend_from_slice(LEAD.as_bytes());
            self.next = self.next.max(1) + 1;
        }
        let (lines, new, old_lines) = if olds.is_empty() {
            (
                u64::try_from(text.lines().count()).unwrap_or(u64::MAX),
                Vec::new(),
                Vec::new(),
            )
        } else {
            let new: Vec<String> = text.lines().map(str::to_owned).collect();
            let lines = u64::try_from(new.len()).unwrap_or(u64::MAX);
            let old_lines = olds
                .iter()
                .map(|old| old.lines().map(str::to_owned).collect())
                .collect();
            (lines, new, old_lines)
        };
        self.bytes.extend_from_slice(text.as_bytes());
        if !text.ends_with('\n') {
            self.bytes.push(b'\n');
        }
        self.parts.push(Part {
            holds,
            start: self.next.max(1),
            lines,
            new,
            olds: old_lines,
        });
        self.next = self.next.max(1) + lines.max(1);
    }

    /// Adds `text` under `holds` as it is, with each quoted string decoded
    /// once, and as each layer of [`decoded_layers`], recording lines still
    /// escaped after the last layer unless a parent in `olds` already held
    /// that raw line.
    pub(crate) fn add_layered(&mut self, holds: H, text: &str, olds: &[String]) {
        self.add(holds, text, olds);
        if let Some((decoded, _)) = decoded_strings(text) {
            let old_decoded: Vec<String> = olds
                .iter()
                .map(|old| decoded_strings(old).map_or_else(|| old.clone(), |(d, _)| d))
                .collect();
            self.add(holds, &decoded, &old_decoded);
        }
        let Some(layers) = decoded_layers(text) else {
            return;
        };
        let old_layers: Vec<Option<Layers>> = olds.iter().map(|old| decoded_layers(old)).collect();
        for (depth, layer) in layers.layers.iter().enumerate() {
            let held: Vec<String> = old_layers
                .iter()
                .map(|old| {
                    old.as_ref()
                        .and_then(|old| old.layers.get(depth))
                        .cloned()
                        .unwrap_or_default()
                })
                .collect();
            self.add(holds, layer, &held);
        }
        if olds.is_empty() {
            for line in layers.unsettled {
                let number = u64::try_from(line + 1).unwrap_or(u64::MAX);
                self.unsettled.push((holds, number));
            }
        } else {
            let old_lines: Vec<HashSet<&str>> =
                olds.iter().map(|old| old.split('\n').collect()).collect();
            let lines: Vec<&str> = text.split('\n').collect();
            for line in layers.unsettled {
                let raw = lines[line];
                if !old_lines.iter().any(|set| set.contains(raw)) {
                    let number = u64::try_from(line + 1).unwrap_or(u64::MAX);
                    self.unsettled.push((holds, number));
                }
            }
        }
    }

    /// The part gitleaks's 1-based `line` of the combined input is in.
    pub(crate) fn part(&self, line: u64) -> Option<&Part<H>> {
        self.parts
            .iter()
            .find(|part| (part.start..part.start.saturating_add(part.lines.max(1))).contains(&line))
    }

    /// Runs one `gitleaks stdin` scan across the combined input, always
    /// invoking gitleaks (with a newline when empty) so a missing or broken
    /// scanner fails closed, filtering out findings already held by a parent
    /// blob, and appending any [`ESCAPE_DEPTH`] lines.
    pub(crate) fn scan(&self, gitleaks: &Gitleaks) -> Result<Vec<Finding<H>>, String> {
        let payload = if self.bytes.is_empty() {
            b"\n".as_slice()
        } else {
            &self.bytes
        };
        let reported = gitleaks.stdin(payload).map_err(|why| why.describe())?;
        let mut findings = Vec::new();
        for finding in reported {
            let Some(part) = (!self.bytes.is_empty())
                .then(|| self.part(finding.line))
                .flatten()
            else {
                return Err(format!(
                    "gitleaks reported a finding on line {}, which is past what Board gave it",
                    finding.line
                ));
            };
            let line = finding.line - part.start + 1;
            let last = finding.end_line.max(finding.line) - part.start + 1;
            if part.held(line, last) {
                continue;
            }
            findings.push(Finding {
                holds: part.holds,
                rule: finding.rule,
                line,
            });
        }
        for &(holds, line) in &self.unsettled {
            findings.push(Finding {
                holds,
                rule: ESCAPE_DEPTH.to_owned(),
                line,
            });
        }
        Ok(findings)
    }
}
