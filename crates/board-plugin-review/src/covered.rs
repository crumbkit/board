//! `covered`: whether reports cover every commit a pull request adds, by
//! range or patch id.
//!
//! The reports are those committed in the board's own tree, or those a
//! change attaches when the call names a change, whose commits are then its
//! mount's. The changes plugin decides coverage (`board_plugin_changes::
//! covered`), so a change is covered here exactly when its land gate's
//! `covered` check passes.

use std::collections::HashSet;
use std::path::PathBuf;

use board_model::{Code, LogicalPath, Source};
use board_ops::{Absent, Host, PluginError, literal};
use board_plugin::shape::Record;
use board_plugin_changes::covered::{self as coverage, Report, SHOWN, git};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::records::ReportRecord;
use crate::{CHANGE_TYPES, GIT_CODES, PLUGIN, readable, refusal, refused, root, rows};

/// Whether a committed report, or a report a change attaches, covers the
/// commits a pull request adds to its base.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    rename = "CoveredInput",
    extend("anyOf" = [{"required": ["base"]}, {"required": ["change"]}])
)]
pub(crate) struct Input {
    #[schemars(
        length(min = 1),
        description = "The commit the pull request merges into, in any form git resolves, such as \
                       its base commit; with a change, the branch its mount follows when left out."
    )]
    pub(crate) base: Option<String>,
    #[schemars(
        length(min = 1),
        description = "The commit to check, in any form git resolves, such as a pull request's \
                       head commit; HEAD, or with a change its head, when left out."
    )]
    pub(crate) head: Option<String>,
    #[schemars(
        extend("format" = "board-path"),
        description = "A change, by its logical path, such as /changes/fix-sync: count the reports \
                       it attaches, and read the commits from the clone its mount reads."
    )]
    pub(crate) change: Option<String>,
}

/// The commit checked, its merge base with the base, and the reports that
/// cover the commits between.
///
/// `skipped` counts the commits that only add review records and need no
/// report, `commits` the rest, and `reports` lists the reports that cover at
/// least one of them. With a change, `allowed` lists each commit no report
/// covers that the review gate's rule accepts, with the fix record or the
/// reason that accepts it.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "CoveredOutput", deny_unknown_fields)]
pub(crate) struct Output {
    pub(crate) head: String,
    pub(crate) merge_base: String,
    pub(crate) skipped: usize,
    pub(crate) commits: usize,
    pub(crate) reports: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) allowed: Vec<Allowed>,
}

/// A commit no report covers that the review gate's rule accepts: `by` is
/// the `changes/fix/v1` that names it, or the rule's reason.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "CoveredAllowed", deny_unknown_fields)]
pub(crate) struct Allowed {
    pub(crate) commit: String,
    pub(crate) by: String,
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
/// count, unless the call names a change: then the changes plugin decides,
/// as its land gate does, from the reports the change attaches and the
/// commits of the clone its mount reads, and no commit is skipped, since
/// the reports live in the board.
pub(crate) fn covered(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input(PLUGIN, "covered", input)?;
    let output = match given.change.as_deref() {
        Some(named) => of_change(host, &given, named)?,
        None => own_tree(host, &given)?,
    };
    Ok(serde_json::to_value(output).expect("the output is strings and numbers"))
}

/// What `covered` says of the board's own tree.
fn own_tree(host: &dyn Host, given: &Input) -> Result<Output, PluginError> {
    let repository = git::at(host, &root(host)?, &GIT_CODES);
    let reports = own(host, &repository)?;
    let head = repository.commit(given.head.as_deref().unwrap_or("HEAD"))?;
    // The input schema needs a base when no change is named.
    let base = repository.commit(given.base.as_deref().unwrap_or("HEAD"))?;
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
        allowed: Vec::new(),
    };
    if missing.is_empty() {
        return Ok(output);
    }
    let range = format!("{}..{}", output.merge_base, output.head);
    Err(refusal_of(None, &output, &reports, &missing, &[], &range))
}

/// What `covered` says of the change at `named`, as its land gate decides.
fn of_change(host: &dyn Host, given: &Input, named: &str) -> Result<Output, PluginError> {
    let change = change(host, named)?;
    let text = |key: &str| change.get(key).and_then(Value::as_str);
    clone(host, text("mount").unwrap_or_default())?;
    let Some(head) = given
        .head
        .clone()
        .or_else(|| text("head").map(str::to_owned))
    else {
        return Err(refusal(
            "review::change::no_head",
            format!(
                "the change at {named} records no head commit, so nothing says which commits to \
                 check; record one with `board changes attach --path {named} --head \
                 <commit>`, or pass --head"
            ),
            [("change", json!(named))],
        ));
    };
    let found = coverage::of_change(host, named, given.base.as_deref(), Some(&head), &GIT_CODES)??;
    let output = Output {
        head: found.head.clone(),
        merge_base: found.merge_base.clone(),
        skipped: 0,
        commits: found.commits.len(),
        reports: found.reports.clone(),
        allowed: (found.allowed.iter())
            .map(|each| Allowed {
                commit: each.commit.clone(),
                by: each.by.clone(),
            })
            .collect(),
    };
    let Some(range) = found.range() else {
        return Ok(output);
    };
    let refs = board_plugin_changes::attached(host, named)?;
    let reports = attached(host, &refs)?;
    Err(refusal_of(
        Some(named),
        &output,
        &reports,
        &found.uncovered,
        &found.open,
        &range,
    ))
}

/// `review::head::uncovered`, for the `missing` commits of `checked`, which
/// no report among `reports` covers.
fn refusal_of(
    named: Option<&str>,
    checked: &Output,
    reports: &[Report],
    missing: &[String],
    open: &[String],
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
    let blocked = (reports.iter())
        .filter(|report| !report.changes && report.blocking)
        .count();
    let (where_, fix, blocking) = match named {
        None => (
            "in the board's own tree".to_owned(),
            format!(
                "Run `board review run --brief <brief>` with a brief whose range is \
                 {reviewed}, and commit it"
            ),
            String::new(),
        ),
        Some(named) => (
            format!("attached to {named}"),
            format!(
                "Attach a report whose range is {reviewed} with `board changes attach --path \
                 {named} --ref <report>`"
            ),
            format!(" and {blocked} have a critical or high finding"),
        ),
    };
    let open = if open.is_empty() {
        String::new()
    } else {
        format!(
            " {}, so the commits it names need a review of their own.",
            open.join("; ")
        )
    };
    let skipping = if *skipped > 0 {
        format!(", not counting {skipped} commits that only add review records")
    } else {
        String::new()
    };
    refusal(
        "review::head::uncovered",
        format!(
            "{} of the {commits} commits from {merge_base} to {head} are covered by no \
             review/report/v1 {where_}{skipping}; of {} reports, {asking} ask for \
             changes{blocking}. The first is {}.{open} {fix}",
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

/// The change at the logical `path`, or `review::change::not_found` when no
/// readable change is there. A change Board marks degraded for anything but
/// a broken reference counts as not there.
fn change(host: &dyn Host, path: &str) -> Result<Value, PluginError> {
    let sql = format!(
        "SELECT body FROM records WHERE logical = {} AND type IN ({}) AND {}",
        literal(path),
        CHANGE_TYPES.map(literal).join(", "),
        readable()
    );
    let found = (rows(host, &sql)?.into_iter().next())
        .and_then(|row| serde_json::from_str(row.first()?.as_str()?).ok());
    found.ok_or_else(|| {
        refusal(
            "review::change::not_found",
            format!(
                "no readable change is at {path}; name a change `board changes open` \
                 lists, or run `board check {path}` to see why Board cannot read it"
            ),
            [("change", json!(path))],
        )
    })
}

/// The clone the mount at `mount` reads its pinned commit from, or
/// `review::mount::not_found`. Only a mount's root names a mount: a path in
/// the board's own tree, or below a mount's root, does not.
fn clone(host: &dyn Host, mount: &str) -> Result<PathBuf, PluginError> {
    let not_found = || {
        refusal(
            "review::mount::not_found",
            format!(
                "no mount is at {mount}, so its commits cannot be read; name the repository by the \
                 logical path of its mount, such as /repos/<name>, and see what is mounted with \
                 `board ls /repos`"
            ),
            [("mount", json!(mount))],
        )
    };
    let Ok(logical) = mount.parse::<LogicalPath>() else {
        return Err(not_found());
    };
    let absent = |code: &str| code == Code::PathNotFound.as_str();
    let answers = match host.refs(&[logical], Absent::Refuse, &[]) {
        Ok(answers) => answers,
        Err(error) if absent(error.refusal().code.as_str()) => return Err(not_found()),
        Err(error) => return Err(refused("refs", &error.refusal())),
    };
    let location = match answers.into_iter().next() {
        Some(Ok(report)) => report.location,
        Some(Err(error)) if absent(error.refusal().code.as_str()) => return Err(not_found()),
        Some(Err(error)) => return Err(refused("refs", &error.refusal())),
        None => return Err(not_found()),
    };
    match location.board.source {
        Source::Commit(_) if location.path.is_empty() => Ok(location.board.repository),
        _ => Err(not_found()),
    }
}

/// Every readable report of a range among `refs`, each once, in the order
/// the change first attaches them.
///
/// The changes plugin's review gate counts the reports a change attaches as
/// Board reads them, committed or not, so this does too.
fn attached(host: &dyn Host, refs: &[String]) -> Result<Vec<Report>, PluginError> {
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let listed: Vec<String> = refs.iter().map(|path| literal(path)).collect();
    let sql = format!(
        "SELECT logical, body FROM records WHERE logical IN ({}) AND type = {} AND {}",
        listed.join(", "),
        literal(ReportRecord::TYPE),
        readable()
    );
    let found = rows(host, &sql)?;
    let body = |path: &str| {
        (found.iter()).find_map(|row| {
            (row.first()?.as_str()? == path).then_some(())?;
            row.get(1)?.as_str()
        })
    };
    let mut seen = HashSet::new();
    Ok((refs.iter())
        .filter(|path| seen.insert(path.as_str()))
        .filter_map(|path| coverage::report(path.clone(), body(path)?))
        .collect())
}
