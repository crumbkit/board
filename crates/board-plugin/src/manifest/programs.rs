//! `programs` in plugin.json: the external programs a shipped plugin's
//! starlark code may run through `board.run` (docs/plugins/starlark.md,
//! Programs). Each declaration is frozen when Board reads the manifest:
//! code fills only its typed placeholders, and no shell runs.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use board_model::CapabilityName;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::{ManifestError, Timeout, VariableName};

/// A program as a declaration names it: a bare file name, looked up on
/// `PATH`, or an absolute path. The shared shape
/// [`crate::shape::ProgramName`] gives its schema.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct ProgramName(String);

impl ProgramName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProgramName {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let plain = !text.is_empty()
            && !text
                .bytes()
                .any(|byte| byte == 0 || byte.is_ascii_whitespace());
        let bare = !text.contains('/') && text != "." && text != "..";
        let absolute = text.starts_with('/');
        if plain && (bare || absolute) {
            Ok(Self(text))
        } else {
            Err(format!(
                "{text:?} is not a program: name a file on PATH, such as git, or an absolute path, such as /usr/bin/git"
            ))
        }
    }
}

impl FromStr for ProgramName {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Self::try_from(text.to_owned())
    }
}

impl fmt::Display for ProgramName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// What a declaration runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// A program, with the declaration's arguments.
    Program(ProgramName),
    /// The agent whose argv the variable holds, as `board_ops::agent`
    /// reads it, given the call's `stdin` as its prompt.
    Agent(VariableName),
}

/// What a placeholder admits.
#[derive(Clone, Debug)]
pub enum Kind {
    /// An absolute path with no `.` or `..` segment.
    Path,
    /// A whole number.
    Integer,
    /// A string the regex matches whole.
    Pattern(regex::Regex),
}

/// One argument: a literal, or a placeholder the code fills by name.
#[derive(Clone, Debug)]
enum Argument {
    Literal(String),
    Placeholder(String),
}

/// One declared program: what it runs, its arguments, the placeholder that
/// names its working directory, and how long it may run.
#[derive(Clone, Debug)]
pub struct Declaration {
    pub runs: Runs,
    arguments: Vec<Argument>,
    /// Each placeholder by name, the directory's among them.
    placeholders: BTreeMap<String, Kind>,
    directory: Option<String>,
    pub timeout: Option<Duration>,
}

/// A declaration filled from a call's placeholders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub arguments: Vec<String>,
    /// The working directory; none runs the program in a new empty one.
    pub directory: Option<PathBuf>,
}

/// A call's placeholders that a declaration refuses.
#[derive(Debug, thiserror::Error)]
pub enum InputError {
    #[error("the declaration has the placeholder {name}, which the call does not fill")]
    Missing { name: String },
    #[error("the call fills {name}, which the declaration has no placeholder for")]
    Unknown { name: String },
    #[error("the placeholder {name} takes {wanted}, and the call gives {given}")]
    Kind {
        name: String,
        wanted: &'static str,
        given: String,
    },
}

impl InputError {
    /// The placeholder at fault.
    pub fn placeholder(&self) -> &str {
        match self {
            Self::Missing { name } | Self::Unknown { name } | Self::Kind { name, .. } => name,
        }
    }
}

/// Whether `text` is an absolute path with no `.` or `..` segment and no NUL.
fn plain_path(text: &str) -> bool {
    text.starts_with('/')
        && !text.contains('\0')
        && text
            .split('/')
            .all(|segment| segment != "." && segment != "..")
}

impl Kind {
    /// `value` as the argument this kind admits, or what it is instead.
    fn admit(&self, value: &Value) -> Result<String, &'static str> {
        match (self, value) {
            (Self::Path, Value::String(text)) if plain_path(text) => Ok(text.clone()),
            (Self::Path, _) => Err("an absolute path with no . or .. segment"),
            (Self::Integer, Value::Number(number)) if number.is_i64() || number.is_u64() => {
                Ok(number.to_string())
            }
            (Self::Integer, _) => Err("a whole number"),
            (Self::Pattern(regex), Value::String(text))
                if !text.contains('\0') && regex.is_match(text) =>
            {
                Ok(text.clone())
            }
            (Self::Pattern(_), _) => Err("a string its pattern matches whole"),
        }
    }
}

impl Declaration {
    /// The arguments and directory `given` fills, each placeholder given
    /// once and admitted by its kind.
    pub fn fill(&self, given: &Map<String, Value>) -> Result<Filled, InputError> {
        if let Some(name) = given
            .keys()
            .find(|name| !self.placeholders.contains_key(*name))
        {
            return Err(InputError::Unknown { name: name.clone() });
        }
        let mut values = BTreeMap::new();
        for (name, kind) in &self.placeholders {
            let value = given
                .get(name)
                .ok_or_else(|| InputError::Missing { name: name.clone() })?;
            let admitted = kind.admit(value).map_err(|wanted| InputError::Kind {
                name: name.clone(),
                wanted,
                given: value.to_string(),
            })?;
            values.insert(name.as_str(), admitted);
        }
        let arguments = (self.arguments.iter())
            .map(|argument| match argument {
                Argument::Literal(text) => text.clone(),
                Argument::Placeholder(name) => values[name.as_str()].clone(),
            })
            .collect();
        let directory = (self.directory.as_deref()).map(|name| PathBuf::from(&values[name]));
        Ok(Filled {
            arguments,
            directory,
        })
    }
}

/// A plugin's declared programs, each under the attribute its code names
/// it by: its name with `_` for `-`, as a capability's function is named.
#[derive(Clone, Debug, Default)]
pub struct Programs(BTreeMap<String, (CapabilityName, Declaration)>);

impl Programs {
    /// The attribute of each declared program, in order.
    pub fn attributes(&self) -> Vec<&str> {
        self.0.keys().map(String::as_str).collect()
    }

    /// The program the code names `attribute`, with its declared name.
    pub fn attribute(&self, attribute: &str) -> Option<(&CapabilityName, &Declaration)> {
        self.0
            .get(attribute)
            .map(|(name, declared)| (name, declared))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawDeclaration {
    #[serde(default)]
    program: Option<ProgramName>,
    #[serde(default)]
    agent: Option<VariableName>,
    #[serde(default)]
    args: Vec<RawArgument>,
    #[serde(default)]
    directory: Option<String>,
    #[serde(default)]
    timeout: Option<Timeout>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawArgument {
    Literal(String),
    Placeholder(RawPlaceholder),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlaceholder {
    name: String,
    kind: RawKind,
    #[serde(default)]
    pattern: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawKind {
    Path,
    Integer,
    Pattern,
}

/// Whether `text` can be a keyword argument of `board.run`: a lowercase
/// identifier other than `stdin`, which carries the program's input.
fn keyword(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        && text != "stdin"
}

/// The declarations `raw` holds, each checked, or why one is refused.
pub(super) fn read(
    raw: BTreeMap<CapabilityName, RawDeclaration>,
) -> Result<Programs, ManifestError> {
    let mut programs = BTreeMap::new();
    for (name, declared) in raw {
        let refused = |why: String| ManifestError::Program {
            name: name.clone(),
            why,
        };
        if !name
            .as_str()
            .starts_with(|first: char| first.is_ascii_lowercase())
        {
            return Err(refused(
                "its name must start with a letter, since code names it as programs.<name>"
                    .to_owned(),
            ));
        }
        let declaration = declaration(declared).map_err(refused)?;
        let attribute = name.as_str().replace('-', "_");
        programs.insert(attribute, (name, declaration));
    }
    Ok(Programs(programs))
}

fn declaration(raw: RawDeclaration) -> Result<Declaration, String> {
    let runs = match (raw.program, raw.agent) {
        (Some(program), None) => Runs::Program(program),
        (None, Some(variable)) => {
            if !raw.args.is_empty() || raw.directory.is_some() {
                return Err(
                    "an agent takes no args or directory; its variable holds its argv".to_owned(),
                );
            }
            Runs::Agent(variable)
        }
        _ => return Err("name exactly one of program and agent".to_owned()),
    };
    let mut placeholders = BTreeMap::new();
    let mut arguments = Vec::with_capacity(raw.args.len());
    for argument in raw.args {
        match argument {
            RawArgument::Literal(text) => arguments.push(Argument::Literal(text)),
            RawArgument::Placeholder(placeholder) => {
                let name = placeholder.name.clone();
                if !keyword(&name) {
                    return Err(format!(
                        "the placeholder {name:?} is not a lowercase identifier other than stdin"
                    ));
                }
                let kind = kind(placeholder)?;
                if placeholders.insert(name.clone(), kind).is_some() {
                    return Err(format!("the placeholder {name} appears twice"));
                }
                arguments.push(Argument::Placeholder(name));
            }
        }
    }
    if let Some(directory) = &raw.directory {
        match placeholders.get(directory) {
            Some(Kind::Path) => {}
            Some(_) => {
                return Err(format!(
                    "the directory {directory} is not a path placeholder"
                ));
            }
            None if keyword(directory) => {
                placeholders.insert(directory.clone(), Kind::Path);
            }
            None => {
                return Err(format!(
                    "the directory {directory:?} is not a lowercase identifier other than stdin"
                ));
            }
        }
    }
    Ok(Declaration {
        runs,
        arguments,
        placeholders,
        directory: raw.directory,
        timeout: raw
            .timeout
            .map(|Timeout(seconds)| Duration::from_secs(seconds.into())),
    })
}

fn kind(placeholder: RawPlaceholder) -> Result<Kind, String> {
    let name = &placeholder.name;
    match (placeholder.kind, placeholder.pattern) {
        (RawKind::Pattern, Some(pattern)) => regex::Regex::new(&format!("^(?:{pattern})$"))
            .map(Kind::Pattern)
            .map_err(|error| format!("the pattern of {name} does not compile: {error}")),
        (RawKind::Pattern, None) => Err(format!("the pattern placeholder {name} has no pattern")),
        (RawKind::Path | RawKind::Integer, Some(_)) => Err(format!(
            "only a pattern placeholder has a pattern, and {name} is not one"
        )),
        (RawKind::Path, None) => Ok(Kind::Path),
        (RawKind::Integer, None) => Ok(Kind::Integer),
    }
}

#[cfg(test)]
mod tests;
