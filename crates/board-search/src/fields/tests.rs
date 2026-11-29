use super::{FIELDS, Reading, TYPES, check, read, short_type, unknown_person};
use crate::error::ErrorCode;
use crate::parse::parse;
use crate::query::{Field, Span, Value};

#[test]
fn each_short_type_but_doc_names_a_prefix_that_ends_at_a_version_segment() {
    for short in TYPES {
        assert_eq!(short_type(short.name), Some(*short));
        let Some(prefix) = short.prefix else {
            assert_eq!(short.name, "doc");
            continue;
        };
        let segments: Vec<&str> = prefix.split('/').collect();
        assert_eq!(segments.len(), 3, "{prefix}");
        assert_eq!(segments[2], "", "{prefix}");
    }
    assert_eq!(TYPES.len(), 11);
}

#[test]
fn a_short_type_name_is_read_in_any_case() {
    assert_eq!(
        short_type("Question").map(|short| short.prefix),
        Some(Some("plans/question/"))
    );
    assert_eq!(short_type("DOC").map(|short| short.prefix), Some(None));
    assert_eq!(short_type("questions"), None);
}

#[test]
fn the_field_list_offers_every_short_type_and_me() {
    assert_eq!(FIELDS[0].field, Field::Type);
    let names: Vec<&str> = TYPES.iter().map(|short| short.name).collect();
    assert_eq!(FIELDS[0].values, names.as_slice());
    assert_eq!(FIELDS[1].field, Field::From);
    assert_eq!(FIELDS[1].values, &["me"]);
    assert_eq!(FIELDS[2].field, Field::Path);
    assert_eq!(FIELDS[2].values.len(), 0);
}

#[test]
fn a_path_that_does_not_start_with_a_slash_is_an_error_at_its_value() {
    let query = parse("budget path:tasks,/plans").unwrap();
    let errors = check(&query);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, ErrorCode::RelativePath);
    assert_eq!(errors[0].span, Span::new(12, 17));
    assert_eq!(
        errors[0].message,
        "path:tasks needs a board path that starts with /, such as path:/tasks."
    );
    assert_eq!(check(&parse("budget path:/tasks,/plans").unwrap()), []);
}

/// The canonical text of `text` once its `type:` values are read, and the
/// lines that say how.
fn read_text(text: &str) -> (String, Vec<String>) {
    let (query, readings) = read(&parse(text).unwrap());
    (
        query.to_string(),
        readings.iter().map(Reading::line).collect(),
    )
}

#[test]
fn a_short_types_plural_is_read_as_its_name_with_a_note() {
    assert_eq!(
        read_text("budget type:changes,Tasks -type:runs"),
        (
            "budget type:change,task -type:run".to_owned(),
            vec![
                "note: type:changes is read as type:change".to_owned(),
                "note: type:Tasks is read as type:task".to_owned(),
                "note: -type:runs is read as -type:run".to_owned(),
            ]
        )
    );
}

#[test]
fn a_type_that_names_nothing_is_searched_as_its_word_with_a_warning() {
    assert_eq!(
        read_text("type:review budget"),
        (
            "review budget".to_owned(),
            vec![
                "warning: type:review names no type, so it is searched as the word review; board search --filters lists the types".to_owned()
            ]
        )
    );
    let (query, _) = read(&parse("budget type:review").unwrap());
    assert_eq!(query.parts()[1].span, Span::new(12, 18));
    assert_eq!(read_text(r#"type:"a b""#).0, r#""a b""#);
}

#[test]
fn a_type_that_names_nothing_beside_a_known_type_is_dropped_with_a_warning() {
    assert_eq!(
        read_text("budget type:task,quesiton"),
        (
            "budget type:task".to_owned(),
            vec![
                "warning: type:quesiton names no type, so it is dropped; board search --filters lists the types".to_owned()
            ]
        )
    );
    assert_eq!(
        read_text("budget type:fix,quesiton").0,
        "budget",
        "a list of values that name no type searches none of them"
    );
}

#[test]
fn a_type_searched_as_a_word_prints_text_that_parses_back_to_the_same_query() {
    for (text, canonical) in [
        ("type:-zzqq task", r#""-zzqq" task"#),
        ("type:from:me task", r#""from:me" task"#),
        ("type:review task", "review task"),
    ] {
        let (query, _) = read(&parse(text).unwrap());
        assert_eq!(query.to_string(), canonical, "{text}");
        let terms = |query: &crate::query::Query| -> Vec<_> {
            (query.parts().iter())
                .map(|part| (part.term.clone(), part.negated))
                .collect()
        };
        let again = parse(&query.to_string()).unwrap();
        assert_eq!(terms(&again), terms(&query), "{text}");
    }
}

#[test]
fn an_excluded_type_that_names_nothing_is_dropped_with_a_warning() {
    assert_eq!(
        read_text("budget -type:quesiton,task"),
        (
            "budget -type:task".to_owned(),
            vec![
                "warning: -type:quesiton names no type, so it is dropped; board search --filters lists the types".to_owned()
            ]
        )
    );
    assert_eq!(read_text("-type:fix").0, "");
}

#[test]
fn a_query_of_short_names_reads_unchanged_and_says_nothing() {
    let text = "budget type:Question,run -from:me";
    let (query, readings) = read(&parse(text).unwrap());
    assert_eq!(query.to_string(), text);
    assert!(readings.is_empty(), "{readings:?}");
}

#[test]
fn from_me_without_an_owner_says_where_to_name_one() {
    let value = Value {
        text: "me".to_owned(),
        span: Span::new(5, 7),
    };
    let error = unknown_person(&value);
    assert_eq!(error.code, ErrorCode::UnknownPerson);
    assert_eq!(error.span, Span::new(5, 7));
    assert!(error.message.contains("\"owner\""), "{}", error.message);
}
