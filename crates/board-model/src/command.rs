//! The words of a command that Board prints for a person or an agent to run,
//! such as one in a hint: each value is quoted, so a shell reads it back as
//! one word.

use std::borrow::Cow;

use unicode_general_category::{GeneralCategory, get_general_category};

#[cfg(test)]
mod tests;

/// The characters that stand outside the quoted parts of a word, each after a
/// backslash.
const OUTSIDE: [char; 2] = ['\'', '\\'];

/// Returns `text` as sh, bash, zsh and fish each read it back as one word, or
/// `None` when `text` holds a control character, a format character, or the
/// line or paragraph separator U+2028 or U+2029. crumbkit prints such a
/// character as its escape, so a command that held it would not run as
/// printed; a hint then says the step in words. `None` also when `text`
/// holds a backtick: Board prints each command between backticks, and a
/// backtick in the value would end that code span early, so the span a
/// reader copies would not be the whole command.
///
/// The quoting is crumbkit's `help::quote`: `text` stays bare when it holds
/// only ASCII letters, digits and `-_./:,=+@%` and starts with neither `=`
/// nor `%`, and otherwise stands between single quotes, with each `'` and
/// `\` outside them as `\'` and `\\`. An empty text is `''`. board-model
/// keeps its own copy because crumbkit brings clap, and board-cli's tests
/// check that the two agree.
///
/// A value given to a flag prints as `--flag=<word>`, so a value that starts
/// with `-` is never read as a flag. A Board path starts with `/` and a blob
/// is hex, so either may follow its flag after a space. A value that stands
/// as an operand goes through [`operand`].
///
/// ```
/// use board_model::command::word;
///
/// assert_eq!(word("/tasks/a").as_deref(), Some("/tasks/a"));
/// assert_eq!(word("Jane's notes").as_deref(), Some(r"'Jane'\''s notes'"));
/// assert_eq!(word("a\nb"), None);
/// assert_eq!(word("a`b"), None);
/// ```
pub fn word(text: &str) -> Option<Cow<'_, str>> {
    if text.chars().any(|c| c == '`' || escaped(c)) {
        return None;
    }
    Some(quote(text))
}

/// Returns `text` as one word, as [`word`] does, for a place in a command
/// where the program takes an operand, such as `board mount add <path>
/// <repo>`; `None` also when `text` starts with `-`, which the program would
/// read as an option. A hint then says the step in words.
///
/// ```
/// use board_model::command::operand;
///
/// assert_eq!(operand("../lib").as_deref(), Some("../lib"));
/// assert_eq!(operand("--all"), None);
/// ```
pub fn operand(text: &str) -> Option<Cow<'_, str>> {
    if text.starts_with('-') {
        return None;
    }
    word(text)
}

/// Reports whether `text` is a path that every shell reads as written and
/// that no masking could have shortened: it holds only ASCII letters and
/// digits, `.`, `_`, `-` and `/`, and does not start with `-`. A put warning
/// and the task it files name a command only for such a path (see
/// `board_ops::put`).
pub fn plain(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-/".contains(c);
    !text.starts_with('-') && text.chars().all(plain)
}

/// Reports whether crumbkit prints `character` as its escape: a control
/// character (Cc), a format character (Cf), or U+2028 or U+2029.
pub fn escaped(character: char) -> bool {
    if character.is_ascii() {
        return character.is_ascii_control();
    }
    character.is_control()
        || matches!(character, '\u{2028}' | '\u{2029}')
        || get_general_category(character) == GeneralCategory::Format
}

/// `text` quoted as [`word`] says, whatever characters it holds.
fn quote(text: &str) -> Cow<'_, str> {
    if text.is_empty() {
        return Cow::Borrowed("''");
    }
    // zsh and fish change a bare word that starts with `=` or `%`, so a
    // word that starts with either sign is quoted.
    let bare = !text.starts_with(['=', '%'])
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:,=+@%".contains(c));
    if bare {
        return Cow::Borrowed(text);
    }
    let mut quoted = String::with_capacity(text.len() + 2);
    for part in text.split_inclusive(OUTSIDE) {
        let inside = part.trim_end_matches(OUTSIDE);
        if !inside.is_empty() {
            quoted.push('\'');
            quoted.push_str(inside);
            quoted.push('\'');
        }
        let sign = &part[inside.len()..];
        if !sign.is_empty() {
            quoted.push('\\');
            quoted.push_str(sign);
        }
    }
    Cow::Owned(quoted)
}
