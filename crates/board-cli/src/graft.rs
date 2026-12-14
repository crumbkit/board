//! `board call <plugin>.<capability>` with the capability's input as flags
//! (docs/plugins.md, Calling a capability).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;

use board_model::{Code, LogicalPath};
use board_ops::{Board, BuiltIn, PluginState};
use board_plugin::{Capability, Manifest, Target};
use clap::builder::{BoolValueParser, PossibleValue, StringValueParser};
use clap::builder::{TypedValueParser, ValueParser};
use clap::error::ErrorKind;
use clap::{Arg, ArgAction, ArgMatches, Command, FromArgMatches};
use crumbkit::Tool;
use crumbkit::help::{Effects, RuntimeLeaf};
use serde_json::{Map, Value};

use crate::render::{CALL_REPORT, TOOL};
use crate::run::{Cli, Prefix};
use crate::stdin::Input;

mod short;
mod stdin;

use short::{Short, example_value, helping, short};

/// The target a command line names after `call`, and the description, the
/// flags and the help on stdin of the capability an installed plugin offers
/// under that name.
pub(crate) struct Grafted {
    name: String,
    offered: Option<(String, Vec<Flag>, String, Effects)>,
    /// Whether an input property can go only on stdin.
    stdin: bool,
    /// What `-h` prints after the required flags, and the words after
    /// `board call <name>` of the one example its help shows.
    short: Short,
}

/// The long flags that a grafted command takes for itself, which no input
/// property can be.
pub(crate) const RESERVED_FLAGS: &[&str] = &[
    "capability",
    "fields",
    "full",
    "help",
    "json",
    "long",
    "no-input",
    "stdin",
];

/// The most bytes of a property's description a flag's help gives; a
/// longer one is cut there and ends in `…`.
const MAX_FLAG_HELP: usize = 1_500;

/// `text` cut to at most `most` bytes at a character boundary, ending in
/// `…` when cut, found without reading past the cut.
fn shortened(text: &str, most: usize) -> Cow<'_, str> {
    if text.len() <= most {
        return Cow::Borrowed(text);
    }
    Cow::Owned(format!("{}…", &text[..text.floor_char_boundary(most)]))
}

/// The longest property name, in bytes, that becomes a flag, as a refusal
/// quotes; a longer one goes on stdin, so `-h` never copies it.
const MAX_FLAG_NAME: usize = 1_500;

/// The heading of the flags whose properties the input schema requires.
const REQUIRED: &str = "Required";

/// The id of the flag that reads stdin beside the other flags.
const STDIN_FLAG: &str = "stdin";

/// The id of the lone `-` that reads stdin as [`STDIN_FLAG`] does.
const STDIN_DASH: &str = "-";

/// How a grafted command takes stdin, as its help says.
const STDIN: &str = "Without a flag, Board reads the input as JSON on stdin. With one, Board \
                     reads stdin only when --stdin or - is given, and then each flag replaces \
                     the field of the same name in the JSON object on stdin.";

/// How a grafted command whose input properties are all flags takes stdin.
const NO_STDIN: &str = "Every input property is a flag. Board reads stdin only when --stdin or - \
                        is given, and then each flag replaces the field of the same name in the \
                        JSON object on stdin.";

/// The help of `--stdin`.
const STDIN_HELP: &str = "Read a JSON object on stdin, to its end, and set each flag over it; a \
                          lone - does the same.";

/// The format that marks a string input property as a logical path, which
/// a flag gives relative to the run's prefix.
const PATH_FORMAT: &str = "board-path";

/// How a `bad_input` refusal's help starts when a call given flags left
/// stdin unread because it was given no `--stdin`.
const UNREAD: &str = "Board did not read stdin, because";

/// How a `bad_input` refusal's help ends when a call left stdin unread.
const ADD_STDIN: &str = "add --stdin to merge a JSON object on stdin with the flags";

/// What a path flag's help adds, after its own text without a final `.`.
const RELATIVE: &str = "; a path without a leading / is read from the current directory.";

/// What a boolean flag's help adds, after its own text without a final `.`.
const BARE: &str = "; given bare, it means true";

/// The value name of a boolean flag, whose value may be left out.
const TRUE_OR_FALSE: &str = "true|false";

/// The value of an array flag that, given alone, sends an empty array.
const NONE: &str = "none";

/// What an array flag's help adds, after its own text without a final `.`.
const REPEATED: &str = "; repeat the flag for each value, or give none alone for an empty list.";

/// What an array flag of paths adds, after its own text without a final `.`.
const REPEATED_PATHS: &str = "; repeat the flag for each path, or give none alone for an empty \
                              list; a path without a leading / is read from the current \
                              directory, so give ./none for a path named none.";

/// A flag for one input property.
struct Flag {
    /// The property's name, which is the flag's long name.
    name: String,
    help: String,
    parser: ValueParser,
    /// Whether the property is a logical path, given relative to the prefix.
    path: bool,
    /// What the property holds, which decides how the flag takes values.
    holds: Holds,
    /// Whether the input schema requires the property.
    required: bool,
    /// The value the help's example gives the flag.
    example: String,
}

/// What a flag's property holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// A string, whose value may start with `-`, as a Markdown list item
    /// does.
    Text,
    /// An array of strings, so the flag may be given more than once, each
    /// value one item, which may start with `-`.
    List,
    /// A boolean, so the flag may be given bare.
    Boolean,
    /// An integer or a number, which may be negative.
    Number,
}

/// One value of an array flag: an item, or `none`, which given alone
/// sends an empty array.
#[derive(Clone)]
struct Element(Option<Value>);

/// A grafted command's target, its flags, and whether `--stdin` or `-`
/// asked it to read stdin beside them.
pub(crate) type Called = (Target, Map<String, Value>, bool);

/// A parsed command line, with the target and flags of a grafted command.
pub(crate) struct Parsed {
    pub(crate) cli: Cli,
    pub(crate) grafted: Option<Called>,
}

impl FromArgMatches for Parsed {
    fn from_arg_matches(matches: &ArgMatches) -> Result<Self, clap::Error> {
        let call = matches.subcommand_matches("call");
        let grafted = match call.and_then(ArgMatches::subcommand) {
            Some((name, flags)) => match name.parse() {
                Ok(target) => Some((target, given(flags)?, reads(flags))),
                Err(_) => None,
            },
            None => None,
        };
        Ok(Self {
            cli: Cli::from_arg_matches(matches)?,
            grafted,
        })
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), clap::Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

/// Whether `flags` hold `--stdin` or a lone `-`.
fn reads(flags: &ArgMatches) -> bool {
    let given = |id| matches!(flags.try_get_one::<bool>(id), Ok(Some(true)));
    given(STDIN_FLAG) || matches!(flags.try_contains_id(STDIN_DASH), Ok(true))
}

/// The value of each flag given in `flags`: a scalar flag's one value, or
/// an array flag's values in the order given, with `none` alone as an
/// empty array. `none` beside another value is a usage error. `--stdin`
/// and `-` give no value.
fn given(flags: &ArgMatches) -> Result<Map<String, Value>, clap::Error> {
    let mut given = Map::new();
    for id in flags.ids() {
        let id = id.as_str();
        if id == STDIN_FLAG || id == STDIN_DASH {
            continue;
        }
        if let Ok(Some(value)) = flags.try_get_one::<Value>(id) {
            given.insert(id.to_owned(), value.clone());
        } else if let Ok(Some(elements)) = flags.try_get_many::<Element>(id) {
            let items: Option<Vec<Value>> = elements.map(|element| element.0.clone()).collect();
            let items = match items {
                Some(items) => items,
                None if flags.get_raw_occurrences(id).into_iter().flatten().count() == 1 => {
                    Vec::new()
                }
                None => {
                    return Err(clap::Error::raw(
                        ErrorKind::ArgumentConflict,
                        format!(
                            "--{id} {NONE} means an empty list, so it cannot be given beside \
                             another --{id}\n"
                        ),
                    ));
                }
            };
            given.insert(id.to_owned(), Value::Array(items));
        }
    }
    Ok(given)
}

/// Reads each of `found`'s path flags in `flags` from the prefix `at`, or
/// `/` without one, and each item of its path array flags. A value that
/// does not read as a logical path stays as given, for the input schema to
/// judge.
pub(crate) fn resolve(
    found: Option<&Grafted>,
    flags: &mut Map<String, Value>,
    at: Option<&Prefix>,
) {
    let offered = found.and_then(|found| found.offered.as_ref()).into_iter();
    let Ok(from) = at.cloned().unwrap_or(Ok(LogicalPath::root())) else {
        return;
    };
    let read = |value: &mut Value| {
        if let Value::String(text) = value
            && let Ok(path) = from.join(text)
        {
            *text = path.into();
        }
    };
    for flag in offered
        .flat_map(|(_, flags, ..)| flags)
        .filter(|flag| flag.path)
    {
        match flags.get_mut(&flag.name) {
            Some(Value::Array(items)) => items.iter_mut().for_each(read),
            Some(value) => read(value),
            None => {}
        }
    }
}

/// The `<plugin>.<capability>` that `arguments` name after `call`, from the
/// plugins `built_in` or, after them, those installed in `plugins`.
pub(crate) fn find(
    arguments: &[OsString],
    built_in: BuiltIn,
    plugins: Option<&Path>,
) -> Option<Grafted> {
    let mut words = arguments.iter().filter_map(|word| word.to_str());
    words.position(|word| word == "call")?;
    let (name, plugin, capability) = words.find_map(|word| match word.parse() {
        Ok(Target::Named { plugin, capability }) => Some((word, plugin, capability)),
        _ => None,
    })?;
    // A former name reaches the renamed plugin, as `call` does.
    let answers =
        |manifest: &Manifest| manifest.name == plugin || manifest.former_names.contains(&plugin);
    let manifest = (built_in.0.iter().map(|built| built.manifest()))
        .find(answers)
        .or_else(|| {
            (board_plugin::installed(plugins?).ok()?.into_iter())
                .filter_map(|entry| entry.manifest.ok())
                .find(answers)
        });
    let offered = (manifest.iter().flat_map(|manifest| &manifest.capabilities))
        .find(|offered| offered.name == capability);
    // Board refuses a target nobody offers, whatever its input.
    Some(offered.map_or_else(
        || Grafted {
            name: name.to_owned(),
            offered: None,
            stdin: false,
            short: Short::default(),
        },
        |offered| graft(name, offered, helping(arguments)),
    ))
}

/// Every capability of each plugin that `board` enables, built in or
/// installed in `plugins`, and a note for each enabled plugin whose
/// capabilities cannot be read.
pub(crate) fn enabled(board: &Board, plugins: Option<&Path>) -> (Vec<Grafted>, Vec<String>) {
    let mut notes = Vec::new();
    let listed = board.plugin_list(plugins).or_else(|error| {
        notes.push(format!(
            "{}: the plugins directory cannot be read, so only built-in plugins are listed: {error}",
            error.code()
        ));
        board.plugin_list(None)
    });
    let mut grafted = Vec::new();
    for entry in listed.map_or_default(|listed| listed.plugins) {
        match &entry.state {
            _ if !entry.enabled => {}
            PluginState::Installed(manifest) => {
                grafted.extend((manifest.capabilities.iter()).map(|offered| {
                    graft(&format!("{}.{}", entry.name, offered.name), offered, true)
                }));
            }
            PluginState::BadManifest(error) => notes.push(format!(
                "{}: plugin {} is skipped: {error}",
                error.code(),
                entry.name
            )),
            PluginState::NotInstalled => notes.push(format!(
                "{}: plugin {} is enabled but not installed, so it is skipped",
                Code::PluginNotInstalled,
                entry.name
            )),
            // A board's own plugin runs through `board plugin run`, and
            // `plugin_list` lists none.
            PluginState::Starlark => {}
        }
    }
    (grafted, notes)
}

/// The graft of `offered`, named `name`; its short help is whole if `helping`.
fn graft(name: &str, offered: &Capability, helping: bool) -> Grafted {
    let flags = flags(offered);
    let document = offered.input.document();
    let properties = document.get("properties").and_then(Value::as_object);
    let flagged: BTreeSet<&str> = flags.iter().map(|flag| flag.name.as_str()).collect();
    let rest: Vec<&str> = (properties
        .into_iter()
        .flatten()
        .map(|(name, _)| name.as_str()))
    .filter(|name| !flagged.contains(name))
    .collect();
    // A schema that admits properties it does not name takes them only on stdin.
    let open = document.get("additionalProperties") != Some(&Value::Bool(false))
        || document.get("patternProperties").is_some();
    // A list may still come on stdin, as it did before it was a flag.
    let listed = flags.iter().any(|flag| flag.holds == Holds::List);
    let help = match rest.as_slice() {
        [] if open || listed => STDIN.to_owned(),
        [] => NO_STDIN.to_owned(),
        rest => format!("{STDIN}\n\n{}", stdin::listed(rest, properties)),
    };
    // MCP's hints, with MCP's defaults: a capability that declares none
    // is destructive and open-world, as the `call` leaf declares.
    let hints = offered.annotations.clone().unwrap_or_default();
    let effects = match (hints.read_only_hint, hints.destructive_hint) {
        (Some(true), _) => Effects::read_only(),
        (_, Some(false)) => Effects::additive(),
        _ => Effects::destructive(),
    };
    let effects = match hints.idempotent_hint {
        Some(true) => effects.idempotent(),
        _ => effects,
    };
    let effects = match hints.open_world_hint {
        Some(false) => effects,
        _ => effects.open_world(),
    };
    let short = short(name, offered, &flags, helping);
    Grafted {
        name: name.to_owned(),
        offered: Some((offered.description.clone(), flags, help, effects)),
        stdin: open || listed || !rest.is_empty(),
        short,
    }
}

/// Where the call `found` names with `flags` takes its input: from `stdin`
/// alone when no flag is given and it names no target, or a capability
/// whose schema admits a property that is not a flag. Otherwise, from the
/// flags over a JSON object on `stdin` when `read`, which `--stdin` or `-`
/// asks for, and from the flags alone when not, with stdin unread. Board
/// leaves `stdin` unread for a target nobody offers.
pub(crate) fn input<'a>(
    found: Option<&Grafted>,
    flags: &Map<String, Value>,
    read: bool,
    stdin: &'a mut dyn Read,
) -> Input<'a> {
    if flags.is_empty() && found.is_none_or(|found| found.stdin) {
        return Input::Stdin(stdin);
    }
    if read && found.is_some_and(|found| found.offered.is_some()) {
        return Input::Beside(stdin);
    }
    Input::Flags(unread(found))
}

/// Why Board left stdin unread for the call `found` names, given without
/// `--stdin`, which a `bad_input` refusal adds to its help when stdin is no
/// terminal, or `None` when the call takes no input that stdin could give.
fn unread(found: Option<&Grafted>) -> Option<String> {
    let found = found?;
    let (_, flags, ..) = found.offered.as_ref()?;
    let names = flags
        .iter()
        .map(|flag| format!("--{}", flag.name))
        .collect::<Vec<_>>();
    let names = match names.as_slice() {
        // A capability without flags takes no input beside them.
        [] => return None,
        [.., last] if names.len() > 1 => {
            format!("{} and {last}", names[..names.len() - 1].join(", "))
        }
        _ => names.join(""),
    };
    Some(if found.stdin {
        format!("{UNREAD} a call given flags reads stdin only with --stdin or -; {ADD_STDIN}")
    } else {
        format!(
            "{UNREAD} {} takes every input as a flag and reads stdin only with --stdin or -; \
             give the input as {names}, or {ADD_STDIN}",
            found.name
        )
    })
}

/// Each top-level string, integer, number or boolean input property, and
/// each array whose items are strings, whose name is lowercase letters,
/// digits, `-` and `_`, is at most [`MAX_FLAG_NAME`] bytes long and is not
/// in `RESERVED_FLAGS`. A flag's help is the
/// property's description, or its type; a boolean flag's help says that it
/// may be given bare, and an array flag's that it may be repeated.
fn flags(capability: &Capability) -> Vec<Flag> {
    let document = capability.input.document();
    let required: BTreeSet<&str> = (document.get("required").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let properties = document
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten();
    properties
        .filter(|(name, _)| {
            let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
            name.len() <= MAX_FLAG_NAME
                && name.starts_with(|c: char| c.is_ascii_alphanumeric())
                && name.chars().all(safe)
                && !RESERVED_FLAGS.contains(&name.as_str())
        })
        .filter_map(|(name, property)| {
            let kind = property.get("type")?.as_str()?;
            let many = kind == "array";
            // An array flag takes its items' strings, one per value.
            let item = match property.get("items") {
                Some(items) if many && items.get("type")?.as_str()? == "string" => items,
                _ if many => return None,
                _ => property,
            };
            let path = item.get("format").and_then(Value::as_str) == Some(PATH_FORMAT);
            let choices = item.get("enum").and_then(Value::as_array);
            let choices: Option<Vec<String>> = choices.and_then(|choices| {
                (choices.iter())
                    .map(|choice| choice.as_str().map(str::to_owned))
                    .collect()
            });
            let (parser, holds): (ValueParser, Holds) = match (kind, choices) {
                ("array", choices) => (
                    Items {
                        name: name.clone(),
                        choices,
                        path,
                    }
                    .into(),
                    Holds::List,
                ),
                ("string", choices) => (Text(choices).into(), Holds::Text),
                ("integer", _) => (
                    clap::value_parser!(i64).map(Value::from).into(),
                    Holds::Number,
                ),
                ("number", _) => (
                    StringValueParser::new()
                        .try_map(|text| text.parse::<serde_json::Number>().map(Value::from))
                        .into(),
                    Holds::Number,
                ),
                ("boolean", _) => (
                    BoolValueParser::new().map(Value::from).into(),
                    Holds::Boolean,
                ),
                _ => return None,
            };
            let help = property
                .get("description")
                .and_then(Value::as_str)
                .map_or(Cow::Borrowed(kind), |help| shortened(help, MAX_FLAG_HELP));
            let boolean = kind == "boolean";
            let added = match (path, boolean) {
                _ if many && path => REPEATED_PATHS.to_owned(),
                _ if many => REPEATED.to_owned(),
                (true, _) => RELATIVE.to_owned(),
                // A bare flag sends true, whatever the default.
                (_, true) if property.get("default") == Some(&Value::Bool(true)) => format!(
                    "{BARE}, which is already the default; give --{name} false to turn it off."
                ),
                (_, true) => format!("{BARE}."),
                _ => String::new(),
            };
            let help = help
                .strip_suffix('.')
                .filter(|_| !added.is_empty())
                .unwrap_or(&help);
            Some(Flag {
                name: name.clone(),
                help: format!("{help}{added}"),
                parser,
                path,
                holds,
                required: required.contains(name.as_str()),
                example: example_value(name, property, holds),
            })
        })
        .collect()
}

/// A string flag, whose property's `enum`, if any, lists `.0`, all strings.
/// Help and `commands list` show them, and it takes any string, so the
/// input schema judges the value as it judges stdin.
#[derive(Clone)]
struct Text(Option<Vec<String>>);

impl TypedValueParser for Text {
    type Value = Value;

    fn parse_ref(
        &self,
        command: &Command,
        arg: Option<&Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<Value, clap::Error> {
        StringValueParser::new()
            .parse_ref(command, arg, value)
            .map(Value::from)
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        let choices = self.0.as_ref()?;
        Some(Box::new(
            choices
                .iter()
                .map(|choice| PossibleValue::new(choice.clone())),
        ))
    }
}

/// An array flag's value: one item of the property `name`, whose `enum`, if
/// any, lists `choices`, as [`Text`] takes a string, or `none`. An item of
/// paths that holds a comma is refused, because each path is its own value.
#[derive(Clone)]
struct Items {
    name: String,
    choices: Option<Vec<String>>,
    path: bool,
}

impl TypedValueParser for Items {
    type Value = Element;

    fn parse_ref(
        &self,
        command: &Command,
        arg: Option<&Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<Element, clap::Error> {
        let text = StringValueParser::new().parse_ref(command, arg, value)?;
        if text == NONE {
            return Ok(Element(None));
        }
        if self.path && text.contains(',') {
            let name = &self.name;
            return Err(clap::Error::raw(
                ErrorKind::ValueValidation,
                format!(
                    "--{name} takes one path per value, and {text} holds a comma; repeat \
                     --{name} for each path, as --{name} /a.md --{name} /b.md\n"
                ),
            )
            .with_cmd(command));
        }
        Ok(Element(Some(Value::from(text))))
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        let choices = self.choices.as_ref()?;
        Some(Box::new(
            choices
                .iter()
                .map(|choice| PossibleValue::new(choice.clone())),
        ))
    }
}

/// Rewrites `arguments` so each text flag of `found`, a string or a list of
/// strings, that a word starting with `-` follows is given as
/// `--<flag>=<word>`, so clap reads the word as its value, as in
/// `--proves '- a line'`. A word that is `--` or names a flag the leaf
/// takes, its own or a global one, alone or as
/// `--<flag>=<value>`, is left to clap, which refuses the text flag as
/// given without a value. A value already given as `--<flag>=<value>`
/// and the words after `--` stay as given. Returns Board's command tree
/// `root` with `found` grafted below `call`.
pub(crate) fn joined(
    found: Option<&Grafted>,
    root: Command,
    arguments: &mut Vec<OsString>,
) -> Command {
    let command = command(found.map_or(&[], std::slice::from_ref), root);
    join(found, &command, arguments);
    command
}

/// [`joined`]'s rewrite of `arguments` against `command`.
fn join(found: Option<&Grafted>, command: &Command, arguments: &mut Vec<OsString>) {
    let Some(Grafted {
        name,
        offered: Some((_, flags, ..)),
        ..
    }) = found
    else {
        return;
    };
    let text = |word: &str| {
        let name = word.strip_prefix("--");
        (flags.iter())
            .filter(|flag| matches!(flag.holds, Holds::Text | Holds::List))
            .any(|flag| name == Some(flag.name.as_str()))
    };
    let call = command.find_subcommand("call");
    let leaf = call.and_then(|call| call.find_subcommand(name));
    let globals = [Some(command), call].into_iter().flatten();
    let globals =
        globals.flat_map(|command| command.get_arguments().filter(|arg| arg.is_global_set()));
    let known: Vec<&Arg> = globals
        .chain(leaf.into_iter().flat_map(Command::get_arguments))
        .collect();
    // clap adds help to every command when it builds the tree.
    let flag = |word: &str| {
        if word == "--" {
            return true;
        }
        if let Some(long) = word.strip_prefix("--") {
            let long = long.split_once('=').map_or(long, |(long, _)| long);
            return long == "help" || known.iter().any(|arg| arg.get_long() == Some(long));
        }
        let mut short = word.strip_prefix('-').unwrap_or_default().chars();
        match (short.next(), short.next()) {
            (Some(short), None) => {
                short == 'h' || known.iter().any(|arg| arg.get_short() == Some(short))
            }
            _ => false,
        }
    };
    // The leaf's words start after its target, the first word after `call`
    // that names one, as `find` reads it.
    let Some(after) = arguments.iter().position(|word| word == "call") else {
        return;
    };
    let Some(start) = (arguments.iter().enumerate().skip(after + 1))
        .find(|(_, word)| word.to_str() == Some(name.as_str()))
        .map(|(at, _)| at + 1)
    else {
        return;
    };
    let mut at = start;
    while at + 1 < arguments.len() {
        let (Some(word), Some(next)) = (arguments[at].to_str(), arguments[at + 1].to_str()) else {
            at += 1;
            continue;
        };
        if word == "--" {
            return;
        }
        if text(word) && next.starts_with('-') && !flag(next) {
            let together = format!("{word}={next}");
            arguments.splice(at..=at + 1, [OsString::from(together)]);
        }
        at += 1;
    }
}

/// Board's command tree, with each of `grafted` below `call`. A target
/// that no installed plugin offers takes any words, help among them, so
/// the run reaches Board's refusal of the target.
pub(crate) fn command(grafted: &[Grafted], root: Command) -> Command {
    if grafted.is_empty() {
        return root;
    }
    let leaves = grafted.iter().map(|grafted| {
        let leaf = Command::new(grafted.name.clone());
        match &grafted.offered {
            Some((about, flags, stdin, _)) => {
                // `-h` shows the required flags and one example; `--help`
                // every flag and how stdin is read.
                let leaf = (leaf.about(about.clone()))
                    .after_help(grafted.short.after.clone())
                    .after_long_help(stdin.clone());
                let leaf = match &grafted.short.usage {
                    Some(usage) => leaf.override_usage(usage.clone()),
                    None => leaf,
                };
                let leaf = flags.iter().fold(leaf, |leaf, flag| {
                    let arg = Arg::new(flag.name.clone())
                        .long(flag.name.clone())
                        .value_parser(flag.parser.clone())
                        .allow_negative_numbers(true)
                        .help(flag.help.clone());
                    let arg = if flag.required {
                        arg.help_heading(REQUIRED)
                    } else {
                        arg.hide_short_help(true)
                    };
                    // A bare boolean flag reads as `true`, as `--flag true` does.
                    let arg = if flag.holds == Holds::Boolean {
                        arg.num_args(0..=1)
                            .default_missing_value("true")
                            .value_name(TRUE_OR_FALSE)
                    } else if flag.holds == Holds::List {
                        arg.action(ArgAction::Append)
                    } else {
                        arg
                    };
                    leaf.arg(arg)
                });
                leaf.arg(
                    Arg::new(STDIN_FLAG)
                        .long(STDIN_FLAG)
                        .action(ArgAction::SetTrue)
                        .hide_short_help(true)
                        .help(STDIN_HELP),
                )
                .arg(
                    Arg::new(STDIN_DASH)
                        .value_parser([STDIN_DASH])
                        .value_name(STDIN_DASH)
                        .hide(true),
                )
            }
            // Its words are values; Board refuses the target whatever they are.
            None => leaf.disable_help_flag(true).arg(
                Arg::new("words")
                    .value_parser(StringValueParser::new().map(Value::from))
                    .num_args(0..)
                    .trailing_var_arg(true)
                    .allow_hyphen_values(true),
            ),
        }
    });
    root.mut_subcommand("call", |call| {
        call.subcommand_negates_reqs(true).subcommands(leaves)
    })
}

/// Board's tool record, with a leaf for each of `grafted` that prints a call
/// report, with the effects its capability's hints declare.
pub(crate) fn tool(grafted: &[Grafted]) -> Tool {
    if grafted.is_empty() {
        return TOOL;
    }
    let leaves = grafted.iter().map(|grafted| {
        let about = format!(
            "Call {} with the input its flags give, or else the JSON on stdin, or else {{}}",
            grafted.name
        );
        let leaf = RuntimeLeaf::new(vec!["call".to_owned(), grafted.name.clone()]);
        let leaf = (leaf.example(grafted.short.example.clone(), about)).document(CALL_REPORT);
        match &grafted.offered {
            Some((.., effects)) => leaf.effects(*effects),
            None => leaf,
        }
    });
    TOOL.with_runtime_leaves(leaves.collect())
}
