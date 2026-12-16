//! The short help of a grafted command, which `-h` prints: one usage line
//! naming the required flags, those flags, one example, and a line that
//! sends the reader to `--help` for every flag.

use std::ffi::OsString;
use std::fmt::Write as _;

use board_model::controls_escaped;
use board_plugin::Capability;
use board_validate::{MASKED, Placeholder};
use serde_json::Value;

use super::{Flag, Holds};

/// The short help of a grafted command: one usage line naming the
/// required flags, and its one example, either the flags and the values it
/// gives them or the smallest input it pipes on stdin.
#[derive(Default)]
pub(super) struct Short {
    pub(super) usage: Option<String>,
    /// Each flag the example gives, with its value, when every required
    /// property is a flag.
    pub(super) given: Vec<(String, String)>,
    /// Whether the example gives the input on stdin.
    pub(super) piped: bool,
    /// The smallest input the example pipes, as JSON, when Board built one.
    pub(super) smallest: Option<String>,
    /// Each placeholder of the smallest input, whose parts the credential
    /// scan reads without the angle brackets.
    pub(super) placeholders: Vec<Placeholder>,
    /// Whether the command line asks for `-h` alone, whose page lists the
    /// required flags under their own heading. `--help` lists every flag
    /// under `Options:`, in the order Board 0.2.0 listed them.
    pub(super) headed: bool,
}

impl Short {
    /// The words after `board call <name>` of the one example, each value
    /// with its control and format characters escaped as a refusal escapes
    /// them, so schema text cannot move the cursor or reorder the line.
    pub(super) fn example(&self) -> Vec<String> {
        (self.given.iter())
            .flat_map(|(flag, value)| [format!("--{flag}"), controls_escaped(value)])
            .collect()
    }

    /// What `-h` of the command called `name` prints after the required
    /// flags: how it takes stdin, when the example pipes it, the example
    /// under `Example:`, and a last line that sends the reader to `--help`.
    pub(super) fn after(&self, name: &str) -> String {
        let command = format!("board call {name}");
        let example = if self.piped {
            (self.smallest.as_ref()).map(|smallest| {
                let quoted = crumbkit::help::quote(&json_escaped(smallest));
                format!("echo {quoted} | {command}")
            })
        } else {
            let words = self.example();
            let words = words.iter().map(|word| crumbkit::help::quote(word));
            Some(
                std::iter::once(command.clone())
                    .chain(words)
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        };
        let stdin = if self.piped {
            "Give the input as JSON on stdin.\n\n"
        } else {
            ""
        };
        let example = example.map_or_default(|example| format!("{EXAMPLE}:\n  {example}\n\n"));
        format!("{stdin}{example}`{command} --help` lists every flag.")
    }

    /// Calls `each` on each text the example takes from the input schema,
    /// as the credential scan reads it: each value with its flag before
    /// it, as `--<flag> <value>`, so a rule that needs a name before a
    /// key sees one, the smallest input, and each part of each placeholder
    /// of it, without its angle brackets and before any cut. A value whose
    /// flag the scan cut becomes `<flag>`. A string of the smallest input
    /// that the scan cut prints as `"*"`, so the example stays JSON, and a
    /// placeholder a part of which the scan changed prints as `<*>`.
    pub(super) fn texts(&mut self, each: &mut dyn FnMut(&mut String)) {
        for (flag, value) in &mut self.given {
            let prefix = format!("--{flag} ");
            let mut text = format!("{prefix}{value}");
            each(&mut text);
            *value = match text.strip_prefix(&prefix) {
                Some(rest) => rest.to_owned(),
                None => format!("<{flag}>"),
            };
        }
        if let Some(smallest) = &mut self.smallest {
            let written = smallest.clone();
            each(smallest);
            if *smallest != written {
                *smallest = starred(&written, smallest);
            }
            for placeholder in &mut self.placeholders {
                if placeholder.texts(each) {
                    let shown = Value::from(placeholder.shown.as_str()).to_string();
                    *smallest = smallest.replace(&shown, &Value::from(MASKED).to_string());
                }
            }
        }
    }

    /// The example with no text from the input schema, for when the scan of
    /// it could not finish: each value as `<flag>`, and no smallest input.
    pub(super) fn unscanned(&mut self) {
        for (flag, value) in &mut self.given {
            *value = format!("<{flag}>");
        }
        self.smallest = None;
    }
}

/// `written`, a compact JSON text, with each string that the scan changed
/// in `redacted`, the same text after the scan, printed as `"*"`, so a cut
/// that took a closing quote or brace leaves the text JSON. The scan's
/// changes lie between the bytes the two texts share at their start and
/// at their end, and every string that reaches into those bytes is
/// starred.
fn starred(written: &str, redacted: &str) -> String {
    let (from, to) = (written.as_bytes(), redacted.as_bytes());
    let start = from.iter().zip(to).take_while(|(a, b)| a == b).count();
    let shared = from.len().min(to.len()) - start;
    let end_shared = (from.iter().rev().zip(to.iter().rev()))
        .take(shared)
        .take_while(|(a, b)| a == b)
        .count();
    let end = (from.len() - end_shared).max(start + 1);
    let mut starred = String::with_capacity(written.len());
    let mut at = 0;
    let mut kept = 0;
    while at < from.len() {
        if from[at] != b'"' {
            at += 1;
            continue;
        }
        let opened = at;
        at += 1;
        while at < from.len() && from[at] != b'"' {
            at += if from[at] == b'\\' { 2 } else { 1 };
        }
        at += 1;
        let closed = at.min(from.len());
        if opened < end && closed > start {
            starred.push_str(&written[kept..opened]);
            starred.push_str("\"*\"");
            kept = closed;
        }
    }
    starred.push_str(&written[kept..]);
    starred
}

/// `json`, a compact JSON text, with each character that
/// [`controls_escaped`] escapes written as a JSON `\u` escape, so the
/// piped example stays JSON and prints no control or format character.
/// `serde_json` escapes only the controls below U+0020, which leaves DEL,
/// the C1 controls and the format characters, such as U+202E, raw.
fn json_escaped(json: &str) -> String {
    let mut escaped = String::with_capacity(json.len());
    let mut bytes = [0; 4];
    for character in json.chars() {
        let one = character.encode_utf8(&mut bytes);
        if controls_escaped(one) == *one {
            escaped.push(character);
            continue;
        }
        let mut units = [0; 2];
        for unit in character.encode_utf16(&mut units) {
            let _ = write!(escaped, "\\u{unit:04x}");
        }
    }
    escaped
}

/// The heading of the one example `-h` of a grafted command prints.
pub(super) const EXAMPLE: &str = "Example";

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
pub(crate) fn helping(arguments: &[OsString]) -> bool {
    (arguments.iter()).any(|word| matches!(word.to_str(), Some("-h" | "--help" | "help")))
}

/// Whether `arguments` ask for `-h` and not for `--help` or `help`.
pub(super) fn short_only(arguments: &[OsString]) -> bool {
    let asks = |asked: &[&str]| {
        (arguments.iter()).any(|word| word.to_str().is_some_and(|word| asked.contains(&word)))
    };
    asks(&["-h"]) && !asks(&["--help", "help"])
}

/// The short help of `offered`, called as `name`, whose flags are `flags`:
/// a usage line naming each required flag and one example. The example gives each required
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
    if let Some(required) = required
        && required.iter().all(flagged)
    {
        let given = (flags.iter().filter(|flag| flag.required)).chain(
            flags
                .iter()
                .filter(|flag| !flag.required && also.contains(&flag.name.as_str())),
        );
        return Short {
            usage,
            given: given
                .map(|flag| (flag.name.clone(), flag.example.clone()))
                .collect(),
            ..Short::default()
        };
    }
    let smallest = helping.then(|| offered.input.smallest()).flatten();
    Short {
        usage,
        piped: true,
        smallest: smallest.map(ToString::to_string),
        placeholders: if smallest.is_some() {
            offered.input.smallest_placeholders().to_vec()
        } else {
            Vec::new()
        },
        ..Short::default()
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
