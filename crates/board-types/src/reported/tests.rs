use serde::{Deserialize, Serialize};

use super::{Missing, Nullable, Reported};
use crate::reported;

#[derive(Debug, Deserialize, Serialize, PartialEq)]
struct Optional {
    #[serde(
        default,
        deserialize_with = "reported::optional",
        skip_serializing_if = "Reported::is_absent"
    )]
    count: Reported<u32>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct OptionalNonNull {
    #[serde(default, deserialize_with = "reported::optional_non_null")]
    count: Reported<u32>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
struct Required {
    #[serde(deserialize_with = "reported::required_nullable")]
    count: Nullable<u32>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct NonNull {
    #[serde(default, deserialize_with = "reported::non_null")]
    count: Option<u32>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct OptionalWithoutDefault {
    #[serde(deserialize_with = "reported::optional")]
    count: Reported<u32>,
}

fn read<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

#[test]
fn optional_reads_a_missing_key_as_absent_a_null_as_null_and_a_value_as_value() {
    assert_eq!(read::<Optional>("{}").unwrap().count, Reported::Absent);
    assert_eq!(
        read::<Optional>(r#"{"count":null}"#).unwrap().count,
        Reported::Null
    );
    assert_eq!(
        read::<Optional>(r#"{"count":0}"#).unwrap().count,
        Reported::Value(0)
    );
    assert!(read::<Optional>(r#"{"count":"3"}"#).is_err());
}

#[test]
fn optional_non_null_refuses_a_null() {
    assert_eq!(
        read::<OptionalNonNull>("{}").unwrap().count,
        Reported::Absent
    );
    assert!(read::<OptionalNonNull>(r#"{"count":null}"#).is_err());
    assert_eq!(
        read::<OptionalNonNull>(r#"{"count":4}"#).unwrap().count,
        Reported::Value(4)
    );
}

#[test]
fn required_nullable_refuses_a_missing_key_and_reads_a_null_as_null() {
    let missing = read::<Required>("{}").unwrap_err();
    assert!(missing.contains("missing field `count`"), "{missing}");
    assert_eq!(
        read::<Required>(r#"{"count":null}"#).unwrap().count,
        Nullable::Null
    );
    assert_eq!(
        read::<Required>(r#"{"count":0}"#).unwrap().count,
        Nullable::Value(0)
    );
    assert!(read::<Required>(r#"{"count":true}"#).is_err());
}

#[test]
fn non_null_reads_a_missing_key_as_none_and_refuses_a_null() {
    assert_eq!(read::<NonNull>("{}").unwrap().count, None);
    assert!(read::<NonNull>(r#"{"count":null}"#).is_err());
    assert_eq!(read::<NonNull>(r#"{"count":2}"#).unwrap().count, Some(2));
}

#[test]
fn optional_without_default_refuses_a_missing_key() {
    assert!(read::<OptionalWithoutDefault>("{}").is_err());
    assert_eq!(
        read::<OptionalWithoutDefault>(r#"{"count":null}"#)
            .unwrap()
            .count,
        Reported::Null
    );
}

#[test]
fn a_null_count_is_not_read_as_zero() {
    let null = read::<Optional>(r#"{"count":null}"#).unwrap();
    let zero = read::<Optional>(r#"{"count":0}"#).unwrap();
    let absent = read::<Optional>("{}").unwrap();
    assert_ne!(null, zero);
    assert_ne!(absent, zero);
    assert_ne!(absent, null);
}

#[test]
fn require_refuses_an_absent_value_and_keeps_null_apart_from_a_value() {
    assert_eq!(
        Reported::<u32>::Absent.require("tasks_open"),
        Err(Missing {
            field: "tasks_open"
        })
    );
    assert_eq!(
        Reported::<u32>::Null.require("tasks_open"),
        Ok(Nullable::Null)
    );
    assert_eq!(
        Reported::Value(3).require("tasks_open"),
        Ok(Nullable::Value(3))
    );
}

#[test]
fn a_reported_field_writes_back_what_it_read() {
    for text in ["{}", r#"{"count":null}"#, r#"{"count":7}"#] {
        let read = read::<Optional>(text).unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), text);
    }
}

#[test]
fn writing_an_absent_value_is_an_error() {
    assert!(serde_json::to_string(&Reported::<u32>::Absent).is_err());
}

#[test]
fn the_deserialisers_read_through_a_flattened_struct() {
    // serde buffers the keys of a struct that holds a flattened one, and
    // reads the inner fields from that buffer.
    #[derive(Debug, Deserialize)]
    struct Outer {
        #[serde(flatten)]
        inner: Optional,
        #[serde(flatten)]
        required: RequiredOther,
    }
    #[derive(Debug, Deserialize)]
    struct RequiredOther {
        #[serde(deserialize_with = "reported::required_nullable")]
        owner: Nullable<String>,
    }
    let outer = read::<Outer>(r#"{"count":null,"owner":null}"#).unwrap();
    assert_eq!(outer.inner.count, Reported::Null);
    assert_eq!(outer.required.owner, Nullable::Null);
    let outer = read::<Outer>(r#"{"owner":"ana"}"#).unwrap();
    assert_eq!(outer.inner.count, Reported::Absent);
    assert!(read::<Outer>("{}").is_err());
}

#[test]
fn map_and_as_ref_keep_absent_and_null() {
    assert_eq!(Reported::<u32>::Absent.map(|n| n + 1), Reported::Absent);
    assert_eq!(Reported::<u32>::Null.map(|n| n + 1), Reported::Null);
    assert_eq!(Reported::Value(1).map(|n| n + 1), Reported::Value(2));
    assert_eq!(Reported::Value(1).as_ref(), Reported::Value(&1));
    assert_eq!(Nullable::<u32>::Null.map(|n| n + 1), Nullable::Null);
    assert_eq!(
        Nullable::Value(1).as_ref().map(|n| n + 1),
        Nullable::Value(2)
    );
}
