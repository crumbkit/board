use super::*;

fn check(kind: CheckKind, limit: Limit, amounts: &[usize]) -> Check {
    let parts = amounts
        .iter()
        .enumerate()
        .map(|(index, amount)| Part::new(format!("f{index}"), *amount))
        .collect();
    Check::total(kind, limit, parts)
}

#[test]
fn a_passing_line_shows_usage_and_the_largest_parts_first() {
    let report = Report {
        checks: vec![check(CheckKind::Expect, Limit::Exactly(7), &[2, 5])],
    };
    let text = render(&report);
    assert!(text.starts_with("pass  expect"), "{text}");
    assert!(text.contains("7 = 7"), "{text}");
    assert!(text.contains("f1 5, f0 2"), "{text}");
}

#[test]
fn a_failing_line_names_its_code_and_what_to_change() {
    let report = Report {
        checks: vec![check(CheckKind::SourceLines, Limit::AtMost(1), &[2])],
    };
    let text = render(&report);
    assert!(text.starts_with("FAIL"), "{text}");
    assert!(text.contains("xtask::source::too_long"), "{text}");
    assert!(text.contains("split the files above"), "{text}");
}

#[test]
fn an_expect_count_above_or_below_says_which_way_to_move_it() {
    let above = render(&Report {
        checks: vec![check(CheckKind::Expect, Limit::Exactly(1), &[2])],
    });
    let below = render(&Report {
        checks: vec![check(CheckKind::Expect, Limit::Exactly(1), &[])],
    });
    assert!(above.contains("set EXPECT_COUNT = 2"), "{above}");
    assert!(below.contains("lower EXPECT_COUNT to 0"), "{below}");
}

#[test]
fn a_long_list_of_parts_is_summarised() {
    let report = Report {
        checks: vec![check(CheckKind::Expect, Limit::Exactly(7), &[1; 7])],
    };
    assert!(render(&report).contains("and 2 more"));
}

#[test]
fn a_failure_shows_its_code_and_every_cause() {
    let error = crate::files::read(std::path::Path::new("/nonexistent/board-lint")).unwrap_err();
    let text = render_failure(error.code(), &error);
    assert!(
        text.starts_with("error: xtask::files::unreadable: cannot read /nonexistent/board-lint: "),
        "{text}"
    );
}

#[test]
fn a_test_branch_count_above_says_to_move_the_branches_and_below_to_lower_it() {
    let above = render(&Report {
        checks: vec![check(CheckKind::TestBranch, Limit::Exactly(0), &[1])],
    });
    let below = render(&Report {
        checks: vec![check(CheckKind::TestBranch, Limit::Exactly(2), &[1])],
    });
    assert!(
        above.contains("xtask::test_branch::count_changed"),
        "{above}"
    );
    assert!(above.contains("STANDARDS.md 8"), "{above}");
    assert!(below.contains("lower TEST_BRANCH_COUNT to 1"), "{below}");
}

#[test]
fn a_long_starlark_file_fails_with_its_own_code() {
    let text = render(&Report {
        checks: vec![check(CheckKind::StarlarkLines, Limit::AtMost(1), &[2])],
    });
    assert!(text.contains("xtask::starlark::too_long"), "{text}");
    assert!(text.contains("split the files above"), "{text}");
}
