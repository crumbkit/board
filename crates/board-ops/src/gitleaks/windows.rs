//! How Board lays out a `gitleaks stdin` input so gitleaks matches every
//! byte of it, and how it numbers each finding back in the input.
//!
//! gitleaks 8.27 to 8.30 read stdin in fragments and match each alone: one
//! read of up to 100,000 bytes, then byte by byte, up to 25,000 more, until
//! a blank line. A match that crosses the end of a fragment is in neither,
//! so where no blank line comes within 25,000 bytes gitleaks once missed a
//! token at a fixed byte. Board therefore sends an input longer than
//! [`WINDOW`] bytes as overlapping windows, each followed by a blank line
//! and the fixed line [`FIXED`]. A blank line then comes at most
//! [`WINDOW`] plus a few bytes after any byte, so every fragment ends at
//! the end of one, between two windows, and neighbouring windows share at
//! least [`OVERLAP`] bytes, so every match at most that long is whole in
//! one window.
//!
//! gitleaks counts a line of only spaces, tabs and carriage returns as
//! blank too, and the input's own blank lines would end fragments inside a
//! window, cutting a match that spans one, such as an encrypted private
//! key's header gap. Board therefore sends each such line of the input as
//! the line [`BLANK`], a single backtick, which keeps the line count, so
//! the only blank lines gitleaks sees are Board's own. The generic rules
//! allow a backtick where they allow whitespace between a key word's `=`
//! or `:` and its value, but they allow at most five such characters, and
//! the backtick adds one that the empty line did not have. A value a blank
//! line parts from its key word is therefore found only when the
//! characters between the `:` and the value, the backtick and the two
//! newlines included, number five or fewer: a value indented by 3 or more
//! spaces, or quoted and indented by 2 or more, is missed, though plain
//! `gitleaks stdin` finds it.
//!
//! What this does not prove: a match longer than [`OVERLAP`] that a window
//! cuts is found only where gitleaks's rule still matches the part a
//! window holds; a rule that allows only whitespace, not a backtick,
//! across a blank line no longer matches across it; and the indented value
//! after a blank line above is missed. docs/architecture/writes/credentials/scan.md
//! lists these under Threat model.

use std::ops::Range;

use super::Reported;

/// The most bytes of the input one window holds, well under the 25,000
/// bytes gitleaks reads past its first read while it looks for a blank
/// line.
pub(super) const WINDOW: usize = 20_000;

/// The fewest bytes two neighbouring windows share. A match at most this
/// long, such as a 16384-bit RSA private key, is whole in one window.
pub(super) const OVERLAP: usize = 12_000;

/// How far a window's edge moves back so that it falls at the start of a
/// line, when a line starts that near.
const SNAP: usize = 2_000;

/// The line after the blank line that follows each window, and before the
/// check token. No rule takes a five-letter word on its own line as a
/// secret, so a last line that ends with `key:` or `password =` cannot
/// complete a match with what follows it.
pub(super) const FIXED: &str = "board\n";

/// What Board sends in place of each line of the input that holds only
/// spaces, tabs and carriage returns, or nothing.
pub(super) const BLANK: &[u8] = b"`";

/// `input` with each line that holds only spaces, tabs and carriage
/// returns, or nothing, replaced by [`BLANK`], so it has as many lines and
/// no line gitleaks takes as blank. A last line with no newline is
/// replaced too, since a newline follows it in what gitleaks reads.
pub(super) fn unblanked(input: &[u8]) -> Vec<u8> {
    let mut sent = Vec::with_capacity(input.len() + input.len() / 8);
    let mut lines = input.split(|byte| *byte == b'\n').peekable();
    while let Some(line) = lines.next() {
        let last = lines.peek().is_none();
        if last && line.is_empty() {
            break;
        }
        if line.iter().all(|byte| matches!(byte, b' ' | b'\t' | b'\r')) {
            sent.extend_from_slice(BLANK);
        } else {
            sent.extend_from_slice(line);
        }
        if !last {
            sent.push(b'\n');
        }
    }
    sent
}

/// The byte ranges of `input` that Board sends as windows: one for an
/// input at most [`WINDOW`] bytes long, the empty input included. Each
/// edge moves back at most [`SNAP`] bytes, so each window ends at least
/// `WINDOW - SNAP` bytes after it starts, more than [`OVERLAP`], and the
/// next starts at least `WINDOW - OVERLAP - 2 * SNAP` bytes later.
pub(super) fn windows(input: &[u8]) -> Vec<Range<usize>> {
    let mut windows = Vec::new();
    let mut start = 0;
    loop {
        let limit = start + WINDOW;
        if limit >= input.len() {
            windows.push(start..input.len());
            return windows;
        }
        let end = line_start_before(input, limit).unwrap_or_else(|| char_start(input, limit));
        windows.push(start..end);
        let target = end - OVERLAP;
        start = line_start_before(input, target).unwrap_or_else(|| char_start(input, target));
    }
}

/// The start of the last line that starts after `at - SNAP` and at or
/// before `at`, if one does.
fn line_start_before(input: &[u8], at: usize) -> Option<usize> {
    let from = at.saturating_sub(SNAP);
    (input[from..at].iter().rposition(|byte| *byte == b'\n')).map(|newline| from + newline + 1)
}

/// `at`, moved back to the start of the character it is in, so no window
/// cuts a UTF-8 character. It moves back at most 3 bytes, the most a
/// UTF-8 character holds after its first, so input that is not UTF-8
/// cannot move a window's edge back to its start.
fn char_start(input: &[u8], at: usize) -> usize {
    let continued = |at: &usize| input.get(*at).is_some_and(|byte| byte & 0xC0 == 0x80);
    (at.saturating_sub(2)..=at)
        .rev()
        .take_while(|at| *at > 0 && continued(at))
        .last()
        .map_or(at, |first| first - 1)
}

/// Where one window sits in what gitleaks reads and in the input.
#[derive(Clone, Debug)]
struct Placed {
    /// The line its first byte is on in what gitleaks reads, from 1.
    stream: u64,
    /// How many lines of what gitleaks reads it takes.
    lines: u64,
    /// The input line its first byte is on, from 1.
    line: u64,
    /// How many bytes of that input line come before its first byte.
    column: u64,
}

impl Placed {
    /// The input line its last byte is on.
    fn last(&self) -> u64 {
        self.line + self.lines.saturating_sub(1)
    }
}

/// Where a line of what gitleaks reads came from.
enum At {
    Lead,
    /// A line of window `window`, which is `line` of the input; `shift`
    /// is added to a column on it.
    Window {
        window: usize,
        line: u64,
        shift: u64,
    },
    /// The blank line or [`FIXED`] after window `window`.
    After {
        window: usize,
    },
    Past,
}

/// What gitleaks reads for one input, without the check token, and where
/// each line of it came from.
pub(super) struct Layout {
    pub(super) bytes: Vec<u8>,
    placed: Vec<Placed>,
    /// The input's lines, so a finding past them can be numbered past.
    input_lines: u64,
}

/// The number of newlines in `bytes`.
fn newlines(bytes: &[u8]) -> u64 {
    (bytes.iter()).fold(0_u64, |lines, byte| lines + u64::from(*byte == b'\n'))
}

impl Layout {
    /// `lead`, then each window of `input` with its blank lines sent as
    /// [`BLANK`], each ending with a newline and followed by a blank line
    /// and [`FIXED`].
    pub(super) fn new(lead: &str, input: &[u8]) -> Self {
        let input = &unblanked(input);
        let windows = windows(input);
        let extra = windows.len() * (FIXED.len() + 2);
        let mut bytes = Vec::with_capacity(lead.len() + input.len() * 2 + extra);
        bytes.extend_from_slice(lead.as_bytes());
        let mut stream = 1 + newlines(lead.as_bytes());
        let (mut counted, mut line, mut line_start) = (0, 1, 0);
        let mut placed = Vec::with_capacity(windows.len());
        for window in windows {
            // Windows start in order, so the input lines before each one
            // are counted once.
            for (at, byte) in input[counted..window.start].iter().enumerate() {
                if *byte == b'\n' {
                    line += 1;
                    line_start = counted + at + 1;
                }
            }
            counted = window.start;
            let content = &input[window.clone()];
            bytes.extend_from_slice(content);
            if !content.is_empty() && !content.ends_with(b"\n") {
                bytes.push(b'\n');
            }
            let lines =
                newlines(content) + u64::from(!content.is_empty() && !content.ends_with(b"\n"));
            placed.push(Placed {
                stream,
                lines,
                line,
                column: u64::try_from(window.start - line_start).unwrap_or(u64::MAX),
            });
            bytes.push(b'\n');
            bytes.extend_from_slice(FIXED.as_bytes());
            stream += lines + 2;
        }
        let input_lines = newlines(input) + u64::from(!input.is_empty() && !input.ends_with(b"\n"));
        Self {
            bytes,
            placed,
            input_lines,
        }
    }

    /// The line the check token goes on when it follows these bytes.
    pub(super) fn token_line(&self) -> u64 {
        1 + newlines(&self.bytes)
    }

    fn at(&self, stream: u64) -> At {
        if self
            .placed
            .first()
            .is_none_or(|first| stream < first.stream)
        {
            return At::Lead;
        }
        for (window, placed) in self.placed.iter().enumerate() {
            if stream < placed.stream + placed.lines {
                let offset = stream - placed.stream;
                return At::Window {
                    window,
                    line: placed.line + offset,
                    shift: if offset == 0 { placed.column } else { 0 },
                };
            }
            if stream < placed.stream + placed.lines + 2 {
                return At::After { window };
            }
        }
        At::Past
    }

    /// `finding`, numbered as in the input: a finding on the lead line is
    /// numbered 0, one past the input is numbered past it, and one that
    /// spans more than one window covers every whole line from the first
    /// line either window holds of it to the last.
    pub(super) fn number(&self, finding: Reported) -> Reported {
        let past = self.input_lines + 1;
        let (window, line, start_column) = match self.at(finding.line) {
            At::Lead => (None, 0, finding.start_column),
            At::Window {
                window,
                line,
                shift,
            } => (
                Some(window),
                line,
                finding.start_column.saturating_add(shift),
            ),
            At::After { window } => (Some(window), self.placed[window].last(), 0),
            At::Past => (None, past, 0),
        };
        let (end_window, end_line, end_column) = match self.at(finding.end_line.max(finding.line)) {
            At::Lead => (None, 0, finding.end_column),
            At::Window {
                window,
                line,
                shift,
            } => (Some(window), line, finding.end_column.saturating_add(shift)),
            At::After { window } => (Some(window), self.placed[window].last(), 0),
            At::Past => (None, past, 0),
        };
        match (window, end_window) {
            (Some(first), Some(last)) if first != last => Reported {
                line: line.min(self.placed[last].line),
                end_line: end_line.max(self.placed[first].last()),
                start_column: 0,
                end_column: 0,
                ..finding
            },
            _ => Reported {
                line,
                end_line: end_line.max(line),
                start_column,
                end_column,
                ..finding
            },
        }
    }
}
