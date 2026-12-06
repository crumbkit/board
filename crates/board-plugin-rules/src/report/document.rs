//! The `rules/report/v3` document `report` prints: its record type, whose
//! schema is generated from these structs, and the parts it holds.

use std::collections::BTreeMap;

use board_plugin::shape::{
    CodeName, CommitName, DottedVersion, ObjectId, PathKey, Prose, Record, Remote, Repository,
    Summary, Tag, Timestamp, TypeName, Url,
};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Serialize;
use serde_json::Value;

use crate::records::{Checker, Kind, ShowAt, rule_output_schema};

/// `rules/report/v3`: every rule, group and compliance suite that reaches
/// one repository, what each found, where the repository's own rules differ
/// from the imposed set, and every refusal met while reading them.
///
/// `board rules report` prints one and writes nothing. File paths are from
/// the repository's root, so reports from different boards agree. A reader
/// reads `result`, a group's `state` and a field list through `Open`, so a
/// value a later Board adds reads as unknown. Board 0.1.9 printed
/// `rules/report/v2`, which gives a pattern rule `written` and has no
/// `findings`, `over_level`, `too_deep`, `unreached`, `broken_links`,
/// `missing` or `lacking`, and Board 0.1.3 printed `rules/report/v1`, which also has no
/// `pins`, `targets`, `judged_by`, `owed_by` or `severity`; Board still
/// ships both schemas.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReportRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub(crate) tag: Tag<Self>,
    /// When the command ran.
    #[schemars(with = "Timestamp")]
    pub(crate) generated: String,
    /// The repository the report measured.
    pub(crate) repository: RepositoryRead,
    /// The Board that made the report and the board its rules came from.
    pub(crate) board: BoardRead,
    /// The GitHub Actions run that made the report, from its variables;
    /// null outside GitHub Actions or when a variable is missing or
    /// malformed.
    pub(crate) source_run: Option<SourceRun>,
    /// The imposed rule set.
    pub(crate) imposed: Imposed,
    /// Each rule that reaches the repository, the imposed set's first by
    /// path, then the repository's own.
    pub(crate) rules: Vec<Row>,
    /// Each group and the state its members roll up to.
    pub(crate) groups: Vec<GroupRow>,
    /// Each compliance suite whose `subjects` name the repository, and its
    /// newest full run of a clean revision.
    pub(crate) suites: Vec<SuiteRow>,
    /// Where the repository's own rules differ from the imposed set.
    pub(crate) drift: Drift,
    /// Each refusal and warning met while reading, which the rows it names
    /// also show.
    pub(crate) refused: Vec<Refused>,
}

impl Record for ReportRecord {
    const TYPE: &'static str = "rules/report/v3";
}

/// The report Board 0.1.9 printed, whose schema Board still ships.
pub(crate) const REPORT_V2: &str = "rules/report/v2";

/// The schema of [`REPORT_V2`], as Board 0.1.9 shipped it.
pub(crate) const REPORT_V2_SCHEMA: &str = include_str!("../../types/rules/report/v2.schema.json");

/// The report Board 0.1.3 printed, whose schema Board still ships.
pub(crate) const REPORT_V1: &str = "rules/report/v1";

/// The schema of [`REPORT_V1`], as Board 0.1.3 shipped it.
pub(crate) const REPORT_V1_SCHEMA: &str = include_str!("../../types/rules/report/v1.schema.json");

/// The repository a report measured.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RepositoryRead {
    /// The repository's name: its origin remote in identity form, or what
    /// `--repository` gave.
    #[schemars(with = "Remote")]
    pub(crate) name: String,
    /// The commit the report read; null when Board read the board's own
    /// tree and git gave no HEAD.
    #[schemars(schema_with = "or_null::<ObjectId>")]
    pub(crate) commit: Option<String>,
    /// When that commit was made; null when git cannot read it.
    #[schemars(schema_with = "or_null::<Timestamp>")]
    pub(crate) committed: Option<String>,
    /// Whether a file git tracks in the checkout read differs from the
    /// commit.
    pub(crate) uncommitted: bool,
}

/// The Board that made a report and the board holding its rules.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoardRead {
    /// Board's version, such as `0.1.1`.
    #[schemars(with = "DottedVersion")]
    pub(crate) version: String,
    /// The rules board's origin remote in identity form; null when it has
    /// none.
    #[schemars(schema_with = "or_null::<Remote>")]
    pub(crate) rules_from: Option<String>,
    /// The commit HEAD names in the rules board; null when git gives none.
    #[schemars(schema_with = "or_null::<ObjectId>")]
    pub(crate) rules_commit: Option<String>,
}

/// The GitHub Actions run that made a report.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SourceRun {
    /// `GITHUB_REPOSITORY`: the repository whose workflow ran.
    #[schemars(with = "Repository")]
    pub(crate) repository: String,
    /// `GITHUB_RUN_ID`: the run's id.
    pub(crate) run_id: u64,
    /// `GITHUB_RUN_NUMBER`: the run's number in its workflow.
    pub(crate) run_number: u64,
    /// `GITHUB_SHA`: the commit the run checked out.
    #[schemars(with = "ObjectId")]
    pub(crate) commit: String,
}

/// The imposed rule set.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Imposed {
    /// The set's root, such as `/rules`.
    #[schemars(with = "PathKey")]
    pub(crate) root: String,
}

// Where a rule came from. No doc comment, which would describe the inlined
// enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Source {
    Imposed,
    Repository,
}

// What a rule found. No doc comment, which would describe the inlined enum
// in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub(crate) enum Outcome {
    Within,
    Over,
    Behind,
    Zero,
    NotZero,
    NoRun,
    Stale,
    MissingMeasure,
    Matched,
    Unlinked,
    Missing,
    Lacking,
    Written,
    // Board 0.1.6 and earlier gave the repository's own rule this result.
    #[expect(
        dead_code,
        reason = "the schema keeps the value so a reader of an older report still validates it"
    )]
    Unmeasured,
    Unreadable,
}

impl Outcome {
    /// Whether a rule with this result fails.
    pub(crate) fn fails(self) -> bool {
        matches!(
            self,
            Self::Over
                | Self::Behind
                | Self::NotZero
                | Self::NoRun
                | Self::Stale
                | Self::MissingMeasure
                | Self::Matched
                | Self::Unlinked
                | Self::Missing
                | Self::Lacking
        )
    }

    /// Whether a rule with this result was measured and passed.
    pub(crate) fn passes(self) -> bool {
        matches!(self, Self::Within | Self::Zero)
    }
}

/// One rule that reaches the repository and what it found.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Row {
    /// The rule's path: in the rules board for an imposed rule, and from
    /// the repository's root for one of its own.
    #[schemars(with = "PathKey")]
    pub(crate) id: String,
    /// `imposed` for a rule of the imposed set, `repository` for one the
    /// repository holds itself.
    pub(crate) source: Source,
    /// The paths of the groups the rule is in.
    #[schemars(with = "Vec<PathKey>")]
    pub(crate) groups: Vec<String>,
    /// What the files must do, as the rule holds it; null when the rule
    /// cannot be read.
    #[schemars(schema_with = "or_null::<Prose>")]
    pub(crate) requirement: Option<String>,
    /// Why the requirement exists, as the rule holds it; null when the rule
    /// cannot be read.
    #[schemars(schema_with = "or_null::<Prose>")]
    pub(crate) purpose: Option<String>,
    /// `standing` or `obligation`, as the rule holds it.
    pub(crate) kind: Kind,
    /// When the rule is shown, its default applied.
    pub(crate) show: ShowAt,
    /// What a program checks, as the rule holds it; null for a rule with
    /// none, one Board cannot read, or one of a kind this Board does not
    /// know. A pattern checker names its file and never its expressions.
    #[schemars(schema_with = "rule_output_schema")]
    pub(crate) checker: Option<Checker>,
    /// What the rule applies to: `file` when it reaches a file of the
    /// repository through `paths` or `applies_to`, and `body` when a
    /// boundary in the rules board that reaches the repository names it,
    /// so it applies to text such as a pull request body; both when both
    /// hold. An unreadable rule and the repository's own rule have `file`
    /// when they name any `paths` or `applies_to`.
    pub(crate) targets: Vec<Target>,
    /// The suite whose audit judges the rule, as the rule's `judged_by`
    /// names it; null when it names none.
    #[schemars(schema_with = "or_null::<PathKey>")]
    pub(crate) judged_by: Option<String>,
    /// For an obligation, the record its `owed_by` names; null for a
    /// standing rule or one that names none.
    pub(crate) owed_by: Option<OwedByRead>,
    /// What the rule found: `within` or `over` a budget, a pin `behind`, a
    /// zero rule's state, `matched` for a pattern rule that matched a file,
    /// `over` for a tree rule with a doc over its level's budget or too
    /// deep, `unlinked` for one whose only findings are unreached docs or
    /// broken links, `missing` for an exists or contains rule with no file
    /// in the repository, `lacking` for a contains rule whose files lack an
    /// expression, `within` for any of these that found nothing, `written`
    /// for a rule this command does not measure, or `unreadable` with
    /// `code`. The repository's own rule is
    /// measured as an imposed one is. `unmeasured`, which Board 0.1.6 and
    /// earlier gave the repository's own rule, is never written now.
    pub(crate) result: Outcome,
    /// Why the result is `unreadable`; null otherwise.
    #[schemars(schema_with = "or_null::<CodeName>")]
    pub(crate) code: Option<String>,
    /// What a budget's files use, its largest file's for a per-file budget
    /// or its largest directory's for a per-directory one; null for any
    /// other rule.
    pub(crate) used: Option<u64>,
    /// A budget's max; null for any other rule.
    pub(crate) max: Option<u64>,
    /// The files a budget or version rule read, from the repository's root,
    /// at most 20.
    #[schemars(with = "Vec<PathKey>")]
    pub(crate) files: Vec<String>,
    /// Each file over a per-file budget, or each directory over a
    /// per-directory one, at most 20.
    pub(crate) over: Vec<FileOver>,
    /// Each pin older than a version rule's `at_least`, at most 20.
    pub(crate) behind: Vec<Pin>,
    /// Every pin a version rule found, older or not, at most 20; empty for
    /// any other rule.
    pub(crate) pins: Vec<Pin>,
    /// Each match of a pattern rule in a file, at most 20; empty for any
    /// other rule. It never names the expression.
    pub(crate) findings: Vec<Found>,
    /// Each doc a tree rule found over its level's budget, at most 20.
    pub(crate) over_level: Vec<LevelOver>,
    /// Each doc a tree rule found deeper than its levels list, at most 20.
    pub(crate) too_deep: Vec<TooDeep>,
    /// Each doc of a tree rule with `links` that no chain of relative links
    /// from DOCS.md reaches, at most 20.
    #[schemars(with = "Vec<PathKey>")]
    pub(crate) unreached: Vec<String>,
    /// Each relative link of a tree rule with `links` whose target is
    /// missing, at most 20.
    pub(crate) broken_links: Vec<BrokenLink>,
    /// The repository, by its name, when an exists or contains rule finds
    /// no file of its paths there; empty otherwise.
    #[schemars(with = "Vec<Remote>")]
    pub(crate) missing: Vec<String>,
    /// Each expression of a contains rule that its files lack, at most 20;
    /// empty for any other rule. It never quotes the expression.
    pub(crate) lacking: Vec<Lack>,
    /// How many items each list above left out.
    pub(crate) omitted: Omitted,
    /// What a zero rule's suite's latest run reported; null for any other
    /// rule.
    pub(crate) zero: Option<ZeroRead>,
}

/// A file over a per-file budget, or a directory over a per-directory
/// one, and what it uses.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileOver {
    /// The file or directory, from the repository's root.
    #[schemars(with = "PathKey")]
    pub(crate) file: String,
    /// What it uses.
    pub(crate) used: u64,
}

// What a rule applies to. No doc comment, which would describe the inlined
// enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Target {
    File,
    #[expect(
        dead_code,
        reason = "the report no longer reads boundaries, but rules/report/v3 keeps the value reports written before then hold"
    )]
    Body,
}

/// The record an obligation's `owed_by` names.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OwedByRead {
    /// The record's path, as `owed_by` names it.
    #[serde(rename = "ref")]
    #[schemars(with = "PathKey")]
    pub(crate) path: String,
    /// The record's type; null when Board finds no record there.
    #[serde(rename = "type")]
    #[schemars(schema_with = "or_null::<TypeName>")]
    pub(crate) kind: Option<String>,
    /// A pull request's number; null for any other record.
    pub(crate) number: Option<u64>,
    /// A pull request's page; null for any other record.
    #[schemars(schema_with = "or_null::<Url>")]
    pub(crate) url: Option<String>,
}

/// A version a file pins.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pin {
    /// The file, from the repository's root.
    #[schemars(with = "PathKey")]
    pub(crate) file: String,
    /// The line the pin is on, from 1.
    pub(crate) line: u64,
    /// The version pinned.
    #[schemars(with = "DottedVersion")]
    pub(crate) found: String,
}

/// How many items a row's lists left out past the first 20.
#[derive(Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Omitted {
    /// Files left out of `files`.
    pub(crate) files: u64,
    /// Files left out of `over`.
    pub(crate) over: u64,
    /// Pins left out of `behind`.
    pub(crate) behind: u64,
    /// Pins left out of `pins`.
    pub(crate) pins: u64,
    /// Matches left out of `findings`.
    pub(crate) findings: u64,
    /// Docs left out of `over_level`.
    pub(crate) over_level: u64,
    /// Docs left out of `too_deep`.
    pub(crate) too_deep: u64,
    /// Docs left out of `unreached`.
    pub(crate) unreached: u64,
    /// Links left out of `broken_links`.
    pub(crate) broken_links: u64,
    /// Expressions left out of `lacking`.
    pub(crate) lacking: u64,
}

/// What a zero rule's suite's latest qualifying run reported.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ZeroRead {
    /// The suite, by its logical path.
    #[schemars(with = "PathKey")]
    pub(crate) suite: String,
    /// The run, by its logical path; null when none qualifies.
    #[schemars(schema_with = "or_null::<PathKey>")]
    pub(crate) run: Option<String>,
    /// Whole seconds since the run finished; null with no run.
    pub(crate) age_s: Option<u64>,
    /// Each measure the rule names and the value the run recorded, a
    /// number, a label or a flag, null when it recorded none.
    #[schemars(schema_with = "measures_or_null")]
    pub(crate) measures: BTreeMap<String, Option<Value>>,
}

/// A group and the state its members roll up to.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupRow {
    /// The group's path.
    #[schemars(with = "PathKey")]
    pub(crate) id: String,
    /// The group's name for people.
    #[schemars(with = "Summary")]
    pub(crate) title: String,
    /// `failing` when a member rule fails or a member suite's newest run
    /// failed; else `stale` when a member suite has no qualifying run;
    /// else `unreadable` when a member rule is unreadable, `passing` when
    /// every measured member passes, `written` when no member is measured,
    /// and `not_reached` when no member rule reaches the repository and no
    /// member suite names it.
    pub(crate) state: GroupState,
    /// How many of the group's member rules that reach the repository
    /// found each result.
    pub(crate) counts: Counts,
    /// How many of the group's member suites had each outcome in their
    /// newest qualifying run.
    pub(crate) suites: SuiteCounts,
}

/// How many of a group's member suites had each outcome in their newest
/// qualifying run.
#[derive(Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuiteCounts {
    /// Suites whose newest run passed.
    pub(crate) pass: u64,
    /// Suites whose newest run failed.
    pub(crate) fail: u64,
    /// Suites with no qualifying run, or whose `runs.latest` refused.
    pub(crate) no_run: u64,
}

impl SuiteCounts {
    /// Counts a suite whose newest run had `outcome`, none with no run.
    pub(crate) fn add(&mut self, outcome: Option<Verdict>) {
        let count = match outcome {
            Some(Verdict::Pass) => &mut self.pass,
            Some(Verdict::Fail) => &mut self.fail,
            None => &mut self.no_run,
        };
        *count += 1;
    }

    /// Whether no suite was counted.
    pub(crate) fn is_empty(&self) -> bool {
        self.pass + self.fail + self.no_run == 0
    }
}

// A group's rolled-up state. No doc comment, which would describe the
// inlined enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub(crate) enum GroupState {
    Failing,
    Stale,
    Unreadable,
    Passing,
    Written,
    NotReached,
}

/// How many members found each result.
#[derive(Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Counts {
    /// Budgets within their max.
    pub(crate) within: u64,
    /// Budgets over their max.
    pub(crate) over: u64,
    /// Version rules with a pin behind.
    pub(crate) behind: u64,
    /// Zero rules whose measures are all 0.
    pub(crate) zero: u64,
    /// Zero rules with a measure not 0.
    pub(crate) not_zero: u64,
    /// Zero rules whose suite has no qualifying run.
    pub(crate) no_run: u64,
    /// Zero rules whose run is older than their `within_days`.
    pub(crate) stale: u64,
    /// Zero rules whose run lacks a measure.
    pub(crate) missing_measure: u64,
    /// Pattern rules that matched a file.
    pub(crate) matched: u64,
    /// Tree rules whose only findings are unreached docs or broken links.
    pub(crate) unlinked: u64,
    /// Exists and contains rules with no file in the repository.
    pub(crate) missing: u64,
    /// Contains rules whose files lack an expression.
    pub(crate) lacking: u64,
    /// Rules this command does not measure.
    pub(crate) written: u64,
    /// Rules found `unmeasured`, which this Board never writes, so 0.
    pub(crate) unmeasured: u64,
    /// Rules that cannot be read.
    pub(crate) unreadable: u64,
}

impl Counts {
    pub(crate) fn add(&mut self, result: Outcome) {
        let count = match result {
            Outcome::Within => &mut self.within,
            Outcome::Over => &mut self.over,
            Outcome::Behind => &mut self.behind,
            Outcome::Zero => &mut self.zero,
            Outcome::NotZero => &mut self.not_zero,
            Outcome::NoRun => &mut self.no_run,
            Outcome::Stale => &mut self.stale,
            Outcome::MissingMeasure => &mut self.missing_measure,
            Outcome::Matched => &mut self.matched,
            Outcome::Unlinked => &mut self.unlinked,
            Outcome::Missing => &mut self.missing,
            Outcome::Lacking => &mut self.lacking,
            Outcome::Written => &mut self.written,
            Outcome::Unmeasured => &mut self.unmeasured,
            Outcome::Unreadable => &mut self.unreadable,
        };
        *count += 1;
    }
}

/// A compliance suite and its newest full run of a clean revision.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuiteRow {
    /// The suite, by its logical path.
    #[schemars(with = "PathKey")]
    pub(crate) id: String,
    /// How many cases the suite lists inline; null when it lists none.
    pub(crate) cases: Option<u64>,
    /// The newest qualifying run; null when none qualifies or `runs.latest`
    /// refused.
    pub(crate) run: Option<SuiteRun>,
    /// Why `runs.latest` refused; null when it answered.
    #[schemars(schema_with = "or_null::<CodeName>")]
    pub(crate) code: Option<String>,
    /// The paths of the groups whose member patterns match the suite,
    /// sorted.
    #[schemars(with = "Vec<PathKey>")]
    pub(crate) groups: Vec<String>,
}

/// A suite's newest qualifying run.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuiteRun {
    /// The run, by its logical path.
    #[schemars(with = "PathKey")]
    pub(crate) id: String,
    /// When the run finished, or started when it records no finish; null
    /// when it records neither as a time.
    #[schemars(schema_with = "or_null::<Timestamp>")]
    pub(crate) finished: Option<String>,
    /// The commit the run's `versions.commit` names; null when it names
    /// none.
    #[schemars(schema_with = "or_null::<CommitName>")]
    pub(crate) commit: Option<String>,
    /// `fail` when a case failed or erred, else `pass`.
    pub(crate) outcome: Verdict,
    /// Each case that failed or erred, with the run's note on it.
    pub(crate) failed: Vec<FailedCase>,
    /// Commits reachable from `repository.commit` and not from the run's
    /// commit, as `git rev-list --count` counts them; null when they
    /// cannot be counted.
    pub(crate) commits_since: Option<u64>,
    /// Why `commits_since` is null: `rules::report::run_commit_unnamed`
    /// when the run names no commit, its `versions.commit` is not 7 to 40
    /// lowercase hex digits or Board cannot read the run,
    /// `rules::report::run_commit_missing` when the clone lacks it,
    /// `rules::report::run_commit_not_ancestor` or
    /// `rules::report::no_git`; null when it is counted.
    #[schemars(schema_with = "or_null::<CodeName>")]
    pub(crate) commits_since_code: Option<String>,
}

// Whether a run passed. No doc comment, which would describe the inlined
// enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Verdict {
    Pass,
    Fail,
}

/// A case that failed or erred in a run.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FailedCase {
    /// The case's id, as the suite names it.
    pub(crate) case: String,
    /// The run's note on the case; null when it has none.
    #[schemars(schema_with = "or_null::<Prose>")]
    pub(crate) note: Option<String>,
}

/// Where the repository's own rules differ from the imposed set, comparing
/// rules by their paths below the imposed root.
#[derive(Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Drift {
    /// The repository's own rules with no imposed rule of the same path.
    #[schemars(with = "Vec<PathKey>")]
    pub(crate) extra: Vec<String>,
    /// The imposed rules the repository also holds with different fields.
    pub(crate) differs: Vec<Differs>,
    /// The imposed rules that reach no file in the repository.
    #[schemars(with = "Vec<PathKey>")]
    pub(crate) not_reached: Vec<String>,
}

/// An imposed rule the repository also holds, and the fields that differ.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Differs {
    /// The imposed rule's path.
    #[schemars(with = "PathKey")]
    pub(crate) id: String,
    /// The fields whose values differ.
    pub(crate) fields: Vec<Field>,
}

// A rule field drift compares. No doc comment, which would describe the
// inlined enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub(crate) enum Field {
    Requirement,
    Purpose,
    Summary,
    Checker,
    Kind,
    Show,
}

/// A refusal or warning met while reading.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Refused {
    /// Board's or the plugin's code.
    #[schemars(with = "CodeName")]
    pub(crate) code: String,
    /// `warning` when every row stays as it is but for a field the warning
    /// names, and `refusal` when a row is `unreadable` or a rule, group or
    /// suite has no row.
    pub(crate) severity: Severity,
    /// The rules, groups, suites or boundaries it concerns, by path; empty
    /// when it concerns none.
    #[schemars(with = "Vec<PathKey>")]
    pub(crate) rules: Vec<String>,
    /// What happened, for people.
    #[schemars(with = "Prose")]
    pub(crate) message: String,
}

// Whether a refused entry changed what the rows show. No doc comment,
// which would describe the inlined enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Severity {
    Warning,
    Refusal,
}

/// `T` or null, as an `anyOf`, so a shared string shape stays whole.
pub(crate) fn or_null<T: JsonSchema>(generator: &mut SchemaGenerator) -> Schema {
    let shape = generator.subschema_for::<T>();
    json_schema!({"anyOf": [shape, {"type": "null"}]})
}

/// A map of measure names to a number, a label, a flag or null.
fn measures_or_null(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "object",
        "additionalProperties": {"type": ["number", "string", "boolean", "null"]}
    })
}

mod found;
pub(crate) use found::{BrokenLink, Found, Lack, LevelOver, TooDeep};
