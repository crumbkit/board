//! A pattern rule's matcher, which `evaluate` applies to parts of text and
//! `check` to the files a rule covers: the expressions of a pattern file,
//! their matches with the line each starts on, and the lines of a Markdown
//! file that lie inside a fenced code block.

use std::borrow::Cow;

use board_ops::PluginError;
use board_plugin::shape::Open;
use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value};

use crate::records::{Pattern, Quote};

/// The matches a result shows; the rest are counted, so output stays
/// bounded.
pub(crate) const SHOWN: usize = 20;

/// A pattern file's expressions, each with the line it was read from.
pub(crate) type Expressions = Vec<(String, Regex)>;

/// One non-empty match: what matched, the line it starts on, and the
/// expression when the rule shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) text: String,
    pub(crate) line: usize,
    pub(crate) pattern: Option<String>,
}

/// Whether a rule's findings name the expression that matched.
pub(crate) fn shown(rule: &Pattern) -> bool {
    rule.quote == Open::Known(Quote::Pattern)
}

/// The expressions in `source`, the bytes of the pattern file `rule` names,
/// one per line, blank lines skipped, compiled once with `^` and `$`
/// matching at each line.
///
/// An invalid one is `rules::pattern::invalid`. With `quote` `match-only`
/// the error names the line and, for a syntax error, the column of the
/// fault, and nothing the expression holds, since the parser's own message
/// can quote part of it.
pub(crate) fn expressions(
    control: &str,
    rule: &Pattern,
    source: &[u8],
) -> Result<Expressions, PluginError> {
    let numbered = numbered(control, &rule.file, shown(rule), source)?;
    Ok((numbered.into_iter())
        .map(|(_, line, expression)| (line, expression))
        .collect())
}

/// The expressions in `source`, the bytes of the pattern file `file`, as
/// [`expressions`] reads them, each with the number of the line it was read
/// from, from 1; an invalid one quotes its line and the parser's message
/// only when `quoted`. A contains rule never quotes.
pub(crate) fn numbered(
    control: &str,
    file: &str,
    quoted: bool,
    source: &[u8],
) -> Result<Vec<(usize, String, Regex)>, PluginError> {
    let text = String::from_utf8_lossy(source);
    let mut expressions = Vec::new();
    for (number, line) in (1..).zip(text.lines()) {
        if line.trim().is_empty() {
            continue;
        }
        let checked = regex_syntax::ParserBuilder::new()
            .multi_line(true)
            .build()
            .parse(line);
        let fault = match checked {
            Ok(_) => match RegexBuilder::new(line).multi_line(true).build() {
                Ok(expression) => {
                    expressions.push((number, line.to_owned(), expression));
                    continue;
                }
                // Past the parser only a size limit is left, which names no column.
                Err(error) => (None, error.to_string()),
            },
            Err(error) => syntax(&error),
        };
        return Err(invalid(control, file, number, quoted, line, fault));
    }
    Ok(expressions)
}

/// The column of a syntax error and the parser's message for it, which
/// may quote the expression.
fn syntax(error: &regex_syntax::Error) -> (Option<usize>, String) {
    match error {
        regex_syntax::Error::Parse(error) => {
            (Some(error.span().start.column), error.kind().to_string())
        }
        regex_syntax::Error::Translate(error) => {
            (Some(error.span().start.column), error.kind().to_string())
        }
        other => (None, other.to_string()),
    }
}

/// The first `SHOWN` non-empty matches in `text` of the expressions, with
/// the line each starts on and the expression if `shown`, ordered by line,
/// and how many there are in all.
pub(crate) fn matches(expressions: &Expressions, shown: bool, text: &str) -> (Vec<Found>, usize) {
    let (mut hits, scanned) = hits(expressions, text);
    debug_assert!(scanned <= text.len() * expressions.len());
    // Stable, so matches on one line keep the expressions' order.
    hits.sort_by_key(|hit| hit.line);
    let found = (hits.iter().take(SHOWN))
        .map(|hit| Found {
            text: text[hit.start..hit.end].to_owned(),
            line: hit.line,
            pattern: shown.then(|| expressions[hit.expression].0.clone()),
        })
        .collect();
    (found, hits.len())
}

/// Where a non-empty match lies in a text.
struct Hit {
    line: usize,
    expression: usize,
    start: usize,
    end: usize,
}

/// Whether `c` breaks a line, as Python's `str.splitlines` reads it, which
/// a model may read as a line break too.
fn is_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r'
            | '\u{b}'
            | '\u{c}'
            | '\u{1c}'
            | '\u{1d}'
            | '\u{1e}'
            | '\u{85}'
            | '\u{2028}'
            | '\u{2029}'
    )
}

/// Each line of `text` with the break that ends it, split at each line
/// break, `\r\n` counting as one, without a last empty line after a final
/// break.
fn split(text: &str) -> Vec<(&str, &str)> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if !is_break(c) {
            continue;
        }
        let mut end = at + c.len_utf8();
        if c == '\r' && chars.peek().is_some_and(|(_, next)| *next == '\n') {
            chars.next();
            end += 1;
        }
        lines.push((&text[start..at], &text[at..end]));
        start = end;
    }
    if start < text.len() {
        lines.push((&text[start..], ""));
    }
    lines
}

/// The lines of `text`, split at each line break, `\r\n` counting as one,
/// without a last empty line after a final break.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    split(text).into_iter().map(|(line, _)| line).collect()
}

/// How many line breaks lie between byte `from` and byte `to` of `text`, as
/// [`lines`] counts them: a `\n` just after a `\r` is part of its break.
fn breaks(text: &str, from: usize, to: usize) -> usize {
    (text[from..to].char_indices())
        .filter(|&(at, c)| {
            let at = from + at;
            is_break(c) && !(c == '\n' && at > 0 && text.as_bytes()[at - 1] == b'\r')
        })
        .count()
}

/// Each expression's non-empty matches in `text`, in order, and how many
/// bytes Board scanned to number their lines: each expression's matches come
/// in increasing order, so the line count runs on from the last match and
/// scans no byte twice for one expression.
fn hits(expressions: &Expressions, text: &str) -> (Vec<Hit>, usize) {
    let mut hits = Vec::new();
    let mut scanned = 0;
    for (index, (_, expression)) in expressions.iter().enumerate() {
        let (mut at, mut line) = (0, 1);
        for matched in expression.find_iter(text) {
            if matched.is_empty() {
                continue;
            }
            scanned += matched.start() - at;
            line += breaks(text, at, matched.start());
            at = matched.start();
            hits.push(Hit {
                line,
                expression: index,
                start: matched.start(),
                end: matched.end(),
            });
        }
    }
    (hits, scanned)
}

/// How many leading bytes [`is_binary`] looks at: 8 KB.
const SNIFFED: usize = 8 * 1024;

/// Whether `data` holds a NUL byte in its first 8 KB, so it is read as
/// binary and matched by nothing.
pub(crate) fn is_binary(data: &[u8]) -> bool {
    data[..data.len().min(SNIFFED)].contains(&0)
}

/// `text` with each line inside a fenced code block emptied, its fence
/// lines included, and every line break kept, so a match in what is left
/// starts on the line it starts on in `text`.
///
/// A fence is a line of at least three backticks or tildes, indented by at
/// most three spaces; a backtick fence's info string holds no backtick, so
/// a line such as ```` ```a``` ```` is inline code. It closes at a line of
/// the same character, at least as long, with only whitespace after; a fence
/// left open runs to the end of the text. This reads only top-level
/// fences, as `CommonMark`'s fenced code blocks define them: a fence inside
/// a block quote or a list item, and an indented code block, are read as
/// prose. Once a rule needs those, a `CommonMark` parser such as
/// pulldown-cmark, with its source ranges, replaces this function.
pub(crate) fn unfenced(text: &str) -> Cow<'_, str> {
    let mut open: Option<(char, usize)> = None;
    let mut kept = String::with_capacity(text.len());
    let mut changed = false;
    for (line, end) in split(text) {
        let fenced = match open {
            None => {
                open = opening(line);
                open.is_some()
            }
            Some(fence) => {
                if closes(line, fence) {
                    open = None;
                }
                true
            }
        };
        if fenced {
            changed = true;
        } else {
            kept.push_str(line);
        }
        kept.push_str(end);
    }
    if changed {
        Cow::Owned(kept)
    } else {
        Cow::Borrowed(text)
    }
}

/// The fence character, the length of its run, and what follows the run,
/// when `line` starts with a run of three or more backticks or tildes
/// indented by at most three spaces.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return None;
    }
    let c = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let after = rest.trim_start_matches(c);
    let run = rest.len() - after.len();
    (run >= 3).then_some((c, run, after))
}

/// The fence `line` opens, if it opens one.
fn opening(line: &str) -> Option<(char, usize)> {
    let (c, run, info) = fence(line)?;
    (c != '`' || !info.contains('`')).then_some((c, run))
}

/// Whether `line` closes the fence `open`.
fn closes(line: &str, (c, run): (char, usize)) -> bool {
    fence(line).is_some_and(|(found, length, after)| {
        found == c && length >= run && after.trim().is_empty()
    })
}

/// `rules::checker::unreadable`: the pattern file or rubric `file` that
/// `control` names cannot be read, for Board's `code`.
pub(crate) fn unreadable(control: &str, file: &str, code: &str) -> PluginError {
    PluginError {
        code: "rules::checker::unreadable".to_owned(),
        message: format!(
            "{control} names {file} in its rule, which Board cannot read as a file ({code}); write \
             the file, or change the control's rule"
        ),
        fields: Map::from_iter([
            ("rule".to_owned(), Value::from(control)),
            ("file".to_owned(), Value::from(file)),
            ("code".to_owned(), Value::from(code)),
        ]),
        hint: None,
    }
}

/// `rules::pattern::invalid` for line `number` of `file`. Only with
/// `quote` `pattern` does it quote the line and the parser's message.
fn invalid(
    control: &str,
    file: &str,
    number: usize,
    quoted: bool,
    line: &str,
    (column, why): (Option<usize>, String),
) -> PluginError {
    let detail = match (quoted, column) {
        (true, _) => format!(" ({line:?}): {why}"),
        (false, Some(column)) => format!(" at column {column}"),
        (false, None) => String::new(),
    };
    PluginError {
        code: "rules::pattern::invalid".to_owned(),
        message: format!(
            "line {number} of {file}, which {control} names, is not a valid regular expression\
             {detail}; fix that line"
        ),
        fields: Map::from_iter([
            ("rule".to_owned(), Value::from(control)),
            ("file".to_owned(), Value::from(file)),
            ("line".to_owned(), Value::from(number)),
        ]),
        hint: None,
    }
}

#[cfg(test)]
mod tests;
