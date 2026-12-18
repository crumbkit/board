//! The short help of a grafted command, which `-h` prints: one usage line
//! naming the required flags, those flags, one example, and a line that
//! sends the reader to `--help` for every flag. Board builds it only after
//! clap has said that the command line asked for `-h`, so a call that runs
//! never builds it.

use std::ffi::OsString;

use board_model::is_hidden;
use board_plugin::Capability;
use serde_json::Value;

use super::{Flag, Holds};

/// What `-h` of a grafted command prints besides its flags: the usage line
/// naming the required flags, which flags are required, and the text after
/// them.
pub(super) struct Short {
    /// The usage line, when the input schema requires a flag.
    pub(super) usage: Option<String>,
    /// The names of the flags the input schema requires, which `-h` lists
    /// under their own heading.
    pub(super) required: Vec<String>,
    /// What `-h` prints after the flags: how it takes stdin, when the
    /// example pipes it, the example, and the line that sends the reader to
    /// `--help`.
    pub(super) after: String,
}

/// The heading of the one example `-h` of a grafted command prints.
const EXAMPLE: &str = "Example";

/// The most names the short help reads from `required`. A schema that
/// requires more gives the example as JSON on stdin.
const MAX_NAMES: usize = 64;

/// The longest value, in bytes, the example gives a flag; a longer one is
/// replaced by the flag's name in angle brackets.
const MAX_EXAMPLE: usize = 200;

/// The most bytes of a description read for the word after `such as`.
const MAX_SUCH_AS: usize = 2_048;

/// The characters besides ASCII letters and digits that an example value
/// may hold and still print as it is.
const PLAIN: &str = "._-/:@,=+";

/// The placeholder of the piped example's JSON when the smallest input
/// cannot print as it is.
const JSON: &str = "<json>";

/// Whether `arguments` ask for `-h` and not for `--help` or `help`, the
/// only command lines whose help page is the short one.
pub(crate) fn short_only(arguments: &[OsString]) -> bool {
    let asks = |asked: &[&str]| {
        (arguments.iter()).any(|word| word.to_str().is_some_and(|word| asked.contains(&word)))
    };
    asks(&["-h"]) && !asks(&["--help", "help"])
}

/// The short help of `offered`, called as `name`, whose flags are `flags`.
/// The example gives each required flag when every required property is a
/// flag, and otherwise pipes the smallest input the schema admits to the
/// command.
pub(super) fn short(name: &str, offered: &Capability, flags: &[Flag]) -> Short {
    #[cfg(test)]
    BUILT.with(|built| built.set(built.get() + 1));
    let document = offered.input.document();
    let required = document.get("required").and_then(Value::as_array);
    let required: Option<Vec<&str>> = match required {
        Some(required) if required.len() > MAX_NAMES => None,
        required => Some(
            (required.into_iter().flatten())
                .filter_map(Value::as_str)
                .collect(),
        ),
    };
    let names = required.clone().unwrap_or_default();
    let flagged: Vec<&Flag> = (flags.iter())
        .filter(|flag| names.contains(&flag.name.as_str()))
        .collect();
    let usage = (flagged.iter()).map(|flag| {
        let many = if flag.holds == Holds::List { "..." } else { "" };
        format!("--{0} <{0}>{many}", flag.name)
    });
    let usage: Vec<String> = usage.collect();
    let usage =
        (!usage.is_empty()).then(|| format!("board call {name} {} [OPTIONS]", usage.join(" ")));
    let command = format!("board call {name}");
    let every = required.is_some_and(|required| {
        (required.iter()).all(|name| flags.iter().any(|flag| flag.name == *name))
    });
    let (stdin, example) = if every {
        let words = (flagged.iter()).flat_map(|flag| {
            let schema = document.pointer(&format!("/properties/{}", flag.name));
            let value = example_value(&flag.name, schema.unwrap_or(&Value::Null), flag.holds);
            [format!("--{}", flag.name), value]
        });
        (
            "",
            std::iter::once(command.clone())
                .chain(words)
                .collect::<Vec<_>>()
                .join(" "),
        )
    } else {
        let json = offered.input.smallest().map(Value::to_string);
        let json = json.filter(|json| quotable(json));
        let json = json.as_deref().unwrap_or(JSON);
        (
            "Give the input as JSON on stdin.\n\n",
            format!("printf '%s' '{json}' | {command}"),
        )
    };
    Short {
        usage,
        required: flagged.iter().map(|flag| flag.name.clone()).collect(),
        after: format!("{stdin}{EXAMPLE}:\n  {example}\n\n`{command} --help` lists every flag."),
    }
}

/// Whether `json` prints between single quotes as it is: it holds no
/// single quote, no backslash, and no character that [`is_hidden`] names.
fn quotable(json: &str) -> bool {
    !json.contains(['\'', '\\']) && !json.chars().any(is_hidden)
}

/// Whether `value` prints in an example as it is: ASCII letters, digits
/// and [`PLAIN`] only, at most [`MAX_EXAMPLE`] bytes, and not starting with
/// `-` or `=`.
fn plain(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_EXAMPLE
        && !value.starts_with(['-', '='])
        && (value.chars()).all(|c| c.is_ascii_alphanumeric() || PLAIN.contains(c))
}

/// The value an example gives the property `schema` names `name`: its
/// first `examples` value, else for a boolean `true` and for a number the
/// value [`number`] gives, else its first `enum` value, else the first word its
/// description gives after `such as`. A value that is not [`plain`], or
/// that the schema does not give, prints as the name in angle brackets.
pub(super) fn example_value(name: &str, schema: &Value, holds: Holds) -> String {
    let item = match holds {
        Holds::List => schema.get("items").unwrap_or(schema),
        _ => schema,
    };
    let given = given(item, schema, holds);
    given
        .filter(|value| plain(value))
        .unwrap_or_else(|| format!("<{name}>"))
}

/// The value [`example_value`] reads from the schema, before it checks
/// that the value is plain.
fn given(item: &Value, schema: &Value, holds: Holds) -> Option<String> {
    let examples = item.get("examples").or_else(|| schema.get("examples"));
    if let Some(first) = examples
        .and_then(Value::as_array)
        .and_then(|all| all.first())
    {
        let first = match first {
            Value::Array(items) => items.first()?,
            other => other,
        };
        return match first {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            Value::Bool(truth) => Some(truth.to_string()),
            _ => None,
        };
    }
    match holds {
        Holds::Boolean => return Some("true".to_owned()),
        Holds::Number => return number(item),
        Holds::Text | Holds::List => {}
    }
    if let Some(choices) = item.get("enum").and_then(Value::as_array) {
        return choices.first()?.as_str().map(str::to_owned);
    }
    let description = schema.get("description").and_then(Value::as_str)?;
    let description = &description[..description.floor_char_boundary(MAX_SUCH_AS)];
    let (_, rest) = description.split_once("such as ")?;
    let word = rest.split_whitespace().next()?;
    let word = (word.trim_end_matches([',', '.', ';', ':', ')'])).trim_matches(['`', '\'']);
    Some(word.to_owned())
}

/// 2^53: every whole number of smaller magnitude is exact as an f64.
const MAX_WHOLE: f64 = 9_007_199_254_740_992.0;

/// The `minimum`, `exclusiveMinimum`, `maximum`, `exclusiveMaximum` and
/// `multipleOf` a number property's schema states.
struct Bounds<T> {
    minimum: Option<T>,
    above: Option<T>,
    maximum: Option<T>,
    below: Option<T>,
    step: Option<T>,
}

impl<T> Bounds<T> {
    /// The bounds of `schema`, each read by `read`; `None` when a bound
    /// `read` cannot take.
    fn read(schema: &Value, read: impl Fn(&serde_json::Number) -> Option<T>) -> Option<Self> {
        let rule = |key: &str| {
            (schema.get(key))
                .map(|rule| rule.as_number().and_then(&read).ok_or(()))
                .transpose()
        };
        Some(Bounds {
            minimum: rule("minimum").ok()?,
            above: rule("exclusiveMinimum").ok()?,
            maximum: rule("maximum").ok()?,
            below: rule("exclusiveMaximum").ok()?,
            step: rule("multipleOf").ok()?,
        })
    }
}

/// The value an example gives the number property `schema`, which meets
/// each of its `minimum`, `exclusiveMinimum`, `maximum`, `exclusiveMaximum`
/// and `multipleOf`, and is whole when its type is `integer`. It tries the
/// least value its lower bounds admit, or 1 when it states none, then the
/// first multiple of a whole `multipleOf` from there, then the greatest
/// whole value its upper bounds admit; `None`, which prints as the name in
/// angle brackets, when none of them meets every rule, a rule is not a
/// number, or a rule of a `number` is a whole number that f64 cannot hold
/// exactly.
fn number(schema: &Value) -> Option<String> {
    if schema.get("type").and_then(Value::as_str) == Some("integer") {
        return whole(schema).map(|value| value.to_string());
    }
    let bounds = Bounds::read(schema, exact_f64)?;
    let meets = |value: f64| {
        value.is_finite()
            && bounds.minimum.is_none_or(|least| value >= least)
            && bounds.above.is_none_or(|least| value > least)
            && bounds.maximum.is_none_or(|most| value <= most)
            && bounds.below.is_none_or(|most| value < most)
            && (bounds.step).is_none_or(|step| step > 0.0 && (value / step).fract() == 0.0)
    };
    let least = match (bounds.minimum, bounds.above) {
        (None, None) => None,
        (minimum, above) => {
            let above = above.map(|least| least.floor() + 1.0);
            minimum.into_iter().chain(above).reduce(f64::max)
        }
    };
    let first = least.unwrap_or(1.0);
    let stepped = (bounds.step)
        .filter(|step| *step > 0.0 && step.fract() == 0.0)
        .map(|step| (first / step).ceil() * step);
    let most = match (bounds.maximum, bounds.below) {
        (None, None) => None,
        (maximum, below) => {
            let below = below.map(|most| most.ceil() - 1.0);
            let maximum = maximum.map(f64::floor);
            maximum.into_iter().chain(below).reduce(f64::min)
        }
    };
    let value = [Some(first), stepped, most.filter(|_| least.is_none())]
        .into_iter()
        .flatten()
        .find(|value| meets(*value))?;
    if value.fract() == 0.0 && value.abs() <= MAX_WHOLE {
        // A whole f64 prints without a fraction; adding 0 turns -0 into 0.
        return Some((value + 0.0).to_string());
    }
    serde_json::Number::from_f64(value).map(|number| number.to_string())
}

/// `number` as an f64, or `None` when it is a whole number that f64 cannot
/// hold exactly, which the validator compares exactly.
fn exact_f64(number: &serde_json::Number) -> Option<f64> {
    let value = number.as_f64()?;
    let whole = (number.as_i64().map(i128::from)).or(number.as_u64().map(i128::from));
    let exact = whole.is_none_or(|whole| exact_whole(value) == Some(whole));
    exact.then_some(value)
}

/// `value` as a whole number, exactly, or `None` when it has a fraction or
/// does not fit. A whole f64 prints every digit, without an exponent.
fn exact_whole(value: f64) -> Option<i128> {
    (value.is_finite() && value.fract() == 0.0)
        .then(|| value.to_string().parse().ok())
        .flatten()
}

/// A bound of an `integer` property, exact: a whole JSON number as given,
/// or a fraction of magnitude below 2^53, which f64 holds as written, with
/// the whole numbers next to it.
#[derive(Clone, Copy)]
enum Bound {
    Whole(i128),
    Fraction { value: f64, floor: i128 },
}

impl Bound {
    fn read(number: &serde_json::Number) -> Option<Bound> {
        if let Some(whole) = number.as_i64() {
            return Some(Bound::Whole(whole.into()));
        }
        if let Some(whole) = number.as_u64() {
            return Some(Bound::Whole(whole.into()));
        }
        let value = number.as_f64().filter(|value| value.abs() < MAX_WHOLE)?;
        if let Some(whole) = exact_whole(value) {
            return Some(Bound::Whole(whole));
        }
        let floor = exact_whole(value.floor())?;
        Some(Bound::Fraction { value, floor })
    }

    /// The least whole number at or above this bound.
    fn ceil(self) -> i128 {
        match self {
            Bound::Whole(whole) => whole,
            Bound::Fraction { floor, .. } => floor + 1,
        }
    }

    /// The greatest whole number at or below this bound.
    fn floor(self) -> i128 {
        match self {
            Bound::Whole(whole) => whole,
            Bound::Fraction { floor, .. } => floor,
        }
    }
}

/// The value an example gives the `integer` property `schema`, as
/// [`number`] chooses it, in exact arithmetic and within the range of an
/// integer flag.
fn whole(schema: &Value) -> Option<i64> {
    let bounds = Bounds::read(schema, Bound::read)?;
    let least = (bounds.minimum.map(Bound::ceil))
        .into_iter()
        .chain(bounds.above.map(|least| least.floor() + 1))
        .reduce(i128::max);
    let most = (bounds.maximum.map(Bound::floor))
        .into_iter()
        .chain(bounds.below.map(|most| most.ceil() - 1))
        .reduce(i128::min);
    let step = bounds.step;
    let meets = |value: i128| {
        least.is_none_or(|least| value >= least)
            && most.is_none_or(|most| value <= most)
            && step.is_none_or(|step| match step {
                Bound::Whole(step) => step > 0 && value % step == 0,
                // Below 2^53 a whole number prints as text that parses
                // back to the same f64.
                Bound::Fraction { value: step, .. } => (value.abs() < 1 << 53)
                    .then(|| value.to_string().parse::<f64>().ok())
                    .flatten()
                    .is_some_and(|value| step > 0.0 && (value / step).fract() == 0.0),
            })
    };
    let first = least.unwrap_or(1);
    let stepped = match step {
        Some(Bound::Whole(step)) if step > 0 => Some(first.div_euclid(step) * step)
            .map(|floor| if floor < first { floor + step } else { floor }),
        _ => None,
    };
    let value = [Some(first), stepped, most.filter(|_| least.is_none())]
        .into_iter()
        .flatten()
        .find(|value| meets(*value))?;
    i64::try_from(value).ok()
}

#[cfg(test)]
thread_local! {
    /// How many short help pages this thread built, which the tests read
    /// to see that a call that runs builds none.
    pub(crate) static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
