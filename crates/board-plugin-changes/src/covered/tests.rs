//! A report covers commits only with a verdict that approves or comments,
//! a finding blocks unless its severity is known not to, a chain counts
//! only when its last report approves the head, and the range to review
//! starts before the first uncovered commit.

use serde_json::json;

use super::*;

/// The report of a range holding `verdict` and one finding of `severity`.
fn read(verdict: &str, severity: &str) -> Report {
    let body = json!({
        "$type": "review/report/v1",
        "range": format!("{}..{}", "a".repeat(40), "b".repeat(40)),
        "findings": [{"severity": severity, "text": "A finding."}],
        "verdict": verdict,
    });
    report("/reviews/r1/report".to_owned(), &body.to_string()).unwrap()
}

/// A verdict this Board does not know does not cover the commits, as
/// `changes` does not, and a severity this Board does not know blocks, as
/// `high` does. Their twins `comment` and `low` cover and do not block.
#[test]
fn a_verdict_and_severity_this_board_does_not_know_do_not_cover_and_block_like_changes_and_high() {
    for (verdict, severity) in [("changes", "high"), ("defer", "severe")] {
        let report = read(verdict, severity);
        assert!(report.changes, "{verdict}");
        assert!(report.blocking, "{severity}");
    }
    let report = read("comment", "low");
    assert!(!report.changes && !report.blocking && !report.approves);
    assert!(read("approve", "medium").approves);
}

/// A report `path` of `from..to` with `verdict`, following `follows`.
fn linked(path: &str, to: char, verdict: &str, follows: Option<&str>) -> Report {
    Report {
        path: path.to_owned(),
        changes: verdict == "changes",
        approves: verdict == "approve",
        blocking: false,
        range: format!("{}..{}", "0".repeat(40), to.to_string().repeat(40)),
        patch_ids: Vec::new(),
        follows: follows.map(str::to_owned),
    }
}

#[test]
fn a_chain_whose_last_report_approves_the_head_holds_every_link_and_one_ending_in_changes_holds_none()
 {
    let head = "d".repeat(40);
    let chain = |last: &str| {
        vec![
            linked("/r/1", 'a', "changes", None),
            linked("/r/2", 'b', "comment", Some("/r/1")),
            linked("/r/3", 'c', "changes", Some("/r/2")),
            linked("/r/4", 'd', last, Some("/r/3")),
        ]
    };
    let approving = chain("approve");
    let chain_held = chained(&approving, &head);
    assert_eq!(
        chain_held,
        HashSet::from(["/r/1", "/r/2", "/r/3", "/r/4"]),
        "{chain_held:?}"
    );
    assert!(chained(&chain("changes"), &head).is_empty());
    assert!(chained(&approving, &"e".repeat(40)).is_empty());
}

#[test]
fn a_chain_that_loops_back_on_itself_ends_and_holds_each_report_once() {
    let head = "d".repeat(40);
    let reports = vec![
        linked("/r/1", 'a', "changes", Some("/r/2")),
        linked("/r/2", 'd', "approve", Some("/r/1")),
    ];
    assert_eq!(chained(&reports, &head), HashSet::from(["/r/1", "/r/2"]));
}

/// The coverage of commits `a`, `b`, `c` from `base`, with `uncovered`.
fn coverage(uncovered: &[&str]) -> Coverage {
    Coverage {
        head: "c".to_owned(),
        merge_base: "base".to_owned(),
        commits: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
        reports: Vec::new(),
        allowed: Vec::new(),
        uncovered: uncovered.iter().map(|each| (*each).to_owned()).collect(),
        open: Vec::new(),
    }
}

#[test]
fn the_range_to_review_starts_at_the_commit_before_the_first_uncovered_one_and_none_is_left_when_all_are_covered()
 {
    assert_eq!(coverage(&["c"]).range().as_deref(), Some("b..c"));
    assert_eq!(coverage(&["b", "c"]).range().as_deref(), Some("a..c"));
    assert_eq!(coverage(&["a"]).range().as_deref(), Some("base..c"));
    assert_eq!(coverage(&[]).range(), None);
}

/// A finding that is not low ends an earlier report's fix round: critical,
/// high, medium, one with no severity and one of a severity this Board does
/// not know. A low finding, and no finding, do not.
#[test]
fn a_report_needs_a_recheck_for_any_finding_but_a_low_one_and_not_for_low_or_no_findings() {
    let with = |findings: Value| {
        let Value::Object(body) = json!({"findings": findings}) else {
            unreachable!()
        };
        needs_recheck(&body)
    };
    for severity in ["critical", "high", "medium", "severe"] {
        assert!(
            with(json!([{"severity": severity, "text": "A."}])),
            "{severity}"
        );
    }
    assert!(with(json!([{"text": "A finding with no severity."}])));
    assert!(!with(json!([{"severity": "low", "text": "A."}])));
    assert!(!with(json!([])));
}
