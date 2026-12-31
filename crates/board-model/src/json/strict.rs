//! JSON deserialisation that tells real object keys from `serde_json`'s
//! synthetic `arbitrary_precision` number marker, normalises numbers to
//! finite `i64`/`u64`/`f64`, and optionally records the first duplicate key.

use std::cell::RefCell;
use std::fmt;

use serde::Deserialize;
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

const NUMBER_TOKEN: &str = "$serde_json::private::Number";

/// Parses `text` as one JSON value, normalising numbers and rejecting
/// out-of-range numbers such as `1e999` while keeping real
/// `"$serde_json::private::Number"` keys as object entries. When `duplicate`
/// is given, records the first repeated key in any object without stopping
/// before syntax, nesting, range and trailing-token checks finish.
pub(super) fn deserialize(
    text: &str,
    duplicate: Option<&RefCell<Option<String>>>,
) -> Result<Value, serde_json::Error> {
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let value = Strict { duplicate }.deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}

/// A [`Value`] whose `Deserialize` impl preserves real
/// `"$serde_json::private::Number"` keys and rejects out-of-range numbers even
/// when deserialising from another `Value` under `arbitrary_precision`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrictValue(pub Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_json_value(deserializer).map(Self)
    }
}

/// `serde` field deserializer for [`Value`] avoiding `serde_json`'s
/// `arbitrary_precision` `$serde_json::private::Number` object confusion.
pub fn deserialize_json_value<'de, D: de::Deserializer<'de>>(
    deserializer: D,
) -> Result<Value, D::Error> {
    Strict { duplicate: None }.deserialize(deserializer)
}

/// `serde` field deserializer for `Map<String, Value>` avoiding `serde_json`'s
/// `arbitrary_precision` `$serde_json::private::Number` object confusion.
pub fn deserialize_json_map<'de, D: de::Deserializer<'de>>(
    deserializer: D,
) -> Result<Map<String, Value>, D::Error> {
    struct StrictMap;
    impl<'de> Visitor<'de> for StrictMap {
        type Value = Map<String, Value>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut object = Map::new();
            while let Some(key) = map.next_key::<String>()? {
                object.insert(key, map.next_value_seed(Strict { duplicate: None })?);
            }
            Ok(object)
        }
    }
    deserializer.deserialize_map(StrictMap)
}

#[derive(Clone, Copy)]
struct Strict<'a> {
    duplicate: Option<&'a RefCell<Option<String>>>,
}

impl<'de> DeserializeSeed<'de> for Strict<'_> {
    type Value = Value;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

/// Distinguishes a real JSON object key (`serde_json::de::MapKey`, which
/// honours `deserialize_newtype_struct`) from `serde_json`'s synthetic
/// `NumberFieldDeserializer` (which forwards to `deserialize_any` and visits
/// `NUMBER_TOKEN` as a borrowed string).
struct KeyOrNumber;

enum MapKey {
    Key(String),
    Number,
}

impl<'de> DeserializeSeed<'de> for KeyOrNumber {
    type Value = MapKey;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<MapKey, D::Error> {
        deserializer.deserialize_newtype_struct("", self)
    }
}

impl<'de> Visitor<'de> for KeyOrNumber {
    type Value = MapKey;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object key")
    }

    fn visit_newtype_struct<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<MapKey, D::Error> {
        String::deserialize(deserializer).map(MapKey::Key)
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<MapKey, E> {
        if value == NUMBER_TOKEN {
            Ok(MapKey::Number)
        } else {
            Err(E::invalid_value(de::Unexpected::Str(value), &self))
        }
    }
}

impl<'de> Visitor<'de> for Strict<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }
    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_owned()))
    }
    fn visit_string<E>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let Some(first) = map.next_key_seed(KeyOrNumber)? else {
            return Ok(Value::Object(Map::new()));
        };
        let first_key = match first {
            MapKey::Number => {
                let raw: String = map.next_value()?;
                return parse_number(&raw).ok_or_else(|| de::Error::custom("number out of range"));
            }
            MapKey::Key(key) => key,
        };
        let mut object = Map::new();
        object.insert(first_key, map.next_value_seed(self)?);
        while let Some(key) = map.next_key::<String>()? {
            if let Some(duplicate) = self.duplicate
                && object.contains_key(&key)
            {
                duplicate.borrow_mut().get_or_insert(key.clone());
            }
            let value = map.next_value_seed(self)?;
            object.insert(key, value);
        }
        Ok(Value::Object(object))
    }
}

/// Normalises a JSON number lexeme so `arbitrary_precision` keeps canonical
/// equality, output and `-0` as `-0.0`, and refuses out-of-range numbers.
fn parse_number(raw: &str) -> Option<Value> {
    if raw != "-0" {
        if let Ok(n) = raw.parse::<i64>() {
            return Some(Value::from(n));
        }
        if let Ok(n) = raw.parse::<u64>() {
            return Some(Value::from(n));
        }
    }
    raw.parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
}
