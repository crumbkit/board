//! An answer about one thing is none about another, so a question stays open
//! until the answers in its words cover everything it concerns. It makes no
//! difference whether the answered questions were withdrawn. The cases run
//! in parts, one test each, so each stays well under the slow lane's
//! one-minute limit for a test.

use std::ops::Range;

use super::*;

/// The refs of each answered question that asks the same as the question
/// about `/projects/a.md` and `/projects/b.md`, and the reason the sweep
/// gives for withdrawing it, or `None` when it stays open.
type Case = (&'static [&'static [&'static str]], Option<String>);

fn cases() -> Vec<Case> {
    const A: &str = "/projects/a.md";
    const B: &str = "/projects/b.md";
    const C: &str = "/projects/c.md";
    let by =
        |at: usize| format!("/questions/{at} asked the same and was answered at /answers/{at}");
    vec![
        (&[&[B]], None),
        (&[&[A]], None),
        (&[&[B], &[B, C]], None),
        (&[&[A, B]], Some(by(0))),
        (&[&[C, B, A]], Some(by(0))),
        (&[&[A], &[B]], Some(format!("{}, and {}", by(1), by(0)))),
        (&[&[B], &[A, B]], Some(by(1))),
        (
            &[&[A], &[C], &["/projects/b"]],
            Some(format!("{}, and {}", by(2), by(0))),
        ),
    ]
}

/// The cases that leave the question open, then those that withdraw it.
const PARTS: [Range<usize>; 2] = [0..3, 3..8];

/// Each case is in exactly one part, so a new case is not left out
/// silently.
#[test]
fn every_case_of_answers_covering_a_question_is_in_exactly_one_part() {
    let rows: Vec<usize> = PARTS.iter().cloned().flatten().collect();
    assert_eq!(rows, (0..cases().len()).collect::<Vec<_>>());
}

/// For each case in the rows `part` of [`cases`], with the answered
/// questions left at `status`, the sweep withdraws the question with the
/// case's reason, or leaves it open.
fn the_sweep_withdraws_only_a_question_its_answers_cover(part: Range<usize>, status: &str) {
    let about = context::about(&["/projects/a.md", "/projects/b.md"]);
    for (answered, used) in cases().drain(part) {
        assert_eq!(
            reason(&beside_answers(Q, &about, answered, status)),
            used.map(|used| format!("plans.sweep: {used}.")),
            "{answered:?} {status}"
        );
    }
}

#[test]
fn a_question_stays_open_while_open_answered_questions_leave_something_it_concerns_unanswered() {
    the_sweep_withdraws_only_a_question_its_answers_cover(PARTS[0].clone(), "open");
}

#[test]
fn a_question_stays_open_while_withdrawn_answered_questions_leave_something_it_concerns_unanswered()
{
    the_sweep_withdraws_only_a_question_its_answers_cover(PARTS[0].clone(), "withdrawn");
}

#[test]
fn a_question_is_withdrawn_once_open_answered_questions_cover_everything_it_concerns() {
    the_sweep_withdraws_only_a_question_its_answers_cover(PARTS[1].clone(), "open");
}

#[test]
fn a_question_is_withdrawn_once_withdrawn_answered_questions_cover_everything_it_concerns() {
    the_sweep_withdraws_only_a_question_its_answers_cover(PARTS[1].clone(), "withdrawn");
}
