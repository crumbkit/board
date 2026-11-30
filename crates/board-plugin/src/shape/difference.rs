//! A reference to one difference a conformance record lists.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Accepts, Ref, Slug};

/// A `changes/conformance/v1` record, which a [`DifferenceRef`] names.
#[derive(Debug)]
pub enum Conformance {}

impl Accepts for Conformance {
    const TYPES: &'static [&'static str] = &["changes/conformance/v1"];
}

/// One difference a conformance record lists, named by the record and the
/// difference's `id` in it, such as the difference an owner's answer
/// accepts as built.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DifferenceRef {
    /// The conformance record that lists the difference.
    #[schemars(with = "Ref<Conformance>")]
    pub conformance: String,
    /// The difference's `id` in that record.
    #[schemars(with = "Slug")]
    pub difference: String,
}
