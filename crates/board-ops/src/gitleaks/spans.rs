//! The byte spans [`Gitleaks::redact`](super::Gitleaks::redact) cuts:
//! the input it builds from many texts, where each line starts, the range
//! each finding covers, and the cutting itself.

use super::{
    Gitleaks, Halved, REDACTED, Reported, Unscanned, decoded_pointers, halved_escapes,
    spaced_escapes,
};

impl Gitleaks {
    /// [`Gitleaks::redact`] with one gitleaks process for all of `texts`.
    /// Each text that holds a JSON escape or an escape of Rust's debug
    /// form, such as `\n` or `\0`, is scanned a second time as
    /// [`spaced_escapes`] gives it, and a span found in that copy is cut
    /// from the text. Each text that holds `\u` escapes behind an escaped
    /// backslash is also scanned as
    /// [`halved_escapes`] gives it, and a span found in that copy cuts the
    /// bytes of the text it came from, each escape whole. Each text that
    /// holds a JSON pointer's `~1` or `~0` escapes is also scanned as
    /// [`decoded_pointers`] gives it, and a span found in one of its runs
    /// cuts the whole run.
    ///
    /// With `checked`, a second scan reads the result, and a text in which
    /// gitleaks still finds one is shown as `*` whole; without it, the
    /// caller scans the result again itself.
    pub(super) fn redact_together(
        &self,
        texts: &mut [String],
        checked: bool,
    ) -> Result<bool, Unscanned> {
        let mut changed = false;
        for round in 0..if checked { 2 } else { 1 } {
            let mut scanned: Vec<String> = texts.to_vec();
            let mut owner: Vec<usize> = (0..texts.len()).collect();
            let mut halves: Vec<Option<Halved>> = texts.iter().map(|_| None).collect();
            let mut runs: Vec<Vec<(usize, usize)>> = vec![Vec::new(); texts.len()];
            for (at, text) in texts.iter().enumerate() {
                if let Some(spaced) = spaced_escapes(text) {
                    scanned.push(spaced);
                    owner.push(at);
                    halves.push(None);
                    runs.push(Vec::new());
                }
                if let Some(halved) = halved_escapes(text) {
                    scanned.push(halved.text.clone());
                    owner.push(at);
                    halves.push(Some(halved));
                    runs.push(Vec::new());
                }
                if let Some((decoded, decoded_runs)) = decoded_pointers(text) {
                    scanned.push(decoded);
                    owner.push(at);
                    halves.push(None);
                    runs.push(decoded_runs);
                }
            }
            let (input, starts) = joined(&scanned);
            if input.is_empty() {
                return Ok(changed);
            }
            let found = self.stdin(input.as_bytes())?;
            if found.is_empty() {
                return Ok(changed);
            }
            changed = true;
            let lines = line_starts(&input);
            let mut cuts: Vec<Vec<(usize, usize)>> = vec![Vec::new(); texts.len()];
            for finding in &found {
                let (start, end) = span(&input, &lines, finding);
                let scanned = starts.iter().zip(&owner).zip(&halves).zip(&runs);
                for ((((from, to), at), halved), runs) in scanned {
                    let (cut_start, cut_end) = (start.max(*from), end.min(*to));
                    if cut_start < cut_end {
                        let cut = (cut_start - from, cut_end - from);
                        let cut = halved.as_ref().map_or(cut, |halved| halved.source(cut));
                        cuts[*at].push(widened(cut, runs));
                    }
                }
            }
            for (text, cut) in texts.iter_mut().zip(cuts) {
                if cut.is_empty() {
                    continue;
                }
                *text = if round == 0 {
                    cut_out(text, cut)
                } else {
                    REDACTED.to_owned()
                };
            }
        }
        Ok(changed)
    }
}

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
