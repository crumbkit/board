//! `review.rounds` walks a report's `follows` chain and counts, for each
//! report, the earlier findings it closed, still found or did not mention,
//! and the new ones.

use super::*;

const REPORT_SCHEMA: &str =
    include_str!("../../../../../../plugins/review/types/review/report/v1.schema.json");

/// A report asking for changes with `fields`.
fn text_of(fields: &Value) -> String {
    let base = json!({
        "$type": "review/report/v1",
        "range": format!("{}..{}", "a".repeat(40), "b".repeat(40)),
        "patch_ids": [],
        "findings": [],
        "verdict": "changes",
    });
    record(base, fields)
}

fn path(name: &str) -> String {
    format!("/reviews/{name}/report")
}

/// The finding `finding` of the report `name`.
fn of(name: &str, finding: &str) -> Value {
    json!({"report": path(name), "finding": finding})
}

impl Repo {
    /// Commits a report at /reviews/<name>/report with `fields`.
    fn round(&self, name: &str, fields: &Value) {
        self.commit(&format!("reviews/{name}/report.json"), &text_of(fields));
    }

    /// The output of `review.rounds --report <report>`, which must pass.
    fn rounds(&self, report: &str) -> Value {
        let (code, output) = self.call("rounds", &["--report", report]);
        assert_eq!(code, 0, "{output}");
        output
    }
}

/// Each round's `line`.
fn lines(output: &Value) -> Vec<&str> {
    (output["rounds"].as_array().unwrap().iter())
        .map(|round| round["line"].as_str().unwrap())
        .collect()
}

/// Three reports, each following the one before. The second closes one
/// finding of the first, repeats another, leaves out the third and raises
/// one. The third repeats the second's repeat and closes the one left out.
fn three(repo: &Repo) {
    repo.round(
        "one",
        &json!({"findings": [
            {"severity": "high", "text": "A."},
            {"severity": "medium", "text": "B."},
            {"severity": "low", "text": "C."},
        ]}),
    );
    repo.round(
        "two",
        &json!({
            "follows": path("one"),
            "closes": [of("one", "f1")],
            "findings": [
                {"id": "still-b", "severity": "medium", "text": "B.", "repeats": of("one", "f2")},
                {"id": "d", "severity": "high", "text": "D."},
            ],
        }),
    );
    repo.round(
        "three",
        &json!({
            "follows": path("two"),
            "closes": [of("one", "f3")],
            "findings": [{"id": "f1", "severity": "low", "text": "B.", "repeats": of("two", "still-b")}],
        }),
    );
}

#[test]
fn a_chain_of_three_rounds_gives_each_rounds_closed_open_new_and_unmentioned_findings() {
    let repo = Repo::new();
    three(&repo);
    let output = repo.rounds(&path("three"));
    assert_eq!(
        lines(&output),
        [
            "round 1, /reviews/one/report (changes): 0 closed (reviewer's judgement), 0 still open, 3 new (1 high, 1 medium, 1 low), 0 not mentioned",
            "round 2, /reviews/two/report (changes): 1 closed (reviewer's judgement), 1 still open, 1 new (1 high), 1 not mentioned",
            "round 3, /reviews/three/report (changes): 1 closed (reviewer's judgement), 1 still open, 0 new, 1 not mentioned",
        ]
    );
    assert_eq!(output["stopped"], Value::Null);
    // A repeat of a repeat is the finding the first round raised.
    assert_eq!(
        output["rounds"][2],
        json!({
            "report": path("three"),
            "verdict": "changes",
            "closed": [of("one", "f3")],
            "open": [of("one", "f2")],
            "new": {"high": 0, "medium": 0, "low": 0},
            "unmentioned": [of("two", "d")],
            "unknown": [],
            "line": lines(&output)[2],
        })
    );
    // An earlier round's report gives the rounds up to it.
    assert_eq!(lines(&repo.rounds(&path("two"))), lines(&output)[..2]);
}

#[test]
fn rounds_answers_the_same_from_a_cold_index_and_writes_nothing() {
    let mut repo = Repo::new();
    three(&repo);
    let head = repo.git(&["rev-parse", "HEAD"]);
    let warm = repo.rounds(&path("three"));
    repo.personal.cache = tempfile::tempdir().unwrap();
    assert_eq!(repo.rounds(&path("three")), warm);
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_finding_both_closed_and_repeated_is_open_and_a_closed_one_found_again_is_open() {
    let repo = Repo::new();
    repo.round(
        "one",
        &json!({"findings": [{"severity": "low", "text": "A."}, {"severity": "low", "text": "B."}]}),
    );
    repo.round(
        "two",
        &json!({
            "follows": path("one"),
            "closes": [of("one", "f1"), of("one", "f2")],
            "findings": [{"severity": "low", "text": "A.", "repeats": of("one", "f1")}],
        }),
    );
    repo.round(
        "three",
        &json!({
            "follows": path("two"),
            "findings": [{"severity": "low", "text": "B.", "repeats": of("one", "f2")}],
        }),
    );
    let output = repo.rounds(&path("three"));
    let round = |at: usize, key: &str| output["rounds"][at][key].clone();
    assert_eq!(round(1, "closed"), json!([of("one", "f2")]));
    assert_eq!(round(1, "open"), json!([of("one", "f1")]));
    assert_eq!(round(2, "open"), json!([of("one", "f2")]));
    assert_eq!(round(2, "unmentioned"), json!([of("one", "f1")]));
}

#[test]
fn a_reference_to_no_earlier_finding_closes_nothing_and_is_listed_and_a_right_one_closes() {
    let repo = Repo::new();
    repo.round(
        "one",
        &json!({"findings": [{"severity": "low", "text": "A."}]}),
    );
    let closing = |finding: &str, repeats: &str| {
        json!({
            "follows": path("one"),
            "closes": [of("one", finding)],
            "findings": [{"severity": "low", "text": "B.", "repeats": of("one", repeats)}],
        })
    };
    repo.round("two", &closing("f7", "f8"));
    let output = repo.rounds(&path("two"));
    let round = &output["rounds"][1];
    assert_eq!(round["closed"], json!([]));
    assert_eq!(round["open"], json!([of("two", "f1")]));
    assert_eq!(round["unmentioned"], json!([of("one", "f1")]));
    assert_eq!(round["unknown"], json!([of("one", "f8"), of("one", "f7")]));
    assert!(
        lines(&output)[1].ends_with(", 2 references to no earlier finding"),
        "{output}"
    );
    repo.round("right", &closing("f1", "f8"));
    assert_eq!(
        repo.rounds(&path("right"))["rounds"][1]["closed"],
        json!([of("one", "f1")])
    );
}

#[test]
fn one_closure_closes_one_of_two_findings_whose_names_clash_and_the_warning_says_which() {
    let repo = Repo::new();
    repo.round("one", &json!({"findings": clashing()}));
    repo.round(
        "two",
        &json!({
            "follows": path("one"),
            "closes": [of("one", "f2"), of("one", "dup")],
            "findings": [{"severity": "low", "text": "E.", "repeats": of("one", "dup-2")}],
        }),
    );
    let output = repo.rounds(&path("two"));
    assert_eq!(
        output["rounds"][0]["new"],
        json!({"high": 2, "medium": 0, "low": 3})
    );
    let round = &output["rounds"][1];
    assert_eq!(round["closed"], json!([of("one", "f2"), of("one", "dup")]));
    assert_eq!(round["open"], json!([of("one", "dup-2")]));
    assert_eq!(
        round["unmentioned"],
        json!([of("one", "f2-3"), of("one", "f2-2")])
    );
    let arguments = ["--json", "call", "review.rounds", "--report", &path("two")];
    let ran = repo.run(&arguments, &[]);
    let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    for clash in CLASHES {
        assert!(shown.contains(clash), "{clash}: {shown}");
    }
}

#[test]
fn a_chain_stops_at_a_dangling_link_and_at_a_loop_naming_it_and_gives_what_it_has() {
    let repo = Repo::new();
    repo.round("one", &json!({"follows": path("gone")}));
    repo.round("two", &json!({"follows": path("one")}));
    let output = repo.rounds(&path("two"));
    assert_eq!(output["rounds"].as_array().unwrap().len(), 2);
    assert_eq!(
        output["stopped"],
        "/reviews/one/report follows /reviews/gone/report, where no readable report is, so earlier rounds are missing"
    );
    repo.round("one", &json!({"follows": path("two")}));
    let output = repo.rounds(&path("two"));
    assert_eq!(output["rounds"].as_array().unwrap().len(), 2);
    assert_eq!(
        output["stopped"],
        "/reviews/one/report follows /reviews/two/report, which is already in the chain"
    );
}

#[test]
fn a_chain_in_a_mounted_board_resolves_its_links_and_findings_inside_that_board() {
    let repo = Repo::new();
    let one = text_of(&json!({"findings": [{"severity": "low", "text": "A."}]}));
    let two = text_of(&json!({"follows": path("one"), "closes": [of("one", "f1")]}));
    let (_library, mount) = library(&[
        ("reviews/one/report.json", &one),
        ("reviews/two/report.json", &two),
        (".board/types/review/report/v1.schema.json", REPORT_SCHEMA),
    ]);
    repo.commit("shared.json", &mount.to_string());
    // The board's own report at the same path is another report.
    repo.round("one", &json!({}));
    let output = repo.rounds("/shared/reviews/two/report");
    assert_eq!(output["stopped"], Value::Null);
    assert_eq!(output["rounds"][0]["report"], "/shared/reviews/one/report");
    assert_eq!(
        output["rounds"][1]["closed"],
        json!([{"report": "/shared/reviews/one/report", "finding": "f1"}])
    );
}

#[test]
fn a_report_of_a_subject_has_rounds_and_a_path_with_no_report_is_refused() {
    let repo = Repo::new();
    let subject = json!({
        "$type": "review/report/v1",
        "subject": {"record": "/README.md", "blob": "a".repeat(40)},
        "findings": [{"severity": "medium", "text": "A."}],
        "verdict": "comment",
    });
    repo.commit("reviews/plan/report.json", &subject.to_string());
    assert_eq!(
        lines(&repo.rounds(&path("plan"))),
        [
            "round 1, /reviews/plan/report (comment): 0 closed (reviewer's judgement), 0 still open, 1 new (1 medium), 0 not mentioned"
        ]
    );
    let (code, refused) = repo.call("rounds", &["--report", &path("none")]);
    assert_eq!(
        (code, &refused["code"]),
        (1, &json!("review::report::not_found")),
        "{refused}"
    );
}
