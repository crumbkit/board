//! The strict, bounded JSON parse that every untyped JSON read goes through
//! (docs/architecture.md, Records; STANDARDS.md 3).

use std::cell::RefCell;
use std::fmt;

use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use crate::code::Code;
use crate::pointer::MAX_RECORD_BYTES;

/// Parses `bytes` as one JSON document. The first failure wins, in this
/// order: too large, not UTF-8, git conflict markers, not JSON (a byte-order
/// mark or nesting past `serde_json`'s limit included), a duplicate key at any
/// depth, a number that cannot be held exactly.
pub fn parse_json(bytes: &[u8]) -> Result<Value, JsonError> {
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(JsonError::TooLarge { bytes: bytes.len() });
    }
    let text = std::str::from_utf8(bytes).map_err(|source| JsonError::NotUtf8 { source })?;
    if let Some(line) = conflict_marker(text) {
        return Err(JsonError::MergeConflict { line });
    }
    serde_json::from_str::<IgnoredAny>(text).map_err(|source| JsonError::Parse { source })?;
    let duplicate = RefCell::new(None);
    let mut deserializer = serde_json::Deserializer::from_str(text);
    Strict {
        duplicate: &duplicate,
    }
    .deserialize(&mut deserializer)
    .map_err(|source| match duplicate.take() {
        Some(key) => JsonError::DuplicateKey { key },
        None => JsonError::Parse { source },
    })
    .and_then(|value| match lossy_number(text) {
        Some(lexeme) => Err(JsonError::LossyNumber {
            lexeme: lexeme.to_owned(),
        }),
        None => Ok(value),
    })
}

/// Parses `bytes` as [`parse_json`] does once `//` and `/* */` comments, and
/// commas before a closing bracket, are blanked: the commented JSON that
/// editors' settings files use. Line breaks are kept, so an error's line and
/// column are the file's.
pub(crate) fn parse_commented_json(bytes: &[u8]) -> Result<Value, JsonError> {
    parse_json(&uncommented(bytes))
}

/// `bytes` with each comment and each trailing comma outside a string
/// replaced by spaces. A comma is trailing when a value comes before it and
/// a closing bracket after it. An unclosed block comment is left for the
/// parser.
fn uncommented(bytes: &[u8]) -> Vec<u8> {
    let mut text = bytes.to_vec();
    let mut comma = None;
    let mut after_value = false;
    let mut index = 0;
    while let Some(&byte) = text.get(index) {
        let rest = text.get(index + 1).copied();
        let end = match (byte, rest) {
            (b'"', _) => {
                (comma, after_value) = (None, true);
                string_end(&text, index)
            }
            (b'/', Some(b'/')) => text[index..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(text.len(), |length| index + length),
            (b'/', Some(b'*')) => match text[index + 2..].windows(2).position(|w| w == b"*/") {
                Some(length) => index + length + 4,
                None => return text,
            },
            (b',', _) => {
                comma = after_value.then_some(index);
                after_value = false;
                index + 1
            }
            (b'}' | b']', _) => {
                if let Some(at) = comma.take() {
                    text[at] = b' ';
                }
                after_value = true;
                index + 1
            }
            (byte, _) => {
                if !byte.is_ascii_whitespace() {
                    comma = None;
                    after_value = !matches!(byte, b'{' | b'[' | b':');
                }
                index + 1
            }
        };
        if byte == b'/' && matches!(rest, Some(b'/' | b'*')) {
            text[index..end]
                .iter_mut()
                .filter(|b| **b != b'\n')
                .for_each(|b| *b = b' ');
        }
        index = end;
    }
    text
}

/// The index just past the string whose opening quote is at `start`.
fn string_end(text: &[u8], start: usize) -> usize {
    let mut index = start + 1;
    while let Some(&byte) = text.get(index) {
        match byte {
            b'"' => return index + 1,
            b'\\' => index += 2,
            _ => index += 1,
        }
    }
    text.len()
}

/// A document in canonical form (docs/architecture/records/canonical.md),
/// which only [`canonical_json`] makes: a store of bodies takes this type,
/// so no other text can be stored as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canonical(String);

impl Canonical {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0.into_bytes()
    }
}

/// The document's canonical form: keys sorted by code point, two-space
/// indentation, one key or array element per line, empty objects and arrays
/// on one line, numbers as `serde_json` prints them, `\n` endings and one
/// trailing newline.
///
/// # Panics
///
/// Never: every key in a `Value` is a string and writing to a `String` cannot fail.
pub fn canonical_json(value: &Value) -> Canonical {
    let mut text = serde_json::to_string_pretty(value)
        .expect("a Value writes to a String: every key is a string and no write can fail");
    text.push('\n');
    Canonical(text)
}

/// The first number in the valid JSON `text` that Board cannot hold exactly,
/// as written. A number is held exactly when its value survives being read:
/// an integer must fit `i64` or `u64`, and any other number must have the
/// same decimal value as the shortest decimal that reads back to the same
/// `f64`. When the `f64` lies exactly halfway between two equally short
/// decimals, either is held. So `0.1`, `1.50`, `1111111111111111.2` and
/// `1111111111111111.3` (the `f64` is `.25`) are held, and `2.5e-324` and
/// `9007199254740993.0` (the `f64` is `9007199254740992`) are not.
fn lossy_number(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'"' => {
                at += 1;
                while let Some(&byte) = bytes.get(at) {
                    at += if byte == b'\\' { 2 } else { 1 };
                    if byte == b'"' {
                        break;
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = at;
                while bytes.get(at).is_some_and(|byte| {
                    matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                }) {
                    at += 1;
                }
                let lexeme = text.get(start..at)?;
                if !exact(lexeme) {
                    return Some(lexeme);
                }
            }
            _ => at += 1,
        }
    }
    None
}

/// Whether the number written `lexeme` is held exactly; see [`lossy_number`].
pub(crate) fn exact(lexeme: &str) -> bool {
    if !lexeme.contains(['.', 'e', 'E']) {
        return lexeme.parse::<i64>().is_ok() || lexeme.parse::<u64>().is_ok();
    }
    let Ok(value) = lexeme.parse::<f64>() else {
        return false;
    };
    let (Some(written), Some(shortest)) = (decimal(lexeme), decimal(&format!("{value:e}"))) else {
        return false;
    };
    value.is_finite()
        && (written == shortest
            || written.1.len() == shortest.1.len() && halfway(value, &written, &shortest))
}

/// Whether `value` is exactly halfway between the decimals `a` and `b`.
/// Rust prints a double's exact value when given a precision, and no double
/// has more than 767 significant digits.
fn halfway(value: f64, a: &(bool, String, i64), b: &(bool, String, i64)) -> bool {
    let low = a.2.min(b.2);
    let scaled = |(_, digits, exponent): &(bool, String, i64)| {
        let shift = u32::try_from(exponent.checked_sub(low)?).ok()?;
        digits
            .parse::<u128>()
            .ok()?
            .checked_mul(10u128.checked_pow(shift)?)
    };
    let Some(twice) = scaled(a).zip(scaled(b)).and_then(|(a, b)| a.checked_add(b)) else {
        return false;
    };
    let sign = if a.0 { "-" } else { "" };
    let middle = twice.checked_mul(5).zip(low.checked_sub(1));
    middle.is_some_and(|(digits, exponent)| {
        decimal(&format!("{sign}{digits}e{exponent}")) == decimal(&format!("{value:.800e}"))
    })
}

/// The value of a decimal as its sign, its significant digits and the power
/// of ten of the last of them; zero is one value whatever its sign.
fn decimal(text: &str) -> Option<(bool, String, i64)> {
    let (negative, text) = text.strip_prefix('-').map_or((false, text), |r| (true, r));
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i64>().ok()?),
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_start_matches('0').trim_end_matches('0');
    if significant.is_empty() {
        return Some((false, String::new(), 0));
    }
    let trailing = digits.trim_start_matches('0').len() - significant.len();
    let exponent = exponent
        .checked_sub(i64::try_from(fraction.len()).ok()?)?
        .checked_add(i64::try_from(trailing).ok()?)?;
    Some((negative, significant.to_owned(), exponent))
}

/// The first line, counted from 1, that git writes to mark a conflict.
fn conflict_marker(text: &str) -> Option<usize> {
    let is_marker = |line: &str| {
        ["<<<<<<< ", ">>>>>>> ", "||||||| "]
            .iter()
            .any(|p| line.starts_with(p))
            || line == "======="
    };
    text.lines().position(is_marker).map(|index| index + 1)
}

/// Builds a [`Value`] like `serde_json` does, but refuses a key that an
/// object already holds, recording it in `duplicate`.
#[derive(Clone, Copy)]
struct Strict<'a> {
    duplicate: &'a RefCell<Option<String>>,
}

impl<'de> DeserializeSeed<'de> for Strict<'_> {
    type Value = Value;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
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
        let mut object = Map::new();
        let insert = |object: &mut Map<String, Value>, key: String, value: Value| {
            if object.contains_key(&key) {
                *self.duplicate.borrow_mut() = Some(key);
                return Err(de::Error::custom("duplicate key"));
            }
            object.insert(key, value);
            Ok(())
        };
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value_seed(self)?;
            if object.is_empty()
                && key == "$serde_json::private::Number"
                && let Value::String(raw) = &value
            {
                let Some(next) = map.next_key::<String>()? else {
                    return parse_number(raw)
                        .ok_or_else(|| de::Error::custom("number out of range"));
                };
                object.insert(key, value);
                insert(&mut object, next, map.next_value_seed(self)?)?;
                continue;
            }
            insert(&mut object, key, value)?;
        }
        Ok(Value::Object(object))
    }
}

/// Normalises a JSON number lexeme so `arbitrary_precision` keeps canonical equality and output.
fn parse_number(raw: &str) -> Option<Value> {
    (raw.parse::<i64>().map(Value::from))
        .or_else(|_| raw.parse::<u64>().map(Value::from))
        .ok()
        .or_else(|| {
            raw.parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
        })
}

/// Bytes that are not one strict JSON document.
#[derive(Debug, thiserror::Error)]
pub enum JsonError {
    #[error("json is {bytes} bytes, over {MAX_RECORD_BYTES}")]
    TooLarge { bytes: usize },
    #[error("json is not utf-8: {source}")]
    NotUtf8 {
        #[source]
        source: std::str::Utf8Error,
    },
    #[error("json holds a git conflict marker on line {line}")]
    MergeConflict { line: usize },
    #[error("json does not parse: {source}")]
    Parse {
        #[source]
        source: serde_json::Error,
    },
    #[error("json repeats the key {key:?} in one object")]
    DuplicateKey { key: String },
    #[error("number {lexeme} cannot be held exactly")]
    LossyNumber { lexeme: String },
}

impl JsonError {
    pub fn code(&self) -> Code {
        match self {
            Self::TooLarge { .. } => Code::JsonTooLarge,
            Self::NotUtf8 { .. } => Code::JsonNotUtf8,
            Self::MergeConflict { .. } => Code::JsonMergeConflict,
            Self::Parse { .. } => Code::JsonParse,
            Self::DuplicateKey { .. } => Code::JsonDuplicateKey,
            Self::LossyNumber { .. } => Code::JsonLossyNumber,
        }
    }
}

#[cfg(test)]
mod tests;
