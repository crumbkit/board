use proptest::prelude::*;

use super::*;

/// Asserts that `admitted` parses and that `refused`, its otherwise identical
/// twin, is refused as malformed for `reason`.
fn pair(admitted: &str, refused: &str, reason: Malformation) {
    let path: LogicalPath = admitted.parse().unwrap();
    assert_eq!(path.as_str(), admitted);
    let error = refused.parse::<LogicalPath>().unwrap_err();
    assert_eq!(error.code(), Code::PathMalformed);
    assert_eq!(
        error,
        PathError::Malformed {
            path: refused.to_owned(),
            reason,
        }
    );
}

fn segment_of(bytes: usize) -> String {
    "s".repeat(bytes)
}

#[test]
fn a_path_must_start_with_a_slash() {
    pair("/work/x", "work/x", Malformation::NotAbsolute);
    pair("/", "", Malformation::NotAbsolute);
}

#[test]
fn the_root_is_a_path_with_no_segments() {
    let root: LogicalPath = "/".parse().unwrap();
    assert_eq!(root.segments().count(), 0);
}

#[test]
fn a_paths_parent_is_the_directory_that_holds_it_and_the_roots_parent_is_the_root() {
    for (path, parent) in [("/work/board/x", "/work/board"), ("/work", "/"), ("/", "/")] {
        let path: LogicalPath = path.parse().unwrap();
        assert_eq!(path.parent().as_str(), parent, "{path}");
    }
}

#[test]
fn a_path_beneath_another_follows_it_and_the_root_adds_nothing() {
    let path = |text: &str| text.parse::<LogicalPath>().unwrap();
    for (route, inside, beneath) in [
        ("/vendor/m", "/tasks/a", "/vendor/m/tasks/a"),
        ("/vendor/m", "/", "/vendor/m"),
        ("/", "/tasks/a", "/tasks/a"),
        ("/", "/", "/"),
    ] {
        assert_eq!(path(route).beneath(&path(inside)).unwrap(), path(beneath));
    }
    let long = path(&format!("/{}", "a".repeat(MAX_SEGMENT_BYTES)));
    let mut deep = long.clone();
    while deep.as_str().len() + long.as_str().len() <= MAX_PATH_BYTES {
        deep = deep.beneath(&long).unwrap();
    }
    let joined = format!("{deep}{long}");
    let refused = deep.beneath(&long).unwrap_err();
    assert_eq!(refused, joined.parse::<LogicalPath>().unwrap_err());
}

#[test]
fn a_physical_path_is_logical_with_a_slash_before_it_and_without_a_final_json() {
    for (physical, logical) in [
        ("tasks/a.json", "/tasks/a"),
        ("notes/a.md", "/notes/a.md"),
        ("a.json/b", "/a.json/b"),
        ("", "/"),
    ] {
        assert_eq!(
            LogicalPath::of_physical(physical).unwrap().as_str(),
            logical
        );
    }
    let error = LogicalPath::of_physical("tasks//a.json").unwrap_err();
    assert!(
        matches!(
            error,
            PathError::Malformed {
                reason: Malformation::EmptySegment,
                ..
            }
        ),
        "{error:?}"
    );
}

#[test]
fn segments_come_back_in_order() {
    let path: LogicalPath = "/work/board/x".parse().unwrap();
    assert_eq!(path.segments().collect::<Vec<_>>(), ["work", "board", "x"]);
}

#[test]
fn a_segment_may_not_be_empty() {
    pair("/a/b", "/a//b", Malformation::EmptySegment);
    pair("/a", "/a/", Malformation::EmptySegment);
    pair("/a", "//a", Malformation::EmptySegment);
}

#[test]
fn a_segment_may_not_be_a_dot_or_two() {
    pair("/a/.b", "/a/.", Malformation::DotSegment);
    pair("/a/..b", "/a/..", Malformation::DotSegment);
    pair("/.../a", "/../a", Malformation::DotSegment);
}

#[test]
fn a_segment_holds_at_most_255_bytes() {
    let fits = format!("/{}", segment_of(255));
    let over = format!("/{}", segment_of(256));
    pair(&fits, &over, Malformation::SegmentTooLong { bytes: 256 });
}

#[test]
fn the_segment_limit_counts_bytes_not_characters() {
    // "€" is three bytes, so 85 of them fill a segment exactly.
    let fits = format!("/{}", "€".repeat(85));
    let over = format!("/{}", "€".repeat(86));
    pair(&fits, &over, Malformation::SegmentTooLong { bytes: 258 });
}

#[test]
fn a_path_holds_at_most_4096_bytes() {
    // Sixteen segments of 255 bytes, each with its slash, are 4,096 bytes.
    let fits = format!("/{}", segment_of(255)).repeat(16);
    assert_eq!(fits.len(), MAX_PATH_BYTES);
    let over = format!("{fits}x");
    pair(&fits, &over, Malformation::TooLong { bytes: 4097 });
}

#[test]
fn a_segment_may_not_hold_a_control_character() {
    for control in ['\0', '\t', '\n', '\u{7f}', '\u{85}'] {
        pair(
            "/a b",
            &format!("/a{control}b"),
            Malformation::HiddenCharacter { char: control },
        );
    }
}

#[test]
fn a_segment_may_not_hold_a_bidi_control_a_zero_width_character_or_a_separator() {
    let hidden = [
        '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{200b}', '\u{200f}', '\u{feff}',
        '\u{2028}', '\u{2029}', '\u{115f}', '\u{1160}', '\u{3164}', '\u{ffa0}',
    ];
    for char in hidden {
        pair(
            "/notes/café",
            &format!("/notes/caf{char}é"),
            Malformation::HiddenCharacter { char },
        );
    }
}

#[test]
fn a_segment_may_hold_a_zero_width_joiner_or_non_joiner_and_not_a_zero_width_space() {
    for name in ["/👨\u{200d}👩\u{200d}👧.md", "/می\u{200c}خواهم.md"] {
        assert_eq!(name.parse::<LogicalPath>().unwrap().as_str(), name);
    }
    pair(
        "/می\u{200c}خواهم.md",
        "/می\u{200b}خواهم.md",
        Malformation::HiddenCharacter { char: '\u{200b}' },
    );
}

#[test]
fn an_ascii_character_is_hidden_exactly_when_it_is_a_control_or_its_category_hides_it() {
    for char in '\0'..='\u{7f}' {
        let category = get_general_category(char);
        let hiding = matches!(
            category,
            GeneralCategory::Format
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        );
        assert_eq!(is_hidden(char), char.is_control() || hiding, "{char:?}");
    }
}

#[test]
fn escaping_shows_each_hidden_character_and_keeps_a_joiner() {
    assert_eq!(escaped("a\u{202e}b\u{3164}c"), "a\\u{202e}b\\u{3164}c");
    assert_eq!(escaped("👨\u{200d}👩 café"), "👨\u{200d}👩 café");
}

/// JSON text shows each character that `is_refused_in_a_name` names as a
/// `\u` escape, a surrogate pair above U+FFFF, and reads back to the same
/// value. Tab, line feed and carriage return stay, because JSON writes them
/// as escapes inside a string and as layout outside one.
#[test]
fn json_text_shows_every_hidden_character_as_an_escape_that_reads_back_to_the_same_value() {
    let hidden: String = (0..=u32::from(char::MAX))
        .filter_map(char::from_u32)
        .filter(|char| is_refused_in_a_name(*char))
        .collect();
    assert!(
        hidden.contains('\u{e0001}') && hidden.contains('\u{202e}') && hidden.contains('\u{fe0f}')
    );
    let value = serde_json::json!({"agent": format!("a{hidden}b"), "list": ["\u{7f}"]});
    let text = serde_json::to_string_pretty(&value).unwrap();
    let shown = json_shown(&text);
    assert!(
        !shown
            .chars()
            .any(|char| is_refused_in_a_name(char) && !matches!(char, '\t' | '\n' | '\r'))
    );
    assert!(
        shown.contains("\\u202e") && shown.contains("\\udb40\\udc01"),
        "{shown}"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&shown).unwrap(),
        value
    );
}

/// JSON text with no hidden character but layout is borrowed unchanged.
#[test]
fn json_text_without_a_hidden_character_is_borrowed_unchanged() {
    let text = "{\n\t\"agent\": \"\u{1f468} caf\u{e9}\"\r\n}";
    assert!(matches!(json_shown(text), std::borrow::Cow::Borrowed(same) if same == text));
}

/// JSON text shows each zero-width joiner and non-joiner as a `\u` escape,
/// though `is_hidden` admits them, and reads back to the same value.
#[test]
fn json_text_shows_a_zero_width_joiner_as_an_escape_that_reads_back_to_the_same_value() {
    let value = serde_json::json!({"agent": "\u{1f468}\u{200d}\u{1f469} \u{645}\u{200c}\u{646}"});
    let text = serde_json::to_string(&value).unwrap();
    let shown = json_shown(&text);
    assert!(!shown.contains(['\u{200c}', '\u{200d}']), "{shown}");
    assert!(
        shown.contains("\\u200d") && shown.contains("\\u200c"),
        "{shown}"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&shown).unwrap(),
        value
    );
}

/// JSON text shows each default-ignorable character, such as a variation
/// selector, as a `\u` escape that reads back to the same value, and keeps
/// white space as it is.
#[test]
fn json_text_shows_a_default_ignorable_character_as_an_escape_that_reads_back_to_the_same_value() {
    let value =
        serde_json::json!({"agent": "lead\u{34f}\u{180b}\u{fe0f}\u{e0100}\u{e0002} a\u{3000}b"});
    let text = serde_json::to_string(&value).unwrap();
    let shown = json_shown(&text);
    for escape in [
        "\\u034f",
        "\\u180b",
        "\\ufe0f",
        "\\udb40\\udd00",
        "\\udb40\\udc02",
    ] {
        assert!(shown.contains(escape), "{escape} {shown}");
    }
    assert!(shown.contains(" a\u{3000}b"), "{shown}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&shown).unwrap(),
        value
    );
}

/// The default-ignorable table holds exactly the characters that the regex
/// crate's `\p{Default_Ignorable_Code_Point}` matches, over every Unicode
/// scalar value.
#[test]
fn the_default_ignorable_table_is_the_unicode_property_over_every_character() {
    let property = regex::Regex::new(r"^\p{Default_Ignorable_Code_Point}$").unwrap();
    let differing: Vec<char> = (0..=u32::from(char::MAX))
        .filter_map(char::from_u32)
        .filter(|char| property.is_match(&char.to_string()) != is_default_ignorable(*char))
        .collect();
    assert_eq!(differing, Vec::<char>::new());
}

#[test]
fn a_hidden_character_is_named_by_its_code_point() {
    let error = "/notes/a\u{202e}b".parse::<LogicalPath>().unwrap_err();
    assert!(error.to_string().contains("U+202E"), "{error}");
    let error = "/notes/a\tb".parse::<LogicalPath>().unwrap_err();
    assert!(error.to_string().contains("U+0009"), "{error}");
}

#[test]
fn a_segment_may_hold_any_other_unicode() {
    for name in ["/naïve", "/日本語", "/emoji-🙂", "/a:b", "/A B", "/a\\b"] {
        assert_eq!(name.parse::<LogicalPath>().unwrap().as_str(), name);
    }
}

#[test]
fn the_message_names_the_path_and_the_rule() {
    let error = "/a//b".parse::<LogicalPath>().unwrap_err();
    assert_eq!(
        error.to_string(),
        r#"logical path "/a//b" is malformed: it has an empty segment"#
    );
}

#[test]
fn deserializing_enforces_the_same_rules_as_parsing() {
    let path: LogicalPath = serde_json::from_str(r#""/work/x""#).unwrap();
    assert_eq!(path.as_str(), "/work/x");
    let error = serde_json::from_str::<LogicalPath>(r#""work/x""#).unwrap_err();
    assert!(
        error.to_string().contains("does not start with /"),
        "{error}"
    );
}

#[test]
fn a_path_serializes_as_its_string() {
    let path: LogicalPath = "/work/x".parse().unwrap();
    assert_eq!(serde_json::to_string(&path).unwrap(), r#""/work/x""#);
}

/// `text` read from `from`, and the refusal of its otherwise identical twin
/// as malformed for `reason`.
fn joined(from: &str, text: &str, expected: &str, twin: &str, reason: Malformation) {
    let from: LogicalPath = from.parse().unwrap();
    assert_eq!(from.join(text).unwrap().as_str(), expected);
    let error = from.join(twin).unwrap_err();
    assert_eq!(error.code(), Code::PathMalformed);
    assert!(
        matches!(error, PathError::Malformed { reason: got, .. } if got == reason),
        "{error}"
    );
}

#[test]
fn a_dot_is_the_path_joined_to_and_a_dot_dot_is_refused_as_a_dot_segment() {
    joined(
        "/repos/lib",
        ".",
        "/repos/lib",
        "..",
        Malformation::DotSegment,
    );
    joined("/", ".", "/", "..", Malformation::DotSegment);
    joined(
        "/repos/lib",
        "./x",
        "/repos/lib/x",
        "../x",
        Malformation::DotSegment,
    );
    joined("/", "./x", "/x", "./../x", Malformation::DotSegment);
    joined("/repos", "./.", "/repos", "./..", Malformation::DotSegment);
}

#[test]
fn a_relative_path_continues_the_path_joined_to_and_an_absolute_one_replaces_it() {
    joined(
        "/repos/lib",
        "docs/a.md",
        "/repos/lib/docs/a.md",
        "docs//a.md",
        Malformation::EmptySegment,
    );
    joined(
        "/",
        "docs/a.md",
        "/docs/a.md",
        "docs/./a.md",
        Malformation::DotSegment,
    );
    joined(
        "/repos/lib",
        "/docs",
        "/docs",
        "/docs/./a",
        Malformation::DotSegment,
    );
    joined(
        "/repos/lib",
        "./",
        "/repos/lib",
        "",
        Malformation::NotAbsolute,
    );
}

#[test]
fn one_trailing_slash_on_a_path_is_dropped_and_two_are_an_empty_segment() {
    joined(
        "/repos",
        "lib/",
        "/repos/lib",
        "lib//",
        Malformation::EmptySegment,
    );
    joined("/", "./lib/", "/lib", "/lib//", Malformation::EmptySegment);
    joined(
        "/repos",
        "/tasks/",
        "/tasks",
        "/tasks//",
        Malformation::EmptySegment,
    );
    joined("/repos", "/", "/", "//", Malformation::EmptySegment);
}

/// A segment that keeps every rule: no `/`, no hidden character, not `.` or
/// `..`, and short enough that sixteen of them fit in one path.
fn segment() -> impl Strategy<Value = String> {
    "[^/\\p{Cc}\\p{Cf}\\p{Zl}\\p{Zp}]{1,64}".prop_filter("dot or hidden", |segment| {
        segment != "." && segment != ".." && !segment.chars().any(is_hidden)
    })
}

proptest! {
    #[test]
    fn a_path_beneath_another_is_the_two_joined_and_parsed(
        route in proptest::collection::vec(segment(), 0..40),
        inside in proptest::collection::vec(segment(), 0..40),
    ) {
        let path = |segments: &[String]| format!("/{}", segments.join("/"));
        let (route, inside) = (path(&route), path(&inside));
        let joined = match (route.as_str(), inside.as_str()) {
            ("/", inside) => inside.to_owned(),
            (route, "/") => route.to_owned(),
            (route, inside) => format!("{route}{inside}"),
        };
        let (route, inside) = (route.parse::<LogicalPath>(), inside.parse::<LogicalPath>());
        if let (Ok(route), Ok(inside)) = (route, inside) {
            prop_assert_eq!(route.beneath(&inside), joined.parse::<LogicalPath>());
        }
    }

    #[test]
    fn a_valid_path_round_trips_through_its_display(
        segments in proptest::collection::vec(segment(), 0..16),
    ) {
        let text = format!("/{}", segments.join("/"));
        prop_assume!(text.len() <= MAX_PATH_BYTES);
        let path: LogicalPath = text.parse().unwrap();
        prop_assert_eq!(path.segments().collect::<Vec<_>>(), segments.iter().map(String::as_str).collect::<Vec<_>>());
        let again: LogicalPath = path.to_string().parse().unwrap();
        prop_assert_eq!(again, path);
    }

    #[test]
    fn a_prefix_is_the_path_of_its_first_segments(
        segments in proptest::collection::vec(segment(), 0..16),
        depth in 0usize..20,
    ) {
        let text = format!("/{}", segments.join("/"));
        prop_assume!(text.len() <= MAX_PATH_BYTES);
        let path: LogicalPath = text.parse().unwrap();
        let kept = &segments[..depth.min(segments.len())];
        let expected: LogicalPath = format!("/{}", kept.join("/")).parse().unwrap();
        prop_assert_eq!(path.prefix(depth), expected);
    }

    #[test]
    fn a_relative_path_joins_as_the_absolute_path_beneath_it(
        from in proptest::collection::vec(segment(), 0..4),
        rest in proptest::collection::vec(segment(), 1..4),
    ) {
        let from: LogicalPath = format!("/{}", from.join("/")).parse().unwrap();
        let rest = rest.join("/");
        let absolute = format!("{}/{rest}", from.as_str().trim_end_matches('/'));
        for text in [rest.clone(), format!("./{rest}"), absolute.clone()] {
            prop_assert_eq!(String::from(from.join(&text).unwrap()), absolute.clone());
        }
    }

    #[test]
    fn an_admitted_path_is_its_segments_and_a_refusal_names_the_input(
        text in "(/|[^/]{0,4}|\\PC{0,4}|\\p{Cc}|\\.){0,12}",
    ) {
        match text.parse::<LogicalPath>() {
            Ok(path) => {
                let rebuilt = format!("/{}", path.segments().collect::<Vec<_>>().join("/"));
                prop_assert_eq!(rebuilt, text);
            }
            Err(PathError::Malformed { path, .. }) => prop_assert_eq!(path, text),
        }
    }
}

#[test]
fn bolero_any_text_is_admitted_exactly_or_refused_as_malformed() {
    bolero::check!().for_each(|bytes: &[u8]| {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return;
        };
        match text.parse::<LogicalPath>() {
            Ok(path) => {
                assert_eq!(path.as_str(), text);
                assert_eq!(path.to_string().parse::<LogicalPath>().unwrap(), path);
            }
            Err(error) => assert_eq!(error.code(), Code::PathMalformed),
        }
    });
}
