//! The short help of a grafted command, which `-h` prints: one usage line
//! naming the required flags, those flags, one example, and a line that
//! sends the reader to `--help` for every flag.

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

/// The short help of `offered`, called as `name`, whose flags are `flags`:
/// a usage line naming each required flag, a last line that sends the
/// reader to `--help`, and one example. The example gives each required
/// flag and each flag the input schema lists in [`EXAMPLE_FLAGS`] when
/// every required property is a flag, and otherwise pipes the smallest
/// input the schema admits to the command.
pub(super) fn short(name: &str, offered: &Capability, flags: &[Flag]) -> Short {
    let document = offered.input.document();
    let names = |keyword: &str| -> Vec<&str> {
        (document.get(keyword).and_then(Value::as_array))
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    };
    let required = names("required");
    let also = names(EXAMPLE_FLAGS);
    let flagged = |property: &&str| flags.iter().any(|flag| flag.name == *property);
    let usage = (flags.iter().filter(|flag| flag.required)).map(|flag| {
        let many = if flag.holds == Holds::List { "..." } else { "" };
        format!("--{0} <{0}>{many}", flag.name)
    });
    let usage: Vec<String> = usage.collect();
    let usage =
        (!usage.is_empty()).then(|| format!("board call {name} {} [OPTIONS]", usage.join(" ")));
    let every = format!("`board call {name} --help` lists every flag.");
    if required.iter().all(flagged) {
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
    let piped = match offered.input.smallest() {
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
        return match first {
            Value::String(text) => text.clone(),
            Value::Array(items) => items.first().map_or_else(
                || first.to_string(),
                |item| {
                    item.as_str()
                        .map_or_else(|| item.to_string(), str::to_owned)
                },
            ),
            other => other.to_string(),
        };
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
        return choice.to_owned();
    }
    let description = schema
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let such = description.split_once("such as ").and_then(|(_, rest)| {
        let word = rest.split_whitespace().next()?;
        let word = word
            .trim_end_matches([',', '.', ';', ':', ')'])
            .trim_matches(['`', '\'']);
        (!word.is_empty()).then(|| word.to_owned())
    });
    such.unwrap_or_else(|| format!("<{name}>"))
}
