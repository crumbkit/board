//! `<key>=<value>` metadata filters for `board plugin find`.

use std::str::FromStr;

use serde_json::{Map, Value};

/// `<key>=<value>`: metadata holding `key` whose value is the string
/// `value`. A capability's `_meta` answers for a key it holds; the plugin's
/// `metadata` answers for the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaFilter {
    key: String,
    value: String,
}

impl MetaFilter {
    pub(super) fn matches(
        &self,
        capability: &Map<String, Value>,
        plugin: &Map<String, Value>,
    ) -> bool {
        capability
            .get(&self.key)
            .or_else(|| plugin.get(&self.key))
            .and_then(Value::as_str)
            == Some(self.value.as_str())
    }
}

impl FromStr for MetaFilter {
    type Err = MetaFilterError;

    fn from_str(text: &str) -> Result<Self, MetaFilterError> {
        match text.split_once('=') {
            Some((key, value)) if !key.is_empty() => Ok(Self {
                key: key.to_owned(),
                value: value.to_owned(),
            }),
            _ => Err(MetaFilterError {
                text: text.to_owned(),
            }),
        }
    }
}

/// Text that is not `<key>=<value>`.
#[derive(Debug, thiserror::Error)]
#[error("{text:?} is not <key>=<value> with a non-empty key")]
pub struct MetaFilterError {
    text: String,
}
