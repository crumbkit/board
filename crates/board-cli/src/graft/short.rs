//! The short help of a grafted command, which `-h` prints: one usage line
//! naming the required flags, those flags, one example, and a line that
//! sends the reader to `--help` for every flag.

use std::ffi::OsString;

use board_plugin::Capability;
use serde_json::Value;

use super::{Flag, Holds};

/// The short help of a grafted command: one usage line naming the
/// required flags, the text after them, and the example's words.
#[derive(Default)]
pub(super) struct Short {
    pub(super) usage: Option<String>,
    pub(super) after: String,
    pub(super) example: Vec<String>,
}

/// The keyword of an input schema that lists the optional properties the
/// example gives as well, such as the author or the context a plugin's
/// code requires when its schema cannot say so.
pub(super) const EXAMPLE_FLAGS: &str = "x-board-example-flags";

/// The most names the short help reads from `required` or from
/// [`EXAMPLE_FLAGS`]. A schema that requires more gives the example as
/// JSON on stdin, and the example gives only the first 64 names of
/// [`EXAMPLE_FLAGS`].
const MAX_NAMES: usize = 64;

/// The longest value, in bytes, the example gives a flag; a longer one is
/// replaced by the flag's name in angle brackets.
const MAX_EXAMPLE: usize = 200;

/// The most bytes of a description read for the word after `such as`.
const MAX_SUCH_AS: usize = 2_048;

/// Whether `arguments` ask for help, the only time a grafted command's
/// short help is read, so a call that does not ask builds no smallest
/// input for it.
pub(super) fn helping(arguments: &[OsString]) -> bool {
    (arguments.iter()).any(|word| matches!(word.to_str(), Some("-h" | "--help" | "help")))
}

/// The short help of `offered`, called as `name`, whose flags are `flags`:
/// a usage line naming each required flag, a last line that sends the
/// reader to `--help`, and one example. The example gives each required
/// flag and each flag the input schema lists in [`EXAMPLE_FLAGS`] when
/// every required property is a flag, and otherwise pipes the smallest
/// input the schema admits to the command, which is built only when
/// `helping`, since only `-h` prints it.
pub(super) fn short(name: &str, offered: &Capability, flags: &[Flag], helping: bool) -> Short {
    let document = offered.input.document();
    let listed = |keyword: &str| document.get(keyword).and_then(Value::as_array);
    let required: Option<Vec<&str>> = match listed("required") {
        Some(required) if required.len() > MAX_NAMES => None,
        required => Some(
            required
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect(),
        ),
    };
    let also: Vec<&str> = (listed(EXAMPLE_FLAGS).into_iter().flatten())
        .take(MAX_NAMES)
        .filter_map(Value::as_str)
        .collect();
    let flagged = |property: &&str| flags.iter().any(|flag| flag.name == *property);
    let usage = (flags.iter().filter(|flag| flag.required)).map(|flag| {
        let many = if flag.holds == Holds::List { "..." } else { "" };
        format!("--{0} <{0}>{many}", flag.name)
    });
    let usage: Vec<String> = usage.collect();
    let usage =
        (!usage.is_empty()).then(|| format!("board call {name} {} [OPTIONS]", usage.join(" ")));
    let every = format!("`board call {name} --help` lists every flag.");
    if let Some(required) = required
        && required.iter().all(flagged)
    {
        let given = (flags.iter().filter(|flag| flag.required)).chain(
            flags
                .iter()
                .filter(|flag| !flag.required && also.contains(&flag.name.as_str())),
        );
        let example = given.flat_map(|flag| [format!("--{}", flag.name), flag.example.clone()]);
        return Short {
            usage,
            after: every,
            example: example.collect(),
        };
    }
    let piped = match helping.then(|| offered.input.smallest()).flatten() {
        Some(smallest) => format!(
            "Give the input as JSON on stdin, as in:\n  echo {} | board call {name}\n\n",
            crumbkit::help::quote(&smallest.to_string())
        ),
        None => "Give the input as JSON on stdin.\n\n".to_owned(),
    };
    Short {
        usage,
        after: format!("{piped}{every}"),
        example: Vec::new(),
    }
}

/// The value an example gives the property `schema` names `name`: its
/// first `examples` value, else the first word its description gives after
/// `such as`, else its name in angle brackets.
pub(super) fn example_value(name: &str, schema: &Value, holds: Holds) -> String {
    let item = match holds {
        Holds::List => schema.get("items").unwrap_or(schema),
        _ => schema,
    };
    if let Some(first) = (item.get("examples").or_else(|| schema.get("examples")))
        .and_then(Value::as_array)
        .and_then(|examples| examples.first())
    {
        let given = match first {
            Value::Array(items) => items.first().map_or_else(|| shown(first), shown),
            other => shown(other),
        };
        return given.unwrap_or_else(|| format!("<{name}>"));
    }
    match holds {
        Holds::Boolean => return "true".to_owned(),
        Holds::Number => {
            let least = item.get("minimum").and_then(Value::as_i64).unwrap_or(1);
            return least.to_string();
        }
        Holds::Text | Holds::List => {}
    }
    if let Some(choice) = item
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|all| all.first()?.as_str())
    {
        return Some(choice)
            .filter(|choice| choice.len() <= MAX_EXAMPLE)
            .map_or_else(|| format!("<{name}>"), str::to_owned);
    }
    let description = schema
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let description = &description[..description.floor_char_boundary(MAX_SUCH_AS)];
    let such = description.split_once("such as ").and_then(|(_, rest)| {
        let word = rest.split_whitespace().next()?;
        let word = word
            .trim_end_matches([',', '.', ';', ':', ')'])
            .trim_matches(['`', '\'']);
        (!word.is_empty() && word.len() <= MAX_EXAMPLE).then(|| word.to_owned())
    });
    such.unwrap_or_else(|| format!("<{name}>"))
}

/// `value` as an example gives it: a string as it is, anything else as
/// JSON, or `None` when it is longer than [`MAX_EXAMPLE`] bytes, which is
/// found without writing more than that.
fn shown(value: &Value) -> Option<String> {
    if let Value::String(text) = value {
        return (text.len() <= MAX_EXAMPLE).then(|| text.clone());
    }
    let mut written = Bounded(Vec::new());
    serde_json::to_writer(&mut written, value).ok()?;
    String::from_utf8(written.0).ok()
}

/// A writer that refuses to hold more than [`MAX_EXAMPLE`] bytes.
struct Bounded(Vec<u8>);

impl std::io::Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.0.len() + bytes.len() > MAX_EXAMPLE {
            return Err(std::io::Error::other("the example is too long"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
