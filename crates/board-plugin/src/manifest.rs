//! `plugin.json`, a `board/plugin-manifest/v1` document (docs/plugins.md, The
//! manifest).

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

pub use board_model::MANIFEST_TYPE;
use board_model::{
    CapabilityName, Code, JsonError, PluginCode, PluginName, RecordType, parse_json,
};
use board_validate::{Schema, SchemaError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

mod programs;
pub use programs::{Declaration, Filled, InputError, Kind, ProgramName, Programs, Runs};

/// Board's own variables, which it sets for every plugin. A capability's
/// `env` may name none of them. Every plugin also inherits each tool's
/// usage-log switch, such as `TREW_USAGE_LOG` (`call::switch`), which is not
/// listed here: `env` may name one, and Board still passes it once, so
/// naming it is harmless and unnecessary.
pub(crate) const PASSED: [&str; 18] = [
    "PATH",
    "HOME",
    "LANG",
    "TZ",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "BOARD_TIMINGS",
    "BOARD_CALLER_DIR",
    "BOARD_DAY_START",
    "BOARD_CALL_DEPTH",
    "BOARD_PLUGIN",
    "BOARD_BIN",
    "BOARD_CHECK",
    "XDG_STATE_HOME",
    "TRACEPARENT",
    "TRACESTATE",
    "BOARD_USAGE_LOG",
];

/// An environment variable's name: ASCII letters, digits and underscores,
/// not starting with a digit, and none of Board's own variables
/// (`PASSED`). A tool's usage-log switch, such as `TREW_USAGE_LOG`, is
/// admitted, though every plugin already inherits it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct VariableName(String);

impl VariableName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for VariableName {
    type Error = VariableNameError;

    fn try_from(text: String) -> Result<Self, VariableNameError> {
        let mut bytes = text.bytes();
        let first = bytes.next();
        if !(first.is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'))
        {
            Err(VariableNameError::Shape { text })
        } else if PASSED.contains(&text.as_str()) {
            Err(VariableNameError::Board { text })
        } else {
            Ok(Self(text))
        }
    }
}

impl FromStr for VariableName {
    type Err = VariableNameError;

    fn from_str(text: &str) -> Result<Self, VariableNameError> {
        Self::try_from(text.to_owned())
    }
}

impl From<VariableName> for String {
    fn from(name: VariableName) -> Self {
        name.0
    }
}

/// The longest `timeout` a capability may set, in seconds: an hour.
const MAX_TIMEOUT: u32 = 3600;

/// A capability's time limit: whole seconds from 1 to [`MAX_TIMEOUT`].
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "u32")]
struct Timeout(u32);

impl TryFrom<u32> for Timeout {
    type Error = String;

    fn try_from(seconds: u32) -> Result<Self, String> {
        if (1..=MAX_TIMEOUT).contains(&seconds) {
            Ok(Self(seconds))
        } else {
            Err(format!(
                "a timeout of {seconds} seconds is outside 1 to {MAX_TIMEOUT}; set one in that range, \
                 or split the capability's work into calls that each finish within an hour"
            ))
        }
    }
}

/// Text that is not an environment variable's name, or names one Board sets.
#[derive(Debug, thiserror::Error)]
pub enum VariableNameError {
    #[error(
        "{text:?} is not a variable name: use ASCII letters, digits and underscores, not starting with a digit"
    )]
    Shape { text: String },
    #[error(
        "{text:?} is a variable Board sets for every plugin; remove it from env, since the plugin \
         already sees Board's value"
    )]
    Board { text: String },
}

/// `MAJOR.MINOR.PATCH`, each part ASCII digits.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version(String);

impl Version {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Version {
    type Error = VersionError;

    fn try_from(text: String) -> Result<Self, VersionError> {
        let parts: Vec<&str> = text.split('.').collect();
        if parts.len() == 3
            && parts
                .iter()
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            Ok(Self(text))
        } else {
            Err(VersionError { text })
        }
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.0
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Text that is not a version.
#[derive(Debug, thiserror::Error)]
#[error("{text:?} is not a version: use MAJOR.MINOR.PATCH in digits")]
pub struct VersionError {
    text: String,
}

/// The word that runs a plugin's capabilities as a command of their own,
/// such as `gh` in `board gh pr-create`: lowercase ASCII letters.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Alias(String);

impl Alias {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Alias {
    type Error = AliasError;

    fn try_from(text: String) -> Result<Self, AliasError> {
        if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_lowercase()) {
            Ok(Self(text))
        } else {
            Err(AliasError { text })
        }
    }
}

impl From<Alias> for String {
    fn from(alias: Alias) -> Self {
        alias.0
    }
}

impl fmt::Display for Alias {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Text that is not an alias.
#[derive(Debug, thiserror::Error)]
#[error("{text:?} is not an alias: use one word of lowercase ASCII letters, such as gh")]
pub struct AliasError {
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    #[serde(rename = "$type")]
    tag: String,
    name: PluginName,
    version: Version,
    description: String,
    #[serde(default)]
    alias: Option<Alias>,
    #[serde(default)]
    former_names: Vec<PluginName>,
    #[serde(default)]
    removed: Vec<Removed>,
    #[serde(default)]
    run: Vec<String>,
    #[serde(default)]
    metadata: Map<String, Value>,
    #[serde(default)]
    types: Vec<RecordType>,
    #[serde(default)]
    capabilities: Vec<RawCapability>,
    #[serde(default)]
    needs: Vec<PluginName>,
    #[serde(default)]
    programs: BTreeMap<CapabilityName, programs::RawDeclaration>,
    #[serde(default)]
    check: Option<RawCheck>,
}

/// `check` as written: the capability `board check` calls, the codes it
/// reports and the record types it reads.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCheck {
    capability: CapabilityName,
    codes: BTreeMap<String, String>,
    types: Vec<RecordType>,
}

/// The capability `board check` calls for a plugin's own findings
/// (docs/plugins.md, Checks), the codes it may report, each with what it
/// means, and the record types it reads, whose entries key the findings
/// the index keeps.
#[derive(Debug)]
pub struct Check {
    pub capability: CapabilityName,
    pub codes: BTreeMap<String, String>,
    pub types: Vec<RecordType>,
}

/// Refuses a `removed` entry that names no former name, or a capability
/// the plugin still offers, which a call would reach first.
fn removed_of(
    removed: &[Removed],
    former_names: &[PluginName],
    capabilities: &[Capability],
) -> Result<(), ManifestError> {
    for gone in removed {
        if !former_names.contains(&gone.former) {
            let name = gone.former.clone();
            return Err(ManifestError::RemovedFormer { name });
        }
        let offered = |name: &&CapabilityName| capabilities.iter().any(|c| c.name == **name);
        if let Some(name) = gone.capabilities.iter().find(offered) {
            let name = name.clone();
            return Err(ManifestError::RemovedOffered { name });
        }
    }
    Ok(())
}

/// `raw` read against `capabilities`: it names one of them whose
/// `readOnlyHint` is true, and each code is the plugin's own.
fn check_of(
    raw: RawCheck,
    plugin: &PluginName,
    capabilities: &[Capability],
) -> Result<Box<Check>, ManifestError> {
    let offered = (capabilities.iter()).find(|offered| offered.name == raw.capability);
    let Some(offered) = offered else {
        return Err(ManifestError::CheckCapability {
            capability: raw.capability,
        });
    };
    let read_only = (offered.annotations.as_ref()).and_then(|hints| hints.read_only_hint);
    if read_only != Some(true) {
        return Err(ManifestError::CheckWrites {
            capability: raw.capability,
        });
    }
    let foreign = |code: &&String| PluginCode::parse(plugin, (*code).clone()).is_err();
    if let Some(code) = raw.codes.keys().find(foreign) {
        return Err(ManifestError::CheckCode {
            code: code.clone(),
            plugin: plugin.clone(),
        });
    }
    Ok(Box::new(Check {
        capability: raw.capability,
        codes: raw.codes,
        types: raw.types,
    }))
}

/// An MCP Tool object (MCP 2025-11-25), with `description` and both schemas
/// required, and `icons` and `execution` refused.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawCapability {
    name: CapabilityName,
    #[serde(default)]
    title: Option<String>,
    description: String,
    input_schema: Value,
    output_schema: Value,
    #[serde(default)]
    annotations: Option<Annotations>,
    #[serde(default, rename = "_meta")]
    meta: Map<String, Value>,
    #[serde(default)]
    timeout: Option<Timeout>,
    #[serde(default)]
    env: Vec<VariableName>,
}

/// MCP's `ToolAnnotations`: hints Board stores. Board acts on `read_only_hint`
/// alone, by keeping a built-in plugin's snapshots through a call to it.
/// `board commands list` reports all but `title` as a capability's effects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Annotations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// Capabilities that a plugin's former name offered and no plugin offers
/// now, with the release that removed them and what to do instead.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Removed {
    /// The former name the capabilities were called through.
    pub former: PluginName,
    pub capabilities: Vec<CapabilityName>,
    pub release: String,
    /// What replaces them, as the hint of the refusal.
    pub instead: String,
}

/// A plugin's manifest, its schemas compiled.
#[derive(Debug)]
pub struct Manifest {
    pub name: PluginName,
    pub version: Version,
    pub description: String,
    /// The word that runs its capabilities, as `board <alias> <capability>`.
    pub alias: Option<Alias>,
    /// The names the plugin had before it was renamed, which `board call`,
    /// the plugin's word and a board's `plugins` still reach it by.
    pub former_names: Vec<PluginName>,
    /// The capabilities a former name once offered that no plugin offers now.
    pub removed: Vec<Removed>,
    /// The program and its arguments; empty only for a built-in plugin.
    pub run: Vec<String>,
    pub metadata: Map<String, Value>,
    /// The types whose schemas the plugin ships, each in its own namespace.
    pub types: Vec<RecordType>,
    pub capabilities: Vec<Capability>,
    /// The plugins it needs enabled beside it, which `plugin list` and
    /// `plugin enable` warn about while the board enables none of them.
    pub needs: Vec<PluginName>,
    /// The programs its starlark code may run through `board.run`.
    pub programs: Programs,
    /// The capability `board check` calls for the plugin's own findings.
    pub check: Option<Box<Check>>,
}

#[derive(Debug)]
pub struct Capability {
    pub name: CapabilityName,
    pub title: Option<String>,
    pub description: String,
    pub input: Schema,
    pub output: Schema,
    pub annotations: Option<Annotations>,
    pub meta: Map<String, Value>,
    /// How long a call may run, in place of Board's default limit.
    pub timeout: Option<Duration>,
    /// The variables of Board's environment that a call also receives.
    pub env: Vec<VariableName>,
    /// The record types `_meta.writes` lists.
    pub writes: Vec<RecordType>,
}

/// The key of a capability's `_meta` that lists the record types it writes,
/// such as `["plans/question/v1"]` for `plans.ask`.
pub const WRITES: &str = "writes";

impl Capability {
    /// The record types the capability's `_meta` says it writes, in order,
    /// each one its plugin ships; the manifest refuses any other.
    pub fn writes(&self) -> impl Iterator<Item = &str> {
        self.writes.iter().map(RecordType::as_str)
    }
}

/// The types `meta`'s `writes` lists for `capability`, each one of
/// `shipped`, or the refusal of a list of another shape, an entry that is
/// not a type, or a type the plugin does not ship.
fn writes_of(
    capability: &CapabilityName,
    meta: &Map<String, Value>,
    shipped: &[RecordType],
) -> Result<Vec<RecordType>, ManifestError> {
    let Some(listed) = meta.get(WRITES) else {
        return Ok(Vec::new());
    };
    let shape = || ManifestError::WritesShape {
        capability: capability.clone(),
    };
    let entries = listed.as_array().ok_or_else(shape)?;
    let mut writes = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = entry.as_str().ok_or_else(shape)?;
        let record_type: RecordType = text.parse().map_err(|_| ManifestError::WritesType {
            capability: capability.clone(),
            text: text.to_owned(),
        })?;
        if !shipped.contains(&record_type) {
            return Err(ManifestError::WritesUnshipped {
                capability: capability.clone(),
                record_type,
            });
        }
        writes.push(record_type);
    }
    Ok(writes)
}

impl Manifest {
    /// Parses the manifest in the directory named `directory`.
    pub fn parse(directory: &str, bytes: &[u8]) -> Result<Self, ManifestError> {
        let value = parse_json(bytes).map_err(|source| ManifestError::Json { source })?;
        let manifest = Self::from_value(value)?;
        if manifest.name.as_str() != directory {
            return Err(ManifestError::Directory {
                name: manifest.name,
                directory: directory.to_owned(),
            });
        }
        Ok(manifest)
    }

    /// Reads a parsed manifest by its content alone, wherever it is stored.
    pub fn from_value(value: Value) -> Result<Self, ManifestError> {
        let manifest = Self::built_in(value, Schema::compile)?;
        if manifest.run.is_empty() {
            return Err(ManifestError::EmptyRun);
        }
        // Only a built-in plugin ships types in a former name's namespace.
        let foreign = (manifest.types.iter()).find(|t| t.namespace() != manifest.name.as_str());
        if let Some(record_type) = foreign {
            let record_type = record_type.clone();
            return Err(ManifestError::ForeignType { record_type });
        }
        Ok(manifest)
    }

    /// Reads the manifest of a plugin built into Board, which runs no
    /// program, so its `run` may be empty or left out. Each capability's
    /// schemas are compiled with `compile`.
    pub fn built_in(value: Value, compile: Compile) -> Result<Self, ManifestError> {
        let raw =
            RawManifest::deserialize(value).map_err(|source| ManifestError::Shape { source })?;
        if raw.tag != MANIFEST_TYPE {
            return Err(ManifestError::Type { found: raw.tag });
        }
        for (at, record_type) in raw.types.iter().enumerate() {
            if record_type.is_reserved() {
                return Err(ManifestError::BoardType {
                    record_type: record_type.clone(),
                });
            }
            // A renamed plugin still ships the types it had under a former name.
            let former =
                (raw.former_names.iter()).any(|name| name.as_str() == record_type.namespace());
            if record_type.namespace() != raw.name.as_str() && !former {
                return Err(ManifestError::ForeignType {
                    record_type: record_type.clone(),
                });
            }
            if raw.types[..at].contains(record_type) {
                return Err(ManifestError::DuplicateType {
                    record_type: record_type.clone(),
                });
            }
        }
        if raw.former_names.contains(&raw.name) {
            return Err(ManifestError::FormerName { name: raw.name });
        }
        let mut capabilities: Vec<Capability> = Vec::with_capacity(raw.capabilities.len());
        for capability in raw.capabilities {
            if capabilities.iter().any(|seen| seen.name == capability.name) {
                return Err(ManifestError::DuplicateCapability {
                    name: capability.name,
                });
            }
            let checked = |document: Value, side| {
                if document.get("type").and_then(Value::as_str) != Some("object") {
                    return Err(ManifestError::NotObject {
                        capability: capability.name.clone(),
                        side,
                    });
                }
                compile(document).map_err(|source| ManifestError::Schema {
                    capability: capability.name.clone(),
                    side,
                    source,
                })
            };
            let writes = writes_of(&capability.name, &capability.meta, &raw.types)?;
            capabilities.push(Capability {
                writes,
                input: checked(capability.input_schema, Side::Input)?,
                output: checked(capability.output_schema, Side::Output)?,
                name: capability.name,
                title: capability.title,
                description: capability.description,
                annotations: capability.annotations,
                meta: capability.meta,
                timeout: capability
                    .timeout
                    .map(|Timeout(seconds)| Duration::from_secs(seconds.into())),
                env: capability.env,
            });
        }
        let check = (raw.check)
            .map(|check| check_of(check, &raw.name, &capabilities))
            .transpose()?;
        removed_of(&raw.removed, &raw.former_names, &capabilities)?;
        Ok(Self {
            check,
            name: raw.name,
            version: raw.version,
            description: raw.description,
            alias: raw.alias,
            former_names: raw.former_names,
            removed: raw.removed,
            run: raw.run,
            metadata: raw.metadata,
            types: raw.types,
            capabilities,
            needs: raw.needs,
            programs: programs::read(raw.programs)?,
        })
    }

    /// The entry of `enabled`, a board's `plugins`, that enables this
    /// plugin: its name, or else a former name.
    pub fn enabling<'e>(&self, enabled: &'e [PluginName]) -> Option<&'e PluginName> {
        (enabled.iter().find(|name| **name == self.name))
            .or_else(|| (enabled.iter()).find(|name| self.former_names.contains(name)))
    }

    /// Keeps only the capabilities named `capability`, when given, that
    /// match every filter.
    pub fn retain(&mut self, capability: Option<&CapabilityName>, filters: &[MetaFilter]) {
        let plugin = &self.metadata;
        self.capabilities.retain(|offered| {
            capability.is_none_or(|name| *name == offered.name)
                && filters
                    .iter()
                    .all(|filter| filter.matches(&offered.meta, plugin))
        });
    }
}

/// How a manifest's schemas are compiled: [`Schema::compile`], or
/// [`Schema::later`] for a plugin built into Board, whose schemas its tests compile.
pub(crate) type Compile = fn(Value) -> Result<Schema, SchemaError>;

/// Which of a capability's schemas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Input,
    Output,
}

impl fmt::Display for Side {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Input => "inputSchema",
            Self::Output => "outputSchema",
        })
    }
}

/// `<key>=<value>`: metadata holding `key` whose value is the string
/// `value`. A capability's `_meta` answers for a key it holds; the plugin's
/// `metadata` answers for the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaFilter {
    key: String,
    value: String,
}

impl MetaFilter {
    fn matches(&self, capability: &Map<String, Value>, plugin: &Map<String, Value>) -> bool {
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

/// A manifest Board refuses.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("the plugin directory holds no readable plugin.json")]
    Missing,
    #[error("the manifest is not strict JSON: {source}")]
    Json { source: JsonError },
    #[error("the manifest is not a plugin manifest: {source}")]
    Shape { source: serde_json::Error },
    #[error("the manifest has $type {found:?}, not {MANIFEST_TYPE}")]
    Type { found: String },
    #[error("plugin.json names {name}, but its directory is {directory:?}")]
    Directory { name: PluginName, directory: String },
    #[error(
        "the manifest names no program in `run`: name the program Board starts for this plugin in `run`, such as [\"bin/<name>\"]; only a plugin built into this Board may leave it out"
    )]
    EmptyRun,
    #[error("the manifest ships type {record_type}, which is outside the plugin's namespace")]
    ForeignType { record_type: RecordType },
    #[error("the manifest ships type {record_type}, but the `board` namespace is Board's own")]
    BoardType { record_type: RecordType },
    #[error("the manifest ships type {record_type} twice")]
    DuplicateType { record_type: RecordType },
    #[error("the manifest offers capability {name} twice")]
    DuplicateCapability { name: CapabilityName },
    #[error("the manifest lists its own name {name} among its former_names")]
    FormerName { name: PluginName },
    #[error("the manifest's removed entry names {name}, which is not among its former_names")]
    RemovedFormer { name: PluginName },
    #[error("the manifest's removed entry names capability {name}, which the plugin still offers")]
    RemovedOffered { name: CapabilityName },
    #[error("the manifest declares the program {name}, which cannot run: {why}")]
    Program { name: CapabilityName, why: String },
    #[error(
        "the manifest capability {capability} has a _meta.writes that is not a list of type names"
    )]
    WritesShape { capability: CapabilityName },
    #[error(
        "the manifest capability {capability} lists {text:?} in _meta.writes, which is not a type such as notes/note/v1"
    )]
    WritesType {
        capability: CapabilityName,
        text: String,
    },
    #[error(
        "the manifest capability {capability} lists {record_type} in _meta.writes, which the plugin does not ship in types"
    )]
    WritesUnshipped {
        capability: CapabilityName,
        record_type: RecordType,
    },
    #[error(
        "the manifest's check names the capability {capability}, which the manifest does not offer"
    )]
    CheckCapability { capability: CapabilityName },
    #[error(
        "the manifest's check names the capability {capability}, whose annotations do not set readOnlyHint to true; a check only reads"
    )]
    CheckWrites { capability: CapabilityName },
    #[error(
        "the manifest's check lists the code {code:?}, which is not {plugin}::<area>::<reason> with the area and reason in lowercase ASCII letters, digits and underscores"
    )]
    CheckCode { code: String, plugin: PluginName },
    #[error("the manifest capability {capability} has an {side} whose root is not an object type")]
    NotObject {
        capability: CapabilityName,
        side: Side,
    },
    #[error("the manifest capability {capability} has an {side} that cannot be used: {source}")]
    Schema {
        capability: CapabilityName,
        side: Side,
        source: SchemaError,
    },
    #[error("the schema the plugin ships for {record_type} at {} is missing or cannot be read", path.display())]
    ShippedMissing {
        record_type: RecordType,
        path: PathBuf,
    },
    #[error("the schema the plugin ships for {record_type} at {} is not strict JSON: {source}", path.display())]
    ShippedJson {
        record_type: RecordType,
        path: PathBuf,
        source: JsonError,
    },
    #[error("the schema the plugin ships for {record_type} at {} does not compile: {source}", path.display())]
    ShippedSchema {
        record_type: RecordType,
        path: PathBuf,
        source: SchemaError,
    },
}

impl ManifestError {
    pub fn code(&self) -> Code {
        match self {
            Self::Missing
            | Self::Json { .. }
            | Self::Shape { .. }
            | Self::Type { .. }
            | Self::Directory { .. }
            | Self::EmptyRun
            | Self::ForeignType { .. }
            | Self::BoardType { .. }
            | Self::DuplicateType { .. }
            | Self::DuplicateCapability { .. }
            | Self::FormerName { .. }
            | Self::RemovedFormer { .. }
            | Self::RemovedOffered { .. }
            | Self::Program { .. }
            | Self::WritesShape { .. }
            | Self::WritesType { .. }
            | Self::WritesUnshipped { .. }
            | Self::CheckCapability { .. }
            | Self::CheckWrites { .. }
            | Self::CheckCode { .. }
            | Self::NotObject { .. }
            | Self::Schema { .. }
            | Self::ShippedMissing { .. }
            | Self::ShippedJson { .. }
            | Self::ShippedSchema { .. } => Code::PluginBadManifest,
        }
    }
}

#[cfg(test)]
mod tests;
