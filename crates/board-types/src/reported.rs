//! Field values that tell an absent key from a `null` one, and the
//! deserialisers that read them.
//!
//! [`Reported<T>`] has three states, [`Absent`](Reported::Absent),
//! [`Null`](Reported::Null) and [`Value`](Reported::Value). [`Nullable<T>`]
//! has two, for a key the producer must give but may give as `null`. Neither
//! type implements `Deserialize`, so a field reads them only through one of
//! the functions in this module, and the attribute says what an absent key
//! means.
//!
//! | Wire input | `Reported<T>` with `default` and [`optional`] | `Reported<T>` with `default` and [`optional_non_null`] | `Nullable<T>` with [`required_nullable`] | `Option<T>` with `default` and [`non_null`] |
//! | --- | --- | --- | --- | --- |
//! | key missing | `Absent` | `Absent` | error: missing field | `None` |
//! | `null` | `Null` | error | `Null` | error |
//! | value of `T` | `Value(t)` | `Value(t)` | `Value(t)` | `Some(t)` |
//! | wrong type | error | error | error | error |
//!
//! ```
//! use board_types::reported::{self, Nullable, Reported};
//! use serde::Deserialize;
//!
//! #[derive(Deserialize)]
//! struct Project {
//!     #[serde(default, deserialize_with = "reported::optional")]
//!     tasks_open: Reported<u32>,
//!     #[serde(deserialize_with = "reported::required_nullable")]
//!     owner: Nullable<String>,
//! }
//!
//! let project: Project = serde_json::from_str(r#"{"owner": null}"#).unwrap();
//! assert_eq!(project.tasks_open, Reported::Absent);
//! assert_eq!(project.owner, Nullable::Null);
//! ```
//!
//! # What the types rule out
//!
//! A `Reported<T>` field with no attribute does not compile, because the
//! type has no `Deserialize` impl:
//!
//! ```compile_fail
//! # use board_types::reported::Reported;
//! #[derive(serde::Deserialize)]
//! struct Project {
//!     tasks_open: Reported<u32>,
//! }
//! ```
//!
//! `#[serde(default)]` on a [`required_nullable`] field does not compile,
//! because [`Nullable<T>`] has no `Default`, so a missing key cannot read as
//! a value:
//!
//! ```compile_fail
//! # use board_types::reported::{self, Nullable};
//! #[derive(serde::Deserialize)]
//! struct Project {
//!     #[serde(default, deserialize_with = "reported::required_nullable")]
//!     owner: Nullable<String>,
//! }
//! ```
//!
//! [`Reported::require`] returns a [`Nullable<T>`], which has no
//! `unwrap_or_default`, so a reader cannot turn an absent or null count
//! into 0 through it:
//!
//! ```compile_fail
//! # use board_types::reported::{Missing, Reported};
//! fn open(tasks_open: Reported<u32>) -> Result<u32, Missing> {
//!     Ok(tasks_open.require("tasks_open")?.unwrap_or_default())
//! }
//! ```
//!
//! The same reader compiles when it says what `null` means:
//!
//! ```
//! # use board_types::reported::{Missing, Nullable, Reported};
//! fn open(tasks_open: Reported<u32>) -> Result<Option<u32>, Missing> {
//!     Ok(match tasks_open.require("tasks_open")? {
//!         Nullable::Null => None,
//!         Nullable::Value(count) => Some(count),
//!     })
//! }
//! assert!(open(Reported::Absent).is_err());
//! ```
//!
//! Rust cannot stop a reader that writes `Reported::Absent => 0` in a
//! `match`. Review and the probes of crumbkit-test's `check_reader_fixture`
//! catch that reader. `#[must_use]` on the types warns when a function's
//! returned value is dropped, and it does not warn about a struct field that
//! is never read.

use std::fmt;

use serde::de::{self, Unexpected};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[cfg(test)]
mod tests;

/// A field that the producer may leave out, give as `null`, or give as a
/// value.
///
/// The type has no `Deserialize` impl; read it with [`optional`] or
/// [`optional_non_null`] and `#[serde(default)]`. A field that a server
/// passes on to a page needs `skip_serializing_if = "Reported::is_absent"`,
/// because serialising `Absent` is an error.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reported<T> {
    /// The key was missing.
    Absent,
    /// The key held `null`.
    Null,
    /// The key held this value.
    Value(T),
}

/// `Default` exists only so that `#[serde(default)]` can give `Absent` for
/// a missing key.
impl<T> Default for Reported<T> {
    fn default() -> Self {
        Self::Absent
    }
}

impl<T> Reported<T> {
    /// Reports whether the key was missing.
    #[must_use]
    pub const fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }

    /// Returns a `Reported` that borrows the value.
    pub const fn as_ref(&self) -> Reported<&T> {
        match self {
            Self::Absent => Reported::Absent,
            Self::Null => Reported::Null,
            Self::Value(value) => Reported::Value(value),
        }
    }

    /// Returns the value passed through `f`, keeping `Absent` and `Null`.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Reported<U> {
        match self {
            Self::Absent => Reported::Absent,
            Self::Null => Reported::Null,
            Self::Value(value) => Reported::Value(f(value)),
        }
    }

    /// Returns the field as a [`Nullable`], for a key the reader needs.
    ///
    /// # Errors
    ///
    /// Returns [`Missing`], naming `field`, when the key was absent.
    pub fn require(self, field: &'static str) -> Result<Nullable<T>, Missing> {
        match self {
            Self::Absent => Err(Missing { field }),
            Self::Null => Ok(Nullable::Null),
            Self::Value(value) => Ok(Nullable::Value(value)),
        }
    }
}

/// A field that the producer must give and may give as `null`.
///
/// The type has no `Default`, no conversion to `Option`, no `Deref` and no
/// `unwrap_or` method, so a reader states what `null` means in a `match`.
/// Read it with [`required_nullable`].
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Nullable<T> {
    /// The key held `null`.
    Null,
    /// The key held this value.
    Value(T),
}

impl<T> Nullable<T> {
    /// Returns a `Nullable` that borrows the value.
    pub const fn as_ref(&self) -> Nullable<&T> {
        match self {
            Self::Null => Nullable::Null,
            Self::Value(value) => Nullable::Value(value),
        }
    }

    /// Returns the value passed through `f`, keeping `Null`.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Nullable<U> {
        match self {
            Self::Null => Nullable::Null,
            Self::Value(value) => Nullable::Value(f(value)),
        }
    }
}

/// A key the reader needs was absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The key's name.
    pub field: &'static str,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the document has no `{}`", self.field)
    }
}

impl std::error::Error for Missing {}

/// Writes `Null` as `null` and `Value` as the value. Writing `Absent` is an
/// error; skip the field with `skip_serializing_if = "Reported::is_absent"`.
impl<T: Serialize> Serialize for Reported<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Absent => Err(serde::ser::Error::custom(
                "an absent value cannot be written; skip the field with skip_serializing_if = \"Reported::is_absent\"",
            )),
            Self::Null => serializer.serialize_none(),
            Self::Value(value) => serializer.serialize_some(value),
        }
    }
}

/// Writes `Null` as `null` and `Value` as the value.
impl<T: Serialize> Serialize for Nullable<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_none(),
            Self::Value(value) => serializer.serialize_some(value),
        }
    }
}

/// Reads a [`Reported`] field: with `#[serde(default)]`, a missing key is
/// `Absent`, `null` is `Null` and a value is `Value`.
///
/// # Errors
///
/// Returns the deserialiser's error when the value is not a `T`.
pub fn optional<'de, D, T>(deserializer: D) -> Result<Reported<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(match Option::<T>::deserialize(deserializer)? {
        None => Reported::Null,
        Some(value) => Reported::Value(value),
    })
}

/// Reads a [`Reported`] field whose schema forbids `null`: with
/// `#[serde(default)]`, a missing key is `Absent` and a value is `Value`.
///
/// # Errors
///
/// Returns an error for `null`, or the deserialiser's error when the value
/// is not a `T`.
pub fn optional_non_null<'de, D, T>(deserializer: D) -> Result<Reported<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    match Option::<T>::deserialize(deserializer)? {
        None => Err(null_refused()),
        Some(value) => Ok(Reported::Value(value)),
    }
}

/// Reads an `Option` field whose absence the producer's schema defines and
/// whose schema forbids `null`: with `#[serde(default)]`, a missing key is
/// `None` and a value is `Some`.
///
/// # Errors
///
/// Returns an error for `null`, or the deserialiser's error when the value
/// is not a `T`.
pub fn non_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    match Option::<T>::deserialize(deserializer)? {
        None => Err(null_refused()),
        Some(value) => Ok(Some(value)),
    }
}

/// Reads a [`Nullable`] field the producer must give: a missing key is
/// serde's missing-field error, `null` is `Null` and a value is `Value`.
/// Use it without `#[serde(default)]`, which does not compile on a
/// `Nullable` field.
///
/// # Errors
///
/// Returns the deserialiser's error when the value is not a `T`.
pub fn required_nullable<'de, D, T>(deserializer: D) -> Result<Nullable<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(match Option::<T>::deserialize(deserializer)? {
        None => Nullable::Null,
        Some(value) => Nullable::Value(value),
    })
}

/// Returns the error for a `null` where the schema forbids it.
fn null_refused<E: de::Error>() -> E {
    E::invalid_type(
        Unexpected::Option,
        &"a value, because the schema forbids null here",
    )
}
