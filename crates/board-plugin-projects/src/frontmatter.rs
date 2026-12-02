//! The Markdown text the write calls read and write: a record's body after
//! its frontmatter, a new record's text, and a record with some top-level
//! keys of its frontmatter set or removed and every other byte kept.
//!
//! These read lines, never YAML. Board's frontmatter reader is
//! `pub(crate)` in board-model, so this module keeps a copy of how it
//! finds the block: a first line `---` and the next line `---` or `...`.
//! It handles the frontmatter Board and its plugins write, one `key:` line
//! per top-level key with any value on that line or on lines indented or
//! starting with `- ` below it. It misses YAML that puts a top-level key
//! anywhere else, such as a flow mapping across lines that start at the
//! margin. Once board-model makes its reader public, or a second plugin
//! needs a frontmatter editor, both move to that reader.

use serde_json::Value;

/// The Markdown after a record's frontmatter, or the whole text when it
/// has none.
pub(crate) fn body(text: &str) -> String {
    match split(text) {
        Some((_, _, body)) => body.to_owned(),
        None if opens(text) => String::new(),
        None => text.to_owned(),
    }
}

/// Whether `text` opens a frontmatter block.
fn opens(text: &str) -> bool {
    let unmarked = text.strip_prefix('\u{feff}').unwrap_or(text);
    unmarked.starts_with("---\n") || unmarked.starts_with("---\r\n")
}

/// `text` split into its first line, its frontmatter's lines and what
/// follows its closing line, or none without a closed block.
fn split(text: &str) -> Option<(&str, &str, &str)> {
    let unmarked = text.strip_prefix('\u{feff}').unwrap_or(text);
    let opening = if unmarked.starts_with("---\r\n") {
        5
    } else if unmarked.starts_with("---\n") {
        4
    } else {
        return None;
    };
    let start = text.len() - unmarked.len() + opening;
    let rest = &text[start..];
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if matches!(line.trim_end_matches(['\r', '\n']), "---" | "...") {
            return Some((&text[..start], &rest[..at], &rest[at + line.len()..]));
        }
        at += line.len();
    }
    None
}

/// A Markdown record: each of `fields` as a `key: <JSON>` line, which is
/// YAML, then `body`.
pub(crate) fn record(fields: &[(&str, Value)], body: &str) -> String {
    let mut text = "---\n".to_owned();
    for (key, value) in fields {
        text.extend([*key, ": ", value.to_string().as_str(), "\n"]);
    }
    text.push_str("---\n");
    text.push_str(body);
    text
}

/// `text` with each of `values` set as one `key: <JSON>` line, or removed
/// when its value is none, and every other byte kept. A key the
/// frontmatter lacks is added after its last line. None when `text` has
/// no closed frontmatter block.
pub(crate) fn with_keys(text: &str, values: &[(&str, Option<Value>)]) -> Option<String> {
    let (opening, block, after) = split(text)?;
    let closing_at = opening.len() + block.len();
    let closing = &text[closing_at..text.len() - after.len()];
    let newline = if closing.ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines: Vec<String> = block.split_inclusive('\n').map(str::to_owned).collect();
    let mut added = String::new();
    for (key, value) in values {
        let line = value
            .as_ref()
            .map(|value| format!("{key}: {value}{newline}"));
        match (lines.iter()).position(|line| keyed(line, key)) {
            Some(at) => {
                let mut end = at + 1;
                while end < lines.len() && continued(&lines[end]) {
                    end += 1;
                }
                lines.splice(at..end, line);
            }
            None => added.extend(line),
        }
    }
    Some(format!(
        "{opening}{}{added}{closing}{after}",
        lines.concat()
    ))
}

/// Whether `line` opens the top-level key `key`.
fn keyed(line: &str, key: &str) -> bool {
    let quoted = [
        format!("{key}:"),
        format!("\"{key}\":"),
        format!("'{key}':"),
    ];
    quoted
        .iter()
        .any(|opening| line.starts_with(opening.as_str()))
}

/// Whether `line` carries on the value of the key above it: an indented
/// line or a block sequence item at the margin.
fn continued(line: &str) -> bool {
    line.starts_with([' ', '\t']) || line.starts_with("- ")
}

#[cfg(test)]
mod tests;
