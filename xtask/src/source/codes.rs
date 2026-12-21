//! Board's codes are spelled once (STANDARDS.md 4): no production string
//! literal outside `crates/board-model/src/code.rs` is a whole
//! `board::<area>::<reason>` code. Other code names a `Code` variant.

use crate::files::{self, FilesError, Root};
use crate::report::{Check, CheckKind, Limit, Part};

/// The one file that spells Board's codes.
const SPELLED_IN: &str = "crates/board-model/src/code.rs";

pub(crate) fn check(root: &Root) -> Result<Check, FilesError> {
    let mut parts = Vec::new();
    for path in root.rust_sources()? {
        let relative = root.relative(&path);
        if super::is_test(relative) || relative == std::path::Path::new(SPELLED_IN) {
            continue;
        }
        let count = literals(&files::read(&path)?);
        if count > 0 {
            parts.push(Part::new(root.display(&path), count));
        }
    }
    Ok(Check::total(
        CheckKind::CodeLiteral,
        Limit::AtMost(0),
        parts,
    ))
}

/// The number of string literals in `text` whose whole text is a Board
/// code, outside comment lines and before an inline test module. Clippy's
/// `items_after_test_module` keeps such a module last in its file.
pub(crate) fn literals(text: &str) -> usize {
    let mut count = 0;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if trimmed == "#[cfg(test)]"
            && lines.peek().is_some_and(|next| {
                let next = next.trim();
                next.starts_with("mod ") && next.ends_with('{')
            })
        {
            break;
        }
        if trimmed.starts_with("//") {
            continue;
        }
        count += codes_in(line);
    }
    count
}

/// The literals on one line that open with an unescaped quote, spell
/// `board::<area>::<reason>`, and close with a quote.
fn codes_in(line: &str) -> usize {
    line.match_indices("\"board::")
        .filter(|(at, _)| !line[..*at].ends_with('\\'))
        .filter(|(at, _)| {
            let rest = &line[at + "\"board::".len()..];
            rest.split_once('"').is_some_and(|(code, _)| {
                let mut segments = code.split("::");
                matches!(
                    (segments.next(), segments.next(), segments.next()),
                    (Some(area), Some(reason), None) if is_segment(area) && is_segment(reason)
                )
            })
        })
        .count()
}

fn is_segment(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

#[cfg(test)]
mod tests;
