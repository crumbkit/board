//! A call's output as text for a person at a terminal (STANDARDS.md 26).

use board_model::escaped;
use serde_json::{Map, Value};

/// The fields after `path` that name a list item, the first one present.
const NAMED: [&str; 4] = ["title", "question", "name", "line"];

/// `output` as lines: an object's string `line` alone, else each field in
/// order, indented two spaces a level. A scalar prints as `key: value`, a
/// null not at all, an empty list or object as `key: none`, a list as
/// `key (n):` and a line per item, and an object as `key:` and its fields.
/// An output with nothing to show prints `{}`, as a pipe shows it.
pub(crate) fn plain(output: &Value) -> String {
    let mut lines = Vec::new();
    match output {
        Value::Object(map) => match map.get("line") {
            Some(Value::String(line)) => lines.push(escaped(line)),
            _ => fields(map, "", &mut lines),
        },
        other => lines.push(item(other)),
    }
    if lines.is_empty() {
        lines.push("{}".to_owned());
    }
    lines.join("\n")
}

/// The fields of `map`, each line after `pad`, onto `lines`.
fn fields(map: &Map<String, Value>, pad: &str, lines: &mut Vec<String>) {
    for (key, value) in map {
        let key = escaped(key);
        match value {
            Value::Null => {}
            Value::Array(items) if items.is_empty() => lines.push(format!("{pad}{key}: none")),
            Value::Object(map) if map.is_empty() => lines.push(format!("{pad}{key}: none")),
            Value::Array(items) => {
                lines.push(format!("{pad}{key} ({}):", items.len()));
                lines.extend(items.iter().map(|value| format!("{pad}  {}", item(value))));
            }
            Value::Object(map) => {
                lines.push(format!("{pad}{key}:"));
                fields(map, &format!("{pad}  "), lines);
            }
            scalar => lines.push(format!("{pad}{key}: {}", item(scalar))),
        }
    }
}

/// A list item's line: a string as it is, an object with a `path` and a
/// [`NAMED`] field as the path, two spaces and that field, and anything
/// else as its JSON on one line.
fn item(value: &Value) -> String {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    match (value, text("path"), NAMED.into_iter().find_map(text)) {
        (Value::String(string), ..) => escaped(string),
        (Value::Object(_), Some(path), Some(name)) => escaped(&format!("{path}  {name}")),
        _ => escaped(&value.to_string()),
    }
}
