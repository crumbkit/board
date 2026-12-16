//! `board/put-report/v2`, which Board 0.2.0 and earlier print: each write
//! carried `degraded`, one finding or `null`, where v3 carries `warnings`.

use serde::{Deserialize, Serialize};

use super::{Dropped, Location, Removed, Warning};
use crate::report::Data;

/// The data of a `board/put-report/v2`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutReport {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub absent: Vec<String>,
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<Dropped>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Removed>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    pub writes: Vec<Write>,
}

impl PutReport {
    /// The report's id.
    pub const SCHEMA: &'static str = "board/put-report/v2";
}

impl Data for PutReport {
    const SCHEMA: &'static str = Self::SCHEMA;
}

/// One file a v2 put wrote, and what `board check` found wrong with it,
/// or `null`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Write {
    pub blob: String,
    pub degraded: Option<Degraded>,
    pub display: String,
    pub location: Location,
    pub previous: Option<String>,
}

/// Why a written file is degraded: its code, the JSON pointer at fault or
/// `null`, why, and how many failures the check found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Degraded {
    pub code: String,
    pub failures: u64,
    pub pointer: Option<String>,
    pub reason: String,
}
