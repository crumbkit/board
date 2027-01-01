//! A value at fault, crumbkit's `field_value`.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A value at fault: crumbkit's `field_value`, or a value of a recovery of a
/// kind this crate does not know.
///
/// The failure schema allows strings, integers, booleans, `null`, arrays
/// and objects in `fields`. [`FieldValue::Decimal`] holds a number with a
/// fraction or an exponent, which a later producer may put in a recovery of
/// a new kind, so such a recovery still reads (ADR-0264). The readers also
/// accept a `Decimal` in `fields`, where the schema has no such number,
/// because one type reads both places.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FieldValue {
    /// `null`.
    Null,
    /// `true` or `false`.
    Boolean(bool),
    /// A negative integer, or one that fits an `i64`.
    Integer(i64),
    /// A positive integer over `i64::MAX`.
    Unsigned(u64),
    /// A string.
    Text(String),
    /// An array.
    List(Vec<FieldValue>),
    /// An object.
    Object(BTreeMap<String, FieldValue>),
    /// A number that is not an integer, such as `1.5`.
    Decimal(Decimal),
}

/// A number that is not an integer, compared by its bits, so that
/// [`FieldValue`] keeps `Eq`. JSON has no NaN, so two equal readings of one
/// number compare equal.
#[derive(Clone, Copy, Debug)]
pub struct Decimal(f64);

impl Decimal {
    /// Returns the decimal that holds `value`.
    #[must_use]
    pub const fn new(value: f64) -> Self {
        Self(value)
    }

    /// Returns the number.
    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }
}

impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for Decimal {}

impl Hash for Decimal {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

impl Serialize for Decimal {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.0)
    }
}

impl<'de> Deserialize<'de> for Decimal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        f64::deserialize(deserializer).map(Self)
    }
}
