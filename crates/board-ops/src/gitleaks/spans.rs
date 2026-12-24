//! The byte spans [`Gitleaks::redact`](super::Gitleaks::redact) cuts:
//! the input it builds from many texts, where each line starts, the range
//! each finding covers, and the cutting itself.

use std::collections::HashSet;

use super::{
    Gitleaks, REDACTED, Reported, Unscanned, WITHHELD, decoded_layers, decoded_pointers,
    decoded_strings,
};

/// What a scanned copy of a text is, and so what a span found in it cuts.
enum Copy {
    /// The text, or a copy whose byte ranges, its decoded runs or strings,
    /// each widen a cut that touches them.
    Spans(Vec<(usize, usize)>),
    /// A layer of the text's [`decoded_layers`], in which a span withholds
    /// each line it covers.
    Lines,
}

impl Gitleaks {
    /// [`Gitleaks::redact`] with one gitleaks process for all of `texts`.
    /// Each text that holds a JSON pointer's `~1` or `~0` escapes is also
    /// scanned as [`decoded_pointers`] gives it, and a span found in one of
    /// its runs cuts the whole run. Each text with a backslash in a quoted
    /// string is also scanned as [`decoded_strings`] gives it, and a span
    /// found in one of those strings cuts the whole string.
    ///
    /// A second scan reads the cut texts, and each text with a backslash
    /// also as each layer [`decoded_layers`] gives. A span found in a layer
    /// replaces each line it covers with [`WITHHELD`], and a span found
    /// anywhere else shows the whole text as `*`. Each line still escaped
    /// after the last layer is replaced with [`WITHHELD`] too, whatever
    /// gitleaks finds, since no scan read it decoded.
    pub(super) fn redact_together(&self, texts: &mut [String]) -> Result<bool, Unscanned> {
        let mut changed = false;
        for round in 0..2 {
            let mut scanned: Vec<String> = texts.to_vec();
            let mut owner: Vec<usize> = (0..texts.len()).collect();
            let mut copies: Vec<Copy> = texts.iter().map(|_| Copy::Spans(Vec::new())).collect();
            let mut unsettled: Vec<Vec<usize>> = vec![Vec::new(); texts.len()];
            for (at, text) in texts.iter().enumerate() {
                let decoded = [decoded_pointers(text), decoded_strings(text)];
                for (decoded, decoded_runs) in decoded.into_iter().flatten() {
                    scanned.push(decoded);
                    owner.push(at);
                    copies.push(Copy::Spans(decoded_runs));
                }
                if let Some(layers) = decoded_layers(text) {
                    for layer in layers.layers {
                        scanned.push(layer);
                        owner.push(at);
                        copies.push(Copy::Lines);
                    }
                    unsettled[at] = layers.unsettled;
                }
            }
            let (input, starts) = joined(&scanned);
            if input.is_empty() {
                return Ok(changed);
            }
            let found = self.stdin(input.as_bytes())?;
            if found.is_empty() {
                // The texts are final, so their unsettled lines go now.
                for (text, lines) in texts.iter_mut().zip(unsettled) {
                    if !lines.is_empty() {
                        *text = withheld_lines(text, &lines);
                        changed = true;
                    }
                }
                return Ok(changed);
            }
            changed = true;
            let lines = line_starts(&input);
            let mut cuts: Vec<Vec<(usize, usize)>> = vec![Vec::new(); texts.len()];
            // The first scan's cuts can change a line, so the second scan
            // decides which lines are unsettled.
            let mut withheld: Vec<Vec<usize>> = if round == 0 {
                vec![Vec::new(); texts.len()]
            } else {
                unsettled
            };
            for finding in &found {
                let (start, end) = span(&input, &lines, finding);
                for (((from, to), at), copy) in starts.iter().zip(&owner).zip(&copies) {
                    let (cut_start, cut_end) = (start.max(*from), end.min(*to));
                    if cut_start >= cut_end {
                        continue;
                    }
                    match copy {
                        Copy::Spans(runs) => {
                            cuts[*at].push(widened((cut_start - from, cut_end - from), runs));
                        }
                        // The first scan's cuts can take the key out of
                        // the line, so the second scan decides.
                        Copy::Lines if round == 0 => {}
                        Copy::Lines => {
                            let copy = &input[*from..*to];
                            let line = |at: usize| copy[..at].matches('\n').count();
                            let (first, last) = (line(cut_start - from), line(cut_end - from - 1));
                            withheld[*at].extend(first..=last);
                        }
                    }
                }
            }
            for ((text, cut), lines) in texts.iter_mut().zip(cuts).zip(withheld) {
                if !cut.is_empty() {
                    *text = if round == 0 {
                        cut_out(text, cut)
                    } else {
                        REDACTED.to_owned()
                    };
                } else if !lines.is_empty() {
                    *text = withheld_lines(text, &lines);
                }
            }
        }
        Ok(changed)
    }
}

/// `text` with each line whose index `lines` holds replaced by
/// [`WITHHELD`].
pub(super) fn withheld_lines(text: &str, lines: &[usize]) -> String {
    // A set, so each line takes the same time however many are withheld.
    let withheld: HashSet<usize> = lines.iter().copied().collect();
    let shown: Vec<&str> = (text.split('\n').enumerate())
        .map(|(at, line)| {
            if withheld.contains(&at) {
                WITHHELD
            } else {
                line
            }
        })
        .collect();
    let shown = shown.join("\n");
    checked(text, lines, &shown);
    shown
}

/// Checks `shown`, `text` with `lines` withheld, against the reference the
/// tests keep, when the reference's time, which grows with the product of
/// the two, is small.
#[cfg(test)]
fn checked(text: &str, lines: &[usize], shown: &str) {
    if lines.len().saturating_mul(text.len()) <= 1 << 24 {
        assert_eq!(shown, super::tests::old_withheld_lines(text, lines));
    }
}

/// A release build checks nothing here.
#[cfg(not(test))]
#[inline(always)]
fn checked(_: &str, _: &[usize], _: &str) {}

/// `cut` widened to cover each of `runs` it touches.
fn widened(cut: (usize, usize), runs: &[(usize, usize)]) -> (usize, usize) {
    runs.iter().fold(cut, |(start, end), (from, to)| {
        if start < *to && *from < end {
            (start.min(*from), end.max(*to))
        } else {
            (start, end)
        }
    })
}

/// `texts` as one input, each ending with a newline, and the byte range
/// each takes in it, without that newline.
pub(super) fn joined(texts: &[String]) -> (String, Vec<(usize, usize)>) {
    let mut input = String::new();
    let mut starts = Vec::with_capacity(texts.len());
    for text in texts {
        let from = input.len();
        input.push_str(text);
        starts.push((from, input.len()));
        if !text.is_empty() && !text.ends_with('\n') {
            input.push('\n');
        }
    }
    (input, starts)
}

/// The byte offset each line of `input` starts at.
pub(super) fn line_starts(input: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(input.match_indices('\n').map(|(at, _)| at + 1))
        .collect()
}

/// The byte range of `input` that `finding` covers, widened as
/// [`Gitleaks::redact`](super::Gitleaks::redact) says.
pub(super) fn span(input: &str, lines: &[usize], finding: &Reported) -> (usize, usize) {
    let line = |number: u64| {
        let at = usize::try_from(number.max(1) - 1).unwrap_or(usize::MAX);
        let start = lines.get(at).copied().unwrap_or(input.len());
        let end = (lines.get(at + 1)).map_or(input.len(), |next| next - 1);
        (start, end.max(start))
    };
    let column = |number: u64| usize::try_from(number).unwrap_or(usize::MAX);
    let (first, first_end) = line(finding.line);
    let (last, last_end) = line(finding.end_line.max(finding.line));
    // A column counts from 2, or from 1 on a fragment's first line, so the
    // start taken is the earlier of the two.
    let start = (first + column(finding.start_column).saturating_sub(2)).min(first_end);
    let backwards = finding.end_line <= finding.line && finding.end_column < finding.start_column;
    let end = if finding.end_column == 0 || backwards {
        last_end
    } else {
        last.saturating_add(column(finding.end_column))
            .min(last_end)
    };
    (start, end.max(start))
}

/// `text` with each of `cuts`, byte ranges, shown as `*`, each widened to
/// whole characters and overlapping ones joined.
pub(super) fn cut_out(text: &str, mut cuts: Vec<(usize, usize)>) -> String {
    cuts.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end) in cuts {
        let mut start = start.min(text.len());
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = end.min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        if end <= at {
            continue;
        }
        if start >= at {
            out.push_str(&text[at..start]);
            out.push_str(REDACTED);
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}
