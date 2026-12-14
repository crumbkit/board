//! The help that names each input property a grafted command takes only on
//! stdin, with the description its input schema gives it.

use serde_json::{Map, Value};

/// The help line that opens the list of properties that go only on stdin.
const HEADING: &str = "These properties go on stdin:";

/// The most bytes of a description, or of a property's name, the list
/// gives a property; a longer one is cut there and ends in `…`.
const MAX_DESCRIBED: usize = 1_500;

/// One line for each of `names`, the input properties that no flag sets,
/// under [`HEADING`]: the name and the description `properties` gives it,
/// on one line, or the name alone when it has none, each cut to
/// [`MAX_DESCRIBED`] bytes.
pub(super) fn listed(names: &[&str], properties: Option<&Map<String, Value>>) -> String {
    let mut help = HEADING.to_owned();
    for name in names {
        help.push_str("\n  ");
        help.push_str(&super::shortened(name, MAX_DESCRIBED));
        let described = properties
            .and_then(|properties| properties.get(*name))
            .and_then(|property| property.get("description"))
            .and_then(Value::as_str)
            .map(|text| super::shortened(text, MAX_DESCRIBED))
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|text| !text.is_empty());
        if let Some(text) = described {
            help.push_str(": ");
            help.push_str(&text);
        }
    }
    help
}

#[cfg(test)]
mod tests;
