//! `board/put-report/v2`, which Board 0.2.0 and earlier print: each write
//! carried `degraded`, one finding or `null`, where v3 carries `warnings`.

use serde::{Deserialize, Serialize};

use super::Location;
use crate::report::Data;

/// The data of a `board/put-report/v2`, whose writes are v2 writes.
pub type PutReport = super::PutReport<Write>;

/// The v2 report's id is only its `Data` schema: an inherent `SCHEMA` here
/// would make the v3 report's `PutReport::SCHEMA` ambiguous.
impl Data for PutReport {
    const SCHEMA: &'static str = "board/put-report/v2";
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
