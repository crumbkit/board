//! Which paths a text names whole, as the owner checks read an option or a
//! decision: a path not joined to the text beside it.

/// Whether `text` names `path` whole, and not as part of a longer path: a
/// `#` after it joins it, as a fragment does, and so does a `?` or a `.`
/// before a letter or digit, as a query or an extension does. A `.` that
/// ends a sentence does not join.
pub(crate) fn names_whole(text: &str, path: &str) -> bool {
    (text.match_indices(path))
        .any(|(at, _)| starts_whole(&text[..at]) && ends_whole(&text[at + path.len()..]))
}

/// A character that joins a path to the text beside it.
fn joined(next: char) -> bool {
    next.is_alphanumeric() || "-_/".contains(next)
}

/// Whether a path that follows `before` starts there, as [`names_whole`]
/// reads it.
fn starts_whole(before: &str) -> bool {
    !before.ends_with(joined)
}

/// Whether a path followed by `after` ends there, as [`names_whole`] reads
/// it.
fn ends_whole(after: &str) -> bool {
    let longer = after
        .strip_prefix(['?', '.'])
        .is_some_and(|rest| rest.starts_with(char::is_alphanumeric));
    !after.starts_with(joined) && !after.starts_with('#') && !longer
}
