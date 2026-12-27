use super::*;

use std::str::FromStr;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// What every refusal of a name says after the refused text.
const RULE: &str = " is not a name: use lowercase ASCII letters, digits and hyphens";

/// Each input with the refused text as the refusal quotes it, or `None` when
/// names accept the input. The test adds one more row: a name of 300
/// lowercase letters is accepted, because names have no length limit.
const TABLE: &[(&str, Option<&str>)] = &[
    ("tasks", None),
    ("reading-list", None),
    ("v2", None),
    ("2", None),
    ("-", None),
    ("-tasks", None),
    ("tasks-", None),
    ("--", None),
    ("", Some("\"\"")),
    ("Tasks", Some("\"Tasks\"")),
    ("TASKS", Some("\"TASKS\"")),
    ("é", Some("\"é\"")),
    ("caf\u{e9}", Some("\"café\"")),
    ("\0", Some("\"\\0\"")),
    ("tasks\0", Some("\"tasks\\0\"")),
    (".", Some("\".\"")),
    ("..", Some("\"..\"")),
    ("../tasks", Some("\"../tasks\"")),
    ("tasks/..", Some("\"tasks/..\"")),
    ("/", Some("\"/\"")),
    ("/tasks", Some("\"/tasks\"")),
    (" ", Some("\" \"")),
    (" tasks", Some("\" tasks\"")),
    ("\t", Some("\"\\t\"")),
    ("tasks\n", Some("\"tasks\\n\"")),
    ("a!b", Some("\"a!b\"")),
    ("a\"b", Some("\"a\\\"b\"")),
    ("a#b", Some("\"a#b\"")),
    ("a$b", Some("\"a$b\"")),
    ("a%b", Some("\"a%b\"")),
    ("a&b", Some("\"a&b\"")),
    ("a'b", Some("\"a'b\"")),
    ("a(b", Some("\"a(b\"")),
    ("a)b", Some("\"a)b\"")),
    ("a*b", Some("\"a*b\"")),
    ("a+b", Some("\"a+b\"")),
    ("a,b", Some("\"a,b\"")),
    ("a.b", Some("\"a.b\"")),
    ("a/b", Some("\"a/b\"")),
    ("a:b", Some("\"a:b\"")),
    ("a;b", Some("\"a;b\"")),
    ("a<b", Some("\"a<b\"")),
    ("a=b", Some("\"a=b\"")),
    ("a>b", Some("\"a>b\"")),
    ("a?b", Some("\"a?b\"")),
    ("a@b", Some("\"a@b\"")),
    ("a[b", Some("\"a[b\"")),
    ("a\\b", Some("\"a\\\\b\"")),
    ("a]b", Some("\"a]b\"")),
    ("a^b", Some("\"a^b\"")),
    ("a_b", Some("\"a_b\"")),
    ("a`b", Some("\"a`b\"")),
    ("a{b", Some("\"a{b\"")),
    ("a|b", Some("\"a|b\"")),
    ("a}b", Some("\"a}b\"")),
    ("a~b", Some("\"a~b\"")),
];

/// The table's rows, each with the text every entry path gives: the name's
/// text when names accept the input, or the refusal's text.
fn rows() -> Vec<(String, Result<String, String>)> {
    let mut rows: Vec<_> = TABLE
        .iter()
        .map(|&(input, refused)| {
            let given = match refused {
                None => Ok(input.to_owned()),
                Some(quoted) => Err(format!("{quoted}{RULE}")),
            };
            (input.to_owned(), given)
        })
        .collect();
    let long = "a".repeat(300);
    rows.push((long.clone(), Ok(long)));
    rows
}

/// Checks each row through `parse`, `TryFrom<String>`, serde from a JSON
/// value and serde from JSON text, and writes each accepted name back out.
fn check_every_entry_path<T>()
where
    T: FromStr<Err = NameError>
        + TryFrom<String, Error = NameError>
        + DeserializeOwned
        + Serialize
        + std::fmt::Display
        + Into<String>,
{
    let name = std::any::type_name::<T>();
    let given = |result: Result<T, NameError>| {
        result
            .as_ref()
            .map(ToString::to_string)
            .map_err(ToString::to_string)
    };
    for (input, expected) in rows() {
        assert_eq!(
            given(input.parse::<T>()),
            expected,
            "{name} parse {input:?}"
        );
        assert_eq!(
            given(T::try_from(input.clone())),
            expected,
            "{name} try_from {input:?}"
        );
        let from_value = serde_json::from_value::<T>(serde_json::Value::String(input.clone()));
        assert_eq!(
            from_value
                .as_ref()
                .map(ToString::to_string)
                .map_err(ToString::to_string),
            expected,
            "{name} serde value {input:?}"
        );
        let json = serde_json::to_string(&input).unwrap();
        match (serde_json::from_str::<T>(&json), &expected) {
            (Ok(value), Ok(text)) => {
                assert_eq!(value.to_string(), *text, "{name} json {input:?}");
                assert_eq!(
                    serde_json::to_string(&value).unwrap(),
                    json,
                    "{name} {input:?}"
                );
                let back: String = value.into();
                assert_eq!(back, *text, "{name} into String {input:?}");
            }
            (Err(error), Err(text)) => {
                let error = error.to_string();
                assert!(
                    error.starts_with(text.as_str()),
                    "{name} json {input:?}: {error}"
                );
            }
            (got, _) => panic!(
                "{name} json {input:?} gave {:?}, the table says {expected:?}",
                got.as_ref()
                    .map(ToString::to_string)
                    .map_err(ToString::to_string)
            ),
        }
    }
}

#[test]
fn every_entry_path_of_a_plugin_name_gives_the_tables_answer() {
    check_every_entry_path::<PluginName>();
}

#[test]
fn every_entry_path_of_a_capability_name_gives_the_tables_answer() {
    check_every_entry_path::<CapabilityName>();
}

#[test]
fn the_table_refuses_every_ascii_punctuation_mark_but_the_hyphen() {
    let marks = (b'!'..=b'~')
        .filter(u8::is_ascii_punctuation)
        .map(char::from)
        .filter(|&mark| mark != '-');
    for mark in marks {
        let input = format!("a{mark}b");
        assert!(
            TABLE
                .iter()
                .any(|&(row, refused)| row == input && refused.is_some()),
            "{input:?}"
        );
    }
}

#[test]
fn names_are_lowercase_ascii_letters_digits_and_hyphens() {
    for good in ["tasks", "reading-list", "v2", "-"] {
        assert!(good.parse::<PluginName>().is_ok(), "{good}");
        assert!(good.parse::<CapabilityName>().is_ok(), "{good}");
    }
    for bad in ["", "Tasks", "reading_list", "tasks.due", "ä", "a b"] {
        assert!(bad.parse::<PluginName>().is_err(), "{bad}");
        assert!(bad.parse::<CapabilityName>().is_err(), "{bad}");
    }
}

#[test]
fn a_plugin_name_reads_from_json_only_when_it_is_a_name() {
    let tasks: PluginName = serde_json::from_str("\"tasks\"").unwrap();
    assert_eq!(tasks.as_str(), "tasks");
    assert_eq!(serde_json::to_string(&tasks).unwrap(), "\"tasks\"");
    assert!(serde_json::from_str::<PluginName>("\"Tasks\"").is_err());
}

#[test]
fn a_plugin_code_is_its_own_plugins_name_then_a_snake_case_area_and_reason() {
    let tasks: PluginName = "tasks".parse().unwrap();
    let code = PluginCode::parse(&tasks, "tasks::due::past_2".to_owned()).unwrap();
    assert_eq!(code.as_str(), "tasks::due::past_2");
    assert_eq!(code.to_string(), "tasks::due::past_2");
    for refused in [
        "notes::due::past",
        "tasks::due",
        "tasks::due::past::now",
        "tasks::Due::past",
        "tasks::due::past-2",
        "tasks::::past",
        "tasks::due::",
    ] {
        let error = PluginCode::parse(&tasks, refused.to_owned()).unwrap_err();
        assert_eq!(error.code, refused, "{refused}");
    }
}
