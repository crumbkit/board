//! A run the plugin cannot read is counted as unreadable by `runs.latest`
//! and `runs.trend`, and its twin, which differs in one field the plugin
//! can read, counts. The pairs run in parts, one test each, so each stays
//! well under the slow lane's one-minute limit for a test.

use std::ops::Range;

use super::*;

/// Each run the plugin cannot read, by the fields it adds to a run, beside
/// its twin that the plugin reads.
fn pairs() -> Vec<(Value, Value)> {
    let result = |fields: Value| json!({"results": [fields]});
    vec![
        (
            json!({"started": "soon"}),
            json!({"started": "2026-10-01T09:00:00Z"}),
        ),
        (
            json!({"started": 5}),
            json!({"started": "2026-10-01T09:00:00+02:00"}),
        ),
        (
            json!({"started": "2026-10-01T09:00:00"}),
            json!({"started": "2026-10-01T09:00Z"}),
        ),
        (
            json!({"started": "2026-10-01T09:00:60Z"}),
            json!({"started": "2026-10-01T09:00:59Z"}),
        ),
        (
            json!({"finished": "2026-10-01"}),
            json!({"finished": "2026-10-01T09:05:00Z"}),
        ),
        (json!({"finished": 5}), json!({"finished": null})),
        (json!({"results": null}), json!({"results": []})),
        (
            json!({"results": ["a"]}),
            result(json!({"case": "a", "outcome": "pass"})),
        ),
        (
            result(json!({"outcome": "pass"})),
            result(json!({"case": "a", "outcome": "pass", "measures": null})),
        ),
        (
            result(json!({"case": "a", "measures": [1]})),
            result(json!({"case": "a", "measures": {"ms": 1}})),
        ),
        (
            result(json!({"case": "a", "outcome": "pass", "trial": "first"})),
            result(json!({"case": "a", "outcome": "pass", "trial": 1})),
        ),
        (
            json!({"measures": {"s": [1]}}),
            json!({"measures": {"s": "fast"}}),
        ),
        (
            json!({"measures": {"s": null}}),
            json!({"measures": {"s": true}}),
        ),
    ]
}

/// The pairs of [`pairs`], in parts. One test runs each part.
const PARTS: [Range<usize>; 4] = [0..4, 4..7, 7..10, 10..13];

/// Each pair is in exactly one part, so a new pair is not left out
/// silently.
#[test]
fn every_unreadable_run_and_its_twin_is_in_exactly_one_part() {
    let rows: Vec<usize> = PARTS.iter().cloned().flatten().collect();
    assert_eq!(rows, (0..pairs().len()).collect::<Vec<_>>());
}

/// For each pair in the rows `part` of [`pairs`], in a board that holds
/// both runs, `runs.latest` answers the twin and counts one run
/// unreadable, and `runs.trend` counts it unreadable with and without a
/// case.
fn the_unreadable_run_is_unreadable_and_its_twin_counts(part: Range<usize>) {
    for (unreadable, twin) in pairs().drain(part) {
        let runs = [("unreadable", &unreadable), ("twin", &twin)]
            .map(|(name, fields)| (name.to_owned(), day(1, fields)));
        let (board, _repository) = loosely_mounted(&runs);
        let output = latest(&board, LOOSE);
        assert_eq!(
            (
                &output["run"]["path"],
                &output["unreadable"],
                &output["not_counted"]
            ),
            (&json!(format!("{LOOSE}/runs/twin")), &json!(1), &json!(0)),
            "{unreadable} {twin}: {output}"
        );
        for case in [&[][..], &["--case", "a"]] {
            let flags: Vec<&str> = ["--measure", "ms"].iter().chain(case).copied().collect();
            assert_eq!(
                trend(&board, LOOSE, &flags).1["unreadable"],
                1,
                "{unreadable}"
            );
        }
    }
}

#[test]
fn a_run_whose_start_the_plugin_cannot_read_is_unreadable_and_its_twin_counts() {
    the_unreadable_run_is_unreadable_and_its_twin_counts(PARTS[0].clone());
}

#[test]
fn a_run_whose_finish_or_results_the_plugin_cannot_read_is_unreadable_and_its_twin_counts() {
    the_unreadable_run_is_unreadable_and_its_twin_counts(PARTS[1].clone());
}

#[test]
fn a_run_with_a_result_the_plugin_cannot_read_is_unreadable_and_its_twin_counts() {
    the_unreadable_run_is_unreadable_and_its_twin_counts(PARTS[2].clone());
}

#[test]
fn a_run_whose_trial_or_measures_the_plugin_cannot_read_is_unreadable_and_its_twin_counts() {
    the_unreadable_run_is_unreadable_and_its_twin_counts(PARTS[3].clone());
}
