//! `changes/conformance/v1`, a critic's comparison of a built page with an
//! agreed design.

use board_plugin::shape::{Accepts, CommitName, Prose, Record, Ref, Slug, Summary, Tag, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::AnyChange;

/// `changes/conformance/v1`: what a critic with a clean context found when
/// it screenshotted the built page and compared it with one version of the
/// artifact the owner agreed.
///
/// It lives at `/changes/<name>/conformance/<n>`. The review gate reads the
/// newest record at the change's head for each mockup version: it passes
/// when every difference it lists has an owner answer, to its question or
/// as its acceptance, and otherwise shows each difference left.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-board-folder" = "/changes/{change}/conformance/"))]
pub(crate) struct ConformanceRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    tag: Tag<Self>,
    /// The change whose build was compared.
    #[schemars(with = "Ref<AnyChange>")]
    change: String,
    /// The mockup, as the plan's Mockups list names it: a URL or a board
    /// path.
    #[schemars(with = "Prose", extend("minLength" = 1))]
    mockup: String,
    /// The version of the mockup the build was compared with.
    #[schemars(with = "Summary")]
    version: String,
    /// The commit the screenshot was taken at.
    #[schemars(with = "CommitName")]
    head: String,
    /// When the comparison was made, in UTC. The newest record at the head
    /// decides the gate.
    #[schemars(with = "Timestamp")]
    at: String,
    /// What was screenshotted: the URL or file of the built page.
    #[schemars(with = "Prose", extend("minLength" = 1))]
    page: String,
    /// Where the screenshot is saved, when it is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    screenshot: Option<String>,
    /// Whether the build matches the version: `match` only when
    /// `differences` is empty.
    verdict: Verdict,
    /// Each element of the version the build lacks or shows differently.
    differences: Vec<Difference>,
}

impl Record for ConformanceRecord {
    const TYPE: &'static str = "changes/conformance/v1";
}

/// The verdict of a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Verdict {
    Match,
    Differs,
}

/// One element the built page lacks or shows differently from the design.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Difference")]
struct Difference {
    /// The difference's name, unique in the record, which an accepting
    /// option's `clears` names. A difference without one cannot be cleared
    /// and stays blocking until the critic writes a new record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Slug>")]
    id: Option<String>,
    /// The element, such as `flow graph` or `status badge`.
    #[schemars(with = "Prose", extend("minLength" = 1))]
    element: String,
    /// Whether the build lacks the element or shows it differently.
    kind: Gap,
    /// What the version shows.
    #[schemars(with = "Prose", extend("minLength" = 1))]
    expected: String,
    /// The question a builder filed because it could not build the element.
    /// The difference stops blocking once the owner's signed answer to it,
    /// whose option's `clears` names this difference, is attached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref>")]
    question: Option<String>,
    /// The owner's answer that accepted the difference, under the change or
    /// under its repository's project. The difference stops blocking once
    /// Board reads that signed answer, attached or not, and its option's
    /// `clears` names this difference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<OwnerAnswer>>")]
    accepted: Option<String>,
    /// What the build shows, when it shows the element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    built: Option<String>,
}

/// How a built element departs from the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Gap {
    Missing,
    Different,
}

/// An answer of the owner's, which the plans plugin owns.
#[derive(Debug)]
enum OwnerAnswer {}

impl Accepts for OwnerAnswer {
    const TYPES: &'static [&'static str] = &["plans/answer/v1", "plans/answer/v2"];
}
