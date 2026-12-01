//! A board is on when its record says on or the owner's newest approval,
//! by its signed `set`, says on; anything unreadable reads on; an `off`
//! dated more than 10 minutes ahead is ignored; and on a board that is off
//! the labelled answers and decisions count. Each refusal has an admitted
//! twin.

use std::time::{Duration, SystemTime};

use serde_json::{Map, Value, json};

use super::labelled::{answer_counts, decision_counts, labelled};
use super::reading::{Asked, Held, Verdict, judge};
use super::*;
use crate::change::Referenced;

/// The reading clock.
fn now() -> SystemTime {
    board_model::moment("2026-12-01T00:00:00Z").unwrap()
}

/// An approval of `state` set `minutes` after [`now`], with `verdict`.
fn approval(id: &str, state: Switch, minutes: i64, verdict: Verdict) -> (Asked, Verdict) {
    let at = if minutes >= 0 {
        now() + Duration::from_secs(minutes.unsigned_abs() * 60)
    } else {
        now() - Duration::from_secs(minutes.unsigned_abs() * 60)
    };
    let set = board_model::utc(at);
    let asked = Asked {
        id: id.to_owned(),
        record: json!({"$type": "changes/signed-rounds/v1", "state": state.word(), "set": set}),
        state,
        requested: Some(set.clone()),
        set,
        answered: true,
        unreadable: None,
    };
    (asked, verdict)
}

/// [`approval`] of `state`, whose effect says Board asked the owner
/// `asked` minutes after [`now`], or names no time.
fn asked_at(id: &str, state: Switch, minutes: i64, asked: Option<i64>) -> (Asked, Verdict) {
    let (mut each, verdict) = approval(id, state, minutes, Verdict::Approved);
    each.requested = asked.map(|asked| approval(id, state, asked, Verdict::Approved).0.set);
    (each, verdict)
}

fn judged(record: &Held, approvals: &[(Asked, Verdict)]) -> Reading {
    judge(record, Ok(approvals), now())
}

#[test]
fn a_board_with_no_record_and_no_approval_is_off_and_one_whose_record_says_on_is_on() {
    let off = judged(&Held::Absent, &[]);
    assert_eq!(off.state, Switch::Off, "{off:?}");
    assert!(off.why.contains("no record"), "{}", off.why);
    let on = judged(&Held::Holds(Switch::On, String::new()), &[]);
    assert_eq!(on.state, Switch::On, "{on:?}");
    assert!(
        on.why.contains("/settings/signed-rounds says on"),
        "{}",
        on.why
    );
}

#[test]
fn removing_or_rewriting_the_record_leaves_an_approved_on_in_force_and_a_newer_approved_off_turns_it_off()
 {
    let on = [approval("e1", Switch::On, -60, Verdict::Approved)];
    for record in [Held::Absent, Held::Holds(Switch::Off, String::new())] {
        let reading = judged(&record, &on);
        assert_eq!(reading.state, Switch::On, "{record:?}: {reading:?}");
        assert!(reading.why.contains("e1"), "{}", reading.why);
    }
    let then_off = [
        approval("e1", Switch::On, -60, Verdict::Approved),
        approval("e2", Switch::Off, -30, Verdict::Approved),
    ];
    assert_eq!(
        judged(&Held::Holds(Switch::Off, String::new()), &then_off).state,
        Switch::Off
    );
    assert_eq!(judged(&Held::Absent, &then_off).state, Switch::Off);
    // A replayed `on` record keeps the board on whatever the approvals say.
    assert_eq!(
        judged(&Held::Holds(Switch::On, String::new()), &then_off).state,
        Switch::On
    );
    // An older approved off does not outrank a newer approved on.
    let off_then_on = [
        approval("e2", Switch::Off, -60, Verdict::Approved),
        approval("e3", Switch::On, -30, Verdict::Approved),
    ];
    assert_eq!(
        judged(&Held::Holds(Switch::Off, String::new()), &off_then_on).state,
        Switch::On
    );
}

#[test]
fn an_off_dated_over_ten_minutes_ahead_is_ignored_and_one_dated_five_minutes_ahead_counts() {
    let ahead = [
        approval("e1", Switch::On, -60, Verdict::Approved),
        approval("e2", Switch::Off, 11, Verdict::Approved),
    ];
    let reading = judged(&Held::Holds(Switch::Off, String::new()), &ahead);
    assert_eq!(reading.state, Switch::On, "{reading:?}");
    assert!(reading.why.contains("e2"), "{}", reading.why);
    let near = [
        approval("e1", Switch::On, -60, Verdict::Approved),
        approval("e2", Switch::Off, 5, Verdict::Approved),
    ];
    assert_eq!(
        judged(&Held::Holds(Switch::Off, String::new()), &near).state,
        Switch::Off
    );
}

#[test]
fn a_refused_pending_or_unconfirmed_off_does_not_count_and_an_unconfirmed_one_is_named() {
    for verdict in [
        Verdict::Refused,
        Verdict::Unanswered,
        Verdict::Unconfirmed("settings::unsigned no signature".to_owned()),
    ] {
        let approvals = [
            approval("e1", Switch::On, -60, Verdict::Approved),
            approval("e2", Switch::Off, -30, verdict.clone()),
        ];
        let reading = judged(&Held::Holds(Switch::Off, String::new()), &approvals);
        assert_eq!(reading.state, Switch::On, "{verdict:?}: {reading:?}");
        if matches!(verdict, Verdict::Unconfirmed(_)) {
            assert!(
                reading.why.contains("could not be confirmed"),
                "{}",
                reading.why
            );
        }
    }
}

#[test]
fn an_unconfirmed_on_reads_on_unless_a_newer_confirmed_off_outranks_it() {
    let unconfirmed = || Verdict::Unconfirmed("settings::unsigned no allowed signers".to_owned());
    for approvals in [
        vec![approval("e1", Switch::On, -30, unconfirmed())],
        vec![
            approval("e1", Switch::Off, -60, Verdict::Approved),
            approval("e2", Switch::On, -30, unconfirmed()),
        ],
    ] {
        let reading = judged(&Held::Absent, &approvals);
        assert_eq!(reading.state, Switch::On, "{reading:?}");
        let unread = reading.unread.unwrap();
        assert!(unread.starts_with(UNREADABLE), "{unread}");
        assert!(unread.contains("could not be confirmed"), "{unread}");
    }
    let outranked = [
        approval("e1", Switch::On, -60, unconfirmed()),
        approval("e2", Switch::Off, -30, Verdict::Approved),
    ];
    let reading = judged(&Held::Absent, &outranked);
    assert_eq!((reading.state, reading.unread), (Switch::Off, None));
    assert!(
        reading.why.contains("could not be confirmed"),
        "{}",
        reading.why
    );
}

/// Reviews b4, a5 and b5's low finding: an approved `on` whose `set` does
/// not parse cannot be ordered, so no `off` can be shown to be newer, and
/// it is doubted: the board reads on with the unreadable code, whatever
/// `off` the owner approved. The twin: the same approval with a readable
/// `set` reads on through the approval, and a newer approved `off` turns
/// the board off.
#[test]
fn an_approved_on_with_no_readable_set_reads_on_and_one_with_a_readable_set_is_ordered() {
    let unreadable = || {
        let (mut each, verdict) = approval("e1", Switch::On, -30, Verdict::Approved);
        each.set = "soon".to_owned();
        (each, verdict)
    };
    for approvals in [
        vec![unreadable()],
        vec![
            approval("e0", Switch::Off, -60, Verdict::Approved),
            unreadable(),
        ],
        vec![
            unreadable(),
            approval("e2", Switch::Off, -5, Verdict::Approved),
        ],
    ] {
        let reading = judged(&Held::Absent, &approvals);
        assert_eq!(reading.state, Switch::On, "{reading:?}");
        let unread = reading.unread.unwrap();
        assert!(unread.starts_with(UNREADABLE), "{unread}");
        assert!(unread.contains("e1 of on"), "{unread}");
        assert!(unread.contains("no readable set"), "{unread}");
    }
    let readable = [approval("e1", Switch::On, -30, Verdict::Approved)];
    let reading = judged(&Held::Absent, &readable);
    assert_eq!((reading.state, reading.unread), (Switch::On, None));
    let outranked = [
        approval("e1", Switch::On, -30, Verdict::Approved),
        approval("e2", Switch::Off, -5, Verdict::Approved),
    ];
    let reading = judged(&Held::Absent, &outranked);
    assert_eq!((reading.state, reading.unread), (Switch::Off, None));
}

/// Reviews a4, b4, a5 and b5's test gap: two paths to one directory are the
/// same board, two directories are not, and a path that cannot be read is
/// unknown unless it is the same path.
#[test]
fn same_directory_matches_one_folder_by_any_path_and_cannot_tell_for_a_missing_one() {
    use super::stored::{Same, same_directory};
    let crate_folder = env!("CARGO_MANIFEST_DIR");
    let source = format!("{crate_folder}/src");
    let around = format!("{crate_folder}/src/..");
    assert_eq!(same_directory(&around, crate_folder), Same::Yes);
    assert_eq!(same_directory(crate_folder, crate_folder), Same::Yes);
    assert_eq!(same_directory(&source, crate_folder), Same::No);
    assert_eq!(
        same_directory("/no/such/board", crate_folder),
        Same::Unknown
    );
    assert_eq!(
        same_directory("/no/such/board", "/no/such/board"),
        Same::Yes
    );
}

#[test]
fn an_answered_on_board_neither_confirms_nor_refuses_reads_on_unless_a_newer_confirmed_off_outranks_it()
 {
    let doubted = [approval("e1", Switch::On, -30, Verdict::Unanswered)];
    let reading = judged(&Held::Absent, &doubted);
    assert_eq!(reading.state, Switch::On, "{reading:?}");
    let unread = reading.unread.unwrap();
    assert!(unread.contains("neither confirms nor refuses"), "{unread}");
    let outranked = [
        approval("e1", Switch::On, -60, Verdict::Unanswered),
        approval("e2", Switch::Off, -30, Verdict::Approved),
    ];
    let reading = judged(&Held::Absent, &outranked);
    assert_eq!((reading.state, reading.unread), (Switch::Off, None));
    let refused = [approval("e1", Switch::On, -30, Verdict::Refused)];
    assert_eq!(judged(&Held::Absent, &refused).state, Switch::Off);
}

#[test]
fn an_off_dated_after_board_asked_the_owner_never_counts_and_one_dated_no_later_does() {
    let on = approval("e1", Switch::On, -120, Verdict::Approved);
    for (asked, why) in [
        (Some(-6), "after Board asked"),
        (Some(-60), "after Board asked"),
        (None, "no time Board asked"),
    ] {
        let approvals = [on.clone(), asked_at("e2", Switch::Off, -5, asked)];
        let reading = judged(&Held::Absent, &approvals);
        assert_eq!(reading.state, Switch::On, "{reading:?}");
        assert!(reading.why.contains(why), "{}", reading.why);
    }
    for asked in [-5, -4] {
        let within = [on.clone(), asked_at("e2", Switch::Off, -5, Some(asked))];
        assert_eq!(judged(&Held::Absent, &within).state, Switch::Off, "{asked}");
    }
}

#[test]
fn a_labelled_answer_to_a_v1_question_is_untyped_and_one_to_a_v2_question_is_not() {
    let question = |kind: &str| json!({"$type": kind, "question": "Waive?", "options": []});
    let answer = |question: &str| {
        json!({
            "$type": "plans/answer/v2", "question": question, "choice": "waive",
            "written_by": "plans/pane-answer",
        })
    };
    let held =
        |path: &str, kind: &str, value: &Value| (path.to_owned(), (kind.to_owned(), body(value)));
    let records = Referenced {
        records: vec![
            held("/q1", "plans/question/v1", &question("plans/question/v1")),
            held("/q2", "plans/question/v2", &question("plans/question/v2")),
            held("/a1", "plans/answer/v1", &answer("/q1")),
            held("/a2", "plans/answer/v2", &answer("/q2")),
        ],
        ..Referenced::default()
    };
    assert_eq!(
        super::labelled::untyped(&records, &Referenced::default()),
        vec!["/a1".to_owned()]
    );
}

#[test]
fn an_unreadable_record_or_unreadable_approvals_read_on_and_a_readable_off_reads_off() {
    let bad = Held::Unreadable("/settings/signed-rounds is degraded with x".to_owned());
    let reading = judged(&bad, &[]);
    assert_eq!(reading.state, Switch::On, "{reading:?}");
    let unread = reading.unread.unwrap();
    assert!(unread.starts_with(UNREADABLE), "{unread}");
    let why = "board::query::failed no".to_owned();
    let reading = judge(&Held::Holds(Switch::Off, String::new()), Err(&why), now());
    assert_eq!(reading.state, Switch::On, "{reading:?}");
    assert!(reading.unread.unwrap().contains("approvals"));
    let off = judged(&Held::Holds(Switch::Off, String::new()), &[]);
    assert_eq!((off.state, off.unread), (Switch::Off, None));
}

fn body(value: &Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

#[test]
fn an_answer_counts_by_its_label_and_an_unlabelled_one_does_not() {
    let pane = body(&json!({"$type": "plans/answer/v2", "written_by": "plans/pane-answer"}));
    let person = body(&json!({"$type": "plans/answer/v2", "by": {"person": "pat"}}));
    let bare = body(&json!({"$type": "plans/answer/v2", "by": {"session": "s"}}));
    let empty = body(&json!({"$type": "plans/answer/v2", "written_by": ""}));
    assert!(answer_counts(&pane) && answer_counts(&person));
    assert!(!answer_counts(&bare) && !answer_counts(&empty));
}

#[test]
fn a_decision_counts_by_its_person_and_one_a_hook_wrote_does_not() {
    let person = body(&json!({"$type": "plans/decision/v1", "by": {"person": "pat"}}));
    let hook = body(&json!({
        "$type": "plans/decision/v1", "by": {"person": "pat"}, "written_by": "hook",
    }));
    let bare = body(&json!({"$type": "plans/decision/v1", "by": {"session": "s"}}));
    assert!(decision_counts(&person));
    assert!(!decision_counts(&hook) && !decision_counts(&bare));
}

#[test]
fn a_labelled_answer_counts_for_the_revision_its_option_approves_and_a_decision_for_what_it_decides()
 {
    let question = json!({
        "$type": "plans/question/v2", "question": "Approve?", "blocks": "/changes/t",
        "options": [{"id": "approve", "text": "Approve.", "approves": "/changes/t/plans/1"}],
    });
    let answer = json!({
        "$type": "plans/answer/v2", "question": "/q", "choice": "approve",
        "written_by": "plans/pane-answer",
    });
    let unlabelled = json!({"$type": "plans/answer/v2", "question": "/q", "choice": "approve"});
    let decision = json!({
        "$type": "plans/decision/v1", "decides": "/changes/t/plans/1", "refs": ["/changes/t"],
        "by": {"person": "pat"},
    });
    let held =
        |path: &str, kind: &str, value: &Value| (path.to_owned(), (kind.to_owned(), body(value)));
    let records = Referenced {
        records: vec![
            held("/q", "plans/question/v2", &question),
            held("/a", "plans/answer/v2", &answer),
            held("/u", "plans/answer/v2", &unlabelled),
            held("/d", "plans/decision/v1", &decision),
        ],
        ..Referenced::default()
    };
    let found = labelled(&records, &Referenced::default());
    assert_eq!(
        found,
        vec![
            ("/a".to_owned(), vec!["/changes/t/plans/1".to_owned()]),
            (
                "/d".to_owned(),
                vec!["/changes/t/plans/1".to_owned(), "/changes/t".to_owned()]
            ),
        ]
    );
}
