//! `covered`: whether reports cover every commit a pull request adds, by
//! range or patch id. The reports are those committed in the board's own
//! tree.

use board_ops::{Host, PluginError, literal};
use board_plugin::shape::Record;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::coverage::{self, Report, SHOWN, git};
use crate::records::ReportRecord;
use crate::{GIT_CODES, PLUGIN, readable, refusal, root, rows};

/// Whether a committed report covers the commits a pull request adds to
/// its base.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CoveredInput")]
pub(crate) struct Input {
    #[schemars(
        length(min = 1),
        description = "The commit the pull request merges into, in any form git resolves, such as \
                       its base commit."
    )]
    pub(crate) base: String,
    #[schemars(
        length(min = 1),
        description = "The commit to check, in any form git resolves, such as a pull request's \
                       head commit; HEAD when left out."
    )]
    pub(crate) head: Option<String>,
}

/// The commit checked, its merge base with the base, and the reports that
/// cover the commits between.
///
/// `skipped` counts the commits that only add review records and need no
/// report, `commits` the rest, and `reports` lists the reports that cover at
/// least one of them.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "CoveredOutput", deny_unknown_fields)]
pub(crate) struct Output {
    pub(crate) head: String,
    pub(crate) merge_base: String,
    pub(crate) skipped: usize,
    pub(crate) commits: usize,
    pub(crate) reports: Vec<String>,
}

/// The reports that cover every commit from the merge base of `base` and
/// the head to the head.
///
/// Commits that only add review records need no report, so committing a
/// report does not leave a head that no report covers. A report with the
/// verdict `changes` covers only in a chain whose last report approves the
/// head. Another covers each commit its range contains. It covers by patch
/// id, as after a rebase, only when every patch id it lists is a commit's in
/// the range, so dropping a commit the review saw needs a new review. A
/// merge or an empty commit has no patch id, so only a range that contains
/// it covers it. Only reports committed at HEAD in the board's own tree
/// count.
pub(crate) fn covered(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input(PLUGIN, "covered", input)?;
    let output = own_tree(host, &given)?;
    Ok(serde_json::to_value(output).expect("the output is strings and numbers"))
}

/// What `covered` says of the board's own tree.
fn own_tree(host: &dyn Host, given: &Input) -> Result<Output, PluginError> {
    let repository = git::at(host, &root(host)?, &GIT_CODES);
    let reports = own(host, &repository)?;
    let head = repository.commit(given.head.as_deref().unwrap_or("HEAD"))?;
    let base = repository.commit(&given.base)?;
    let merge_base = repository.merge_base(&base, &head)?;
    let added = repository.commits(&merge_base, &head)?;
    let mut commits = Vec::new();
    for commit in &added {
        if !repository.review_only(commit)? {
            commits.push(commit.clone());
        }
    }
    let skipped = added.len() - commits.len();
    let (covering, missing) = coverage::cover(&repository, &commits, &head, &reports, |report| {
        !report.changes
    })?;
    let output = Output {
        head,
        merge_base,
        skipped,
        commits: commits.len(),
        reports: covering,
    };
    if missing.is_empty() {
        return Ok(output);
    }
    let range = format!("{}..{}", output.merge_base, output.head);
    Err(refusal_of(&output, &reports, &missing, &range))
}

/// `review::head::uncovered`, for the `missing` commits of `checked`, which
/// no report among `reports` covers.
fn refusal_of(
    checked: &Output,
    reports: &[Report],
    missing: &[String],
    reviewed: &str,
) -> PluginError {
    let Output {
        head,
        merge_base,
        skipped,
        commits,
        ..
    } = checked;
    let asking = reports.iter().filter(|report| report.changes).count();
    let fix = format!(
        "Run `board review run --brief <brief>` with a brief whose range is {reviewed}, and \
         commit it"
    );
    let skipping = if *skipped > 0 {
        format!(", not counting {skipped} commits that only add review records")
    } else {
        String::new()
    };
    refusal(
        "review::head::uncovered",
        format!(
            "{} of the {commits} commits from {merge_base} to {head} are covered by no \
             review/report/v1 in the board's own tree{skipping}; of {} reports, {asking} ask \
             for changes. The first is {}. {fix}",
            missing.len(),
            reports.len(),
            missing[0],
        ),
        [
            ("head", json!(head)),
            ("merge_base", json!(merge_base)),
            ("skipped", json!(skipped)),
            ("reports", json!(reports.len())),
            (
                "uncovered",
                json!(missing.iter().take(SHOWN).collect::<Vec<_>>()),
            ),
        ],
    )
}

/// Every readable report of a range in the board's own tree that HEAD
/// holds as it is on disk, by logical path. A report of a subject reviews a
/// record, not commits, so it is left out.
fn own(host: &dyn Host, repository: &git::Repository<'_>) -> Result<Vec<Report>, PluginError> {
    let sql = format!(
        "SELECT logical, path, blob, body FROM records WHERE source = 'worktree' AND type = {} \
         AND {} ORDER BY logical",
        literal(ReportRecord::TYPE),
        readable()
    );
    let found = rows(host, &sql)?;
    let committed = repository.committed()?;
    Ok((found.iter())
        .filter_map(|row| {
            let [logical, path, blob, body] = &row[..] else {
                return None;
            };
            let held = committed.get(path.as_str()?)?;
            (Some(held.as_str()) == blob.as_str()).then_some(())?;
            coverage::report(logical.as_str()?.to_owned(), body.as_str()?)
        })
        .collect())
}
