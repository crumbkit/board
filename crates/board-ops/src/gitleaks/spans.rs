//! The byte spans [`Gitleaks::redact`](super::Gitleaks::redact) cuts:
//! the input it builds from many texts, where each line starts, the range
//! each finding covers, and the cutting itself.

use super::{Gitleaks, REDACTED, Reported, Unscanned};

impl Gitleaks {
    /// [`Gitleaks::redact`] with one gitleaks process for all of `texts`.
    pub(super) fn redact_together(&self, texts: &mut [String]) -> Result<bool, Unscanned> {
        let mut changed = false;
        for round in 0..2 {
            let (input, starts) = joined(texts);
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
                for (at, (from, to)) in starts.iter().enumerate() {
                    let (cut_start, cut_end) = (start.max(*from), end.min(*to));
                    if cut_start < cut_end {
                        cuts[at].push((cut_start - from, cut_end - from));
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

    /// `text` as the owner's approval of a credential shows it: each span
    /// gitleaks finds a credential in, cut through the same windows and
    /// spans as [`Gitleaks::redact`](super::Gitleaks::redact), shown as
    /// `[redacted: <rule>]`. `None` when gitleaks skips the text, or still
    /// finds a credential once it is cut, since the approval then cannot
    /// show it.
    pub fn redact_for_approval(&self, text: &str) -> Result<Option<String>, Unscanned> {
        let (input, starts) = joined(&[text.to_owned()]);
        if input.is_empty() {
            return Ok(Some(String::new()));
        }
        let found = match self.stdin(input.as_bytes()) {
            Err(Unscanned::Skipped) => return Ok(None),
            found => found?,
        };
        let (from, to) = starts[0];
        let lines = line_starts(&input);
        let cuts = (found.iter()).filter_map(|finding| {
            let (start, end) = span(&input, &lines, finding);
            let (start, end) = (start.max(from), end.min(to));
            (start < end).then(|| {
                (
                    start - from,
                    end - from,
                    format!("[redacted: {}]", finding.rule),
                )
            })
        });
        let shown = cut_marked(text, cuts.collect());
        let (checked, _) = joined(std::slice::from_ref(&shown));
        match self.stdin(checked.as_bytes()) {
            Err(Unscanned::Skipped) => Ok(None),
            found => Ok(found?.is_empty().then_some(shown)),
        }
    }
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
pub(super) fn cut_out(text: &str, cuts: Vec<(usize, usize)>) -> String {
    let marked = (cuts.into_iter()).map(|(start, end)| (start, end, REDACTED.to_owned()));
    cut_marked(text, marked.collect())
}

/// `text` with each of `cuts`, byte ranges, shown as its mark, each widened
/// to whole characters and overlapping ones joined under the first's mark.
fn cut_marked(text: &str, mut cuts: Vec<(usize, usize, String)>) -> String {
    cuts.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end, mark) in cuts {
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
            out.push_str(&mark);
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}
