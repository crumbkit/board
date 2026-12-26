//! Board's fixed names: text that a message prints as Board's own words,
//! which no caller gave and no run changes. crumbkit-test's message-value
//! rule reads a path in a message as a value that a field must carry, so
//! [`BoardReader`] takes each fixed name out of a message first, where it
//! stands as a whole word, and a name inside a longer path still counts.

/// Each fixed name, with why it is no value of the run.
const FIXED_NAMES: &[(&str, &str)] = &[
    (
        ".board/board.json",
        "the file at every board's root that makes a repository a board",
    ),
    (
        ".board/",
        "the folder of Board's own files at every board's root, which no plugin reaches",
    ),
    (
        "/effects/",
        "the folder of every board's pending effects, which no plugin reaches",
    ),
    (
        "/orders/",
        "the folder of every board's orders, which no plugin reaches",
    ),
    (
        "/repos/<name>",
        "foreign::folder's example of where a board mounts a repository",
    ),
];

/// Reports whether `next`, the character beside a name, with `far`, the one
/// beyond it, continue the name's word, as crumbkit-test's rule reads a
/// word: a letter, a digit, `_`, `-` or a path separator does, and a full
/// stop does when a letter or a digit follows it.
fn continues(next: Option<char>, far: Option<char>) -> bool {
    match next {
        Some('.') => far.is_some_and(char::is_alphanumeric),
        Some(c) => c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '\\'),
        None => false,
    }
}

/// `message` with each whole-word appearance of a fixed name replaced by a
/// space, the longest name first.
pub(super) fn without_fixed_names(message: &str) -> String {
    let mut names: Vec<&str> = FIXED_NAMES.iter().map(|(name, _)| *name).collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names
        .into_iter()
        .fold(message.to_owned(), |rest, name| without(&rest, name))
}

/// The starts of each whole-word appearance of `name` in `text`.
fn spans(text: &str, name: &str) -> Vec<usize> {
    (text.match_indices(name))
        .filter(|&(at, _)| {
            let mut before = text[..at].chars().rev();
            let mut after = text[at + name.len()..].chars();
            !continues(before.next(), before.next()) && !continues(after.next(), after.next())
        })
        .map(|(at, _)| at)
        .collect()
}

/// `text` with each whole-word appearance of `name` replaced by a space.
fn without(text: &str, name: &str) -> String {
    let mut rest = String::with_capacity(text.len());
    let mut from = 0;
    for at in spans(text, name) {
        rest.push_str(&text[from..at]);
        rest.push(' ');
        from = at + name.len();
    }
    rest.push_str(&text[from..]);
    rest
}

#[test]
fn a_fixed_name_goes_only_where_it_stands_as_a_whole_word() {
    assert_eq!(
        without_fixed_names("`.board/board.json` holds the board id 05h8"),
        "` ` holds the board id 05h8"
    );
    assert_eq!(
        without_fixed_names("it never reaches .board/, /effects/ or /orders/ (line 2)"),
        "it never reaches  ,   or   (line 2)"
    );
    for kept in [
        "\"/srv/.board/board.json\" could not be written",
        "no schema at .board/types/lr/note/v1.schema.json",
        "/effects/pending/a is refused",
    ] {
        assert_eq!(without_fixed_names(kept), kept);
    }
}

#[test]
fn every_fixed_name_stands_as_a_whole_word_in_some_pinned_message() {
    let pinned: Vec<String> = (super::parts::PARTS.iter())
        .map(|part| std::fs::read_to_string(format!("{}/outcomes.txt", part.goldens())).unwrap())
        .collect();
    for (name, why) in FIXED_NAMES {
        assert!(
            pinned.iter().any(|text| !spans(text, name).is_empty()),
            "no pinned message names the fixed name {name} ({why}), so the entry can go"
        );
    }
}
