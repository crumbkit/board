//! The `covered` check kind: reports the change attaches cover every commit
//! from where its head left the branch its mount follows to its head, or
//! the review gate's rule accepts the commit (`crate::covered`).

use super::Observed;
use super::kinds::bounded;
use super::remedy::{self, Values};
use crate::covered::{Coverage, SHOWN};
use crate::flow::{self, Kind};

/// What a `covered` check misses: each commit no report covers and no rule
/// accepts, or why the change's commits cannot be read.
pub(super) fn missing(observed: &Observed) -> Option<String> {
    match &observed.review_covered {
        None => Some("Board did not read which reports cover the change's commits".to_owned()),
        Some(Err(why)) => Some(format!("the change's commits cannot be read: {why}")),
        Some(Ok(coverage)) if coverage.uncovered.is_empty() => None,
        Some(Ok(coverage)) => Some(uncovered(coverage)),
    }
}

/// What a passing `covered` check says: how many commits the reports cover
/// and which the review gate's rule accepts.
pub(super) fn passed(observed: &Observed) -> String {
    let Some(Ok(coverage)) = &observed.review_covered else {
        return String::new();
    };
    let accepted: Vec<String> = (coverage.allowed.iter())
        .map(|each| format!("{} ({})", each.commit, each.by))
        .collect();
    let accepted: Vec<&str> = accepted.iter().map(String::as_str).collect();
    let rule = if accepted.is_empty() {
        String::new()
    } else {
        format!("; the review gate's rule accepts {}", bounded(&accepted))
    };
    format!(
        "attached reports cover the {} commits from {} to {}{rule}",
        coverage.commits.len(),
        coverage.merge_base,
        coverage.head
    )
}

/// The detail of a `covered` check some commits miss.
fn uncovered(coverage: &Coverage) -> String {
    let listed = shown(coverage);
    let open = if coverage.open.is_empty() {
        String::new()
    } else {
        format!(
            "; {}, so the commits it names need a review of their own",
            coverage.open.join("; ")
        )
    };
    format!(
        "{} of the {} commits from {} to {} are covered by no attached review/report/v1 that \
         approves or comments with no critical or high finding, and the review gate's rule \
         accepts none of them: {listed}{open}",
        coverage.uncovered.len(),
        coverage.commits.len(),
        coverage.merge_base,
        coverage.head
    )
}

/// At most [`SHOWN`] of the uncovered commits, and how many more there are.
fn shown(coverage: &Coverage) -> String {
    let listed: Vec<&str> = (coverage.uncovered.iter().take(SHOWN))
        .map(String::as_str)
        .collect();
    match coverage.uncovered.len().saturating_sub(SHOWN) {
        0 => listed.join(", "),
        more => format!("{}, and {more} more", listed.join(", ")),
    }
}

/// What to do when `each` is missing: for a `covered` check, its remedy
/// with the range to review, the commits it holds and each fix record
/// that does not count; for any other, its remedy as `remedy::of` gives
/// it.
pub(super) fn remedy(observed: &Observed, each: &flow::Check, values: &Values) -> String {
    let said = remedy::of(each, values);
    if each.kind.known() == Some(&Kind::Sections)
        && let Some(file) = &observed.plan_kept_in
    {
        return crate::plan::file::remedy(&observed.path, file);
    }
    if each.kind.known() != Some(&Kind::Covered) {
        return said;
    }
    let Some(Ok(coverage)) = &observed.review_covered else {
        return said;
    };
    let Some(range) = coverage.range() else {
        return said;
    };
    let open = if coverage.open.is_empty() {
        String::new()
    } else {
        format!(" {}.", coverage.open.join("; "))
    };
    format!(
        "{said} Review {range}; the commits no report covers are {}.{open}",
        shown(coverage)
    )
}
