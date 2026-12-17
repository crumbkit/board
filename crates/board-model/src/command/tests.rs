use super::{operand, plain, word};

#[test]
fn a_word_of_plain_characters_stays_bare() {
    for text in ["/tasks/a", "--author", "a=b", "50%", "x@y:z,w+v"] {
        assert_eq!(word(text).as_deref(), Some(text));
    }
}

#[test]
fn a_word_with_a_space_or_a_sign_stands_in_single_quotes() {
    let cases = [
        ("Jane's notes", r"'Jane'\''s notes'"),
        ("a b", "'a b'"),
        (r"C:\books", r"'C:'\\'books'"),
        ("'", r"\'"),
        ("$HOME", "'$HOME'"),
        ("=x", "'=x'"),
        ("%x", "'%x'"),
        ("", "''"),
        ("café", "'café'"),
    ];
    for (text, quoted) in cases {
        assert_eq!(word(text).as_deref(), Some(quoted), "{text}");
    }
}

#[test]
fn a_word_with_a_character_that_prints_as_an_escape_has_no_quoting() {
    for text in [
        "a\nb",
        "a\tb",
        "a\u{202e}b",
        "a\u{200d}b",
        "a\u{2028}b",
        "\u{7f}",
    ] {
        assert_eq!(word(text), None, "{text:?}");
    }
}

#[test]
fn a_word_holding_a_backtick_has_no_quoting() {
    for text in ["a`b", "`", "/notes/a`b`c"] {
        assert_eq!(word(text), None, "{text}");
        assert_eq!(operand(text), None, "{text}");
    }
}

#[test]
fn a_plain_path_holds_only_letters_digits_dots_dashes_underscores_and_slashes() {
    assert!(plain("/notes/a-b_c.d"));
    for text in ["/notes/a b", "-x", "/notes/a'b", "/notes/é", "/n/a*"] {
        assert!(!plain(text), "{text}");
    }
}

#[test]
fn an_operand_that_starts_with_a_dash_has_no_word_and_any_other_is_its_word() {
    for text in ["-x", "--all", "--help", "-", "--"] {
        assert_eq!(operand(text), None, "{text}");
    }
    for text in ["/work/-x", "a-b", "Jane's notes", "", "=x"] {
        assert_eq!(operand(text), word(text), "{text}");
    }
    assert_eq!(operand("a\nb"), None);
}
