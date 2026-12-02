//! The land gate's `review-covered` check reads what `crate::covered`
//! found: it passes when no commit is left uncovered, and otherwise names
//! the commits, each fix record that does not count and the range to
//! review, in its detail and its remedy.

use super::*;
use crate::covered::{Allowed, Coverage};

/// The land gate's `review-covered` check with `coverage` read, as
/// (status, detail, remedy).
fn judged(coverage: Option<Result<Coverage, String>>) -> (Status, String, Option<String>) {
    let mut observed = given("land").observed();
    observed.review_covered = coverage;
    let found = (gate(&observed).into_iter())
        .find(|found| found.check == "review-covered")
        .unwrap();
    (found.status, found.detail, found.remedy)
}

/// Commits `a`, `b` and `c` from `base`, with `uncovered` left and
/// `open` saying why fix records do not count.
fn coverage(uncovered: &[&str], open: &[&str]) -> Coverage {
    Coverage {
        head: "c".to_owned(),
        merge_base: "base".to_owned(),
        commits: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
        reports: vec!["/r/1".to_owned()],
        allowed: Vec::new(),
        uncovered: uncovered.iter().map(|each| (*each).to_owned()).collect(),
        open: open.iter().map(|each| (*each).to_owned()).collect(),
    }
}

#[test]
fn a_commit_no_report_covers_misses_naming_the_range_and_the_open_medium_finding_and_a_covered_head_passes()
 {
    let open = "/changes/t/fixes/1 answers /r/1, which has a medium finding";
    let (status, detail, remedy) = judged(Some(Ok(coverage(&["c"], &[open]))));
    assert_eq!(status, Status::Missing);
    assert!(
        detail.contains("1 of the 3 commits from base to c"),
        "{detail}"
    );
    assert!(detail.contains(open), "{detail}");
    let remedy = remedy.unwrap();
    assert!(remedy.contains("Review b..c"), "{remedy}");
    assert!(remedy.contains(open), "{remedy}");
    let (status, detail, remedy) = judged(Some(Ok(coverage(&[], &[]))));
    assert_eq!((status, remedy), (Status::Pass, None));
    assert!(
        detail.contains("cover the 3 commits from base to c"),
        "{detail}"
    );
}

#[test]
fn a_detail_names_at_most_twenty_uncovered_commits_and_counts_the_rest() {
    let names: Vec<String> = (0..23).map(|n| format!("c{n}")).collect();
    let mut many = coverage(&[], &[]);
    many.commits.clone_from(&names);
    many.uncovered.clone_from(&names);
    let (_, detail, _) = judged(Some(Ok(many)));
    assert!(detail.contains("c19, and 3 more"), "{detail}");
    assert!(!detail.contains("c20"), "{detail}");
}

#[test]
fn commits_that_cannot_be_read_miss_with_the_reason_and_commits_the_rule_accepts_pass_naming_them()
{
    let (status, detail, _) = judged(Some(Err("`git rev-parse` failed".to_owned())));
    assert_eq!(status, Status::Missing);
    assert!(detail.contains("`git rev-parse` failed"), "{detail}");
    let mut accepted = coverage(&[], &[]);
    accepted.allowed = vec![Allowed {
        commit: "c".to_owned(),
        by: "/changes/t/fixes/1".to_owned(),
    }];
    let (status, detail, _) = judged(Some(Ok(accepted)));
    assert_eq!(status, Status::Pass);
    assert!(detail.contains("c (/changes/t/fixes/1)"), "{detail}");
}
