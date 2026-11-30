//! The record types the plugin ships. Their schemas are generated from
//! these structs; the files under `types/` are those schemas, committed.
//!
//! A record holds what mxv prints about a repository's declarations and
//! nothing else: no value of a variable and no secret reference, which mxv
//! never prints either. Its name is the last segment of its path.

use board_plugin::shape::{Record, Remote, Tag};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `service-map/need/v1`: one `[needs.<name>]` table of a repository's
/// `mxv.toml`, at `/service-map/repos/<remote>/needs/<name>`.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Need {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The remote of the repository that declares the need, in identity
    /// form, such as `example-org/app`.
    #[schemars(with = "Remote")]
    pub consumer: String,
    /// The file of the table, relative to the repository's checkout.
    pub file: String,
    /// The line, counted from 1, of the table's name.
    pub line: u32,
    /// The repository or the contract that provides the need.
    pub provider: Provider,
    /// The port, route, unit or socket of the provider that the need uses.
    pub from: String,
    /// Each provided variable of the repository's starmap files whose bind
    /// names the need.
    pub variables: Vec<Variable>,
}

impl Record for Need {
    const TYPE: &'static str = "service-map/need/v1";
}

/// Who provides a need: a repository by its remote, or a contract that
/// names the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Provider {
    /// The remote of the repository that provides the need.
    Repo(
        /// The provider's remote in identity form, such as
        /// `example-org/dispatcher`.
        #[schemars(with = "Remote")]
        String,
    ),
    /// The contract that names the provider, which no catalogue resolves
    /// yet.
    Contract(
        /// The contract's name.
        String,
    ),
}

/// A provided variable of a starmap file whose bind names a need.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    /// The variable's name, such as `DISPATCHER_URL`.
    pub name: String,
    /// The process whose starmap file declares the variable.
    pub unit: String,
    /// The starmap file, relative to the repository's checkout.
    pub file: String,
    /// Whether the starmap file requires the variable in local mode.
    pub required: bool,
}

/// `service-map/provide/v1`: one port, route, unit or socket that a need's
/// `from` can name in a repository, at
/// `/service-map/repos/<remote>/provides/<name>`.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Provide {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The remote of the repository that provides it, in identity form.
    #[schemars(with = "Remote")]
    pub repo: String,
    /// What it is.
    pub kind: Kind,
    /// The unit that listens on the port or route, is the unit, or serves
    /// the socket; absent for a port that no unit listens on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Where a socket's table declares it; present for a socket only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<Socket>,
}

impl Record for Provide {
    const TYPE: &'static str = "service-map/provide/v1";
}

/// What a need's `from` can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A named port of the manifest.
    Port,
    /// A port that mxv's proxy serves at a stable host name.
    Route,
    /// A process or container.
    Unit,
    /// A socket of a `[provides.<name>]` table.
    Socket,
}

impl Kind {
    /// The kind as the records spell it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Port => "port",
            Self::Route => "route",
            Self::Unit => "unit",
            Self::Socket => "socket",
        }
    }
}

/// A socket's path and the table that declares it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Socket {
    /// The socket's path, relative to the repository's checkout.
    pub path: String,
    /// The file of its table, relative to the repository's checkout.
    pub file: String,
    /// The line, counted from 1, of its table's name.
    pub line: u32,
}
