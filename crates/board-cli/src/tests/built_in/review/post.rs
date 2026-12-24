//! `review.post` posts the whole comment with the stand-in gh and records
//! where it went in the report's `source`. It checks no boundary.

use super::*;

const PR: &str = "https://github.com/o/r/pull/7";

fn range() -> String {
    format!("{}..{}", "a".repeat(40), "b".repeat(40))
}

fn report() -> Value {
    json!({
        "$type": "review/report/v1",
        "range": range(),
        "patch_ids": [],
        "findings": [
            {"severity": "high", "file": "src/sync.rs", "line": 3, "text": "Ask @alice about the lock."},
            {"severity": "low", "text": "The change has no test."},
        ],
        "verdict": "changes",
        "by": {"program": "claude-opus"},
    })
}

fn expected() -> String {
    format!(
        "**Review: changes** by claude-opus\n\nCommits `{}`.\n\n- **high** `src/sync.rs:3` Ask @\u{200d}alice about the lock.\n- **low** The change has no test.\n\n---\nReport /reviews/r1/report, for {PR}.\n",
        range()
    )
}

impl Repo {
    /// Commits a report at /reviews/r1/report holding `report()` with
    /// `fields`.
    fn reported(&self, fields: &Value) {
        self.commit("reviews/r1/report.json", &record(report(), fields));
    }

    fn post_to(&self, pr: &str) -> (u8, Value) {
        self.call("post", &["--report", "/reviews/r1/report", "--pr", pr])
    }

    fn post(&self) -> (u8, Value) {
        self.post_to(PR)
    }

    /// Posts, which must succeed.
    fn posted(&self) {
        let (code, posted) = self.post();
        assert_eq!(code, 0, "{posted}");
        assert_eq!(posted["posted"], true, "{posted}");
    }

    fn gh_calls(&self) -> usize {
        std::fs::read_to_string(self.bin.workdir().join("gh-calls.txt"))
            .map_or(0, |calls| calls.lines().count())
    }

    fn gh_file(&self, name: &str) -> String {
        std::fs::read_to_string(self.bin.workdir().join(name)).unwrap()
    }
}

#[test]
fn a_post_posts_the_whole_comment_and_records_where_it_went() {
    let repo = Repo::new();
    repo.reported(&json!({}));
    assert_eq!(repo.gh_calls(), 0);
    let (code, posted) = repo.post();
    assert_eq!(code, 0, "{posted}");
    assert_eq!(posted, json!({"comment": COMMENT_URL, "posted": true}));
    assert_eq!(
        repo.gh_file("gh-argv.txt").lines().collect::<Vec<_>>(),
        ["pr", "comment", PR, "--body-file", "-"]
    );
    assert_eq!(repo.gh_file("gh-stdin.txt"), expected());
    assert_eq!(
        repo.get("/reviews/r1/report"),
        record(report(), &json!({"source": COMMENT_URL}))
            .parse::<Value>()
            .unwrap()
    );
}

#[test]
fn a_post_says_which_earlier_findings_the_review_closed_and_marks_the_repeated_ones() {
    let repo = Repo::new();
    let earlier = |finding: &str| json!({"report": "/reviews/r0/report", "finding": finding});
    repo.reported(&json!({
        "follows": "/reviews/r0/report",
        "closes": [earlier("f1"), earlier("f3")],
        "findings": [
            {"id": "f1", "severity": "high", "file": "src/sync.rs", "line": 3, "text": "Still there.", "repeats": earlier("f2")},
            {"id": "f2", "severity": "low", "text": "New."},
        ],
    }));
    repo.posted();
    let comment = repo.gh_file("gh-stdin.txt");
    let expected = "\n- **high** `src/sync.rs:3` (repeats f2 of /reviews/r0/report) Still there.\n- **low** New.\n\nCloses, in the reviewer's judgement: f1 of /reviews/r0/report, f3 of /reviews/r0/report.\n\nFollows /reviews/r0/report.\n";
    assert!(comment.contains(expected), "{comment}");
}

#[test]
fn a_post_whose_report_has_a_source_skips_and_one_without_a_source_posts() {
    let repo = Repo::new();
    repo.reported(&json!({}));
    assert_eq!(repo.post().1["posted"], true);
    let (code, again) = repo.post();
    assert_eq!(code, 0, "{again}");
    assert_eq!(again, json!({"comment": COMMENT_URL, "posted": false}));
    assert_eq!(repo.gh_calls(), 1);
}

#[test]
fn a_post_whose_gh_fails_records_no_source_and_a_rerun_posts() {
    let repo = Repo::new();
    repo.reported(&json!({}));
    repo.bin.write("gh-exit.txt", Item::File("1"));
    let (code, failed) = repo.post();
    assert_eq!(code, 1);
    assert_eq!(failed["code"], "review::gh::failed");
    assert_eq!(failed["fields"]["exit"], 1);
    let message = failed["message"].as_str().unwrap();
    assert!(message.contains("HTTP 502: Bad Gateway"), "{message}");
    assert_eq!(repo.get("/reviews/r1/report").get("source"), None);
    repo.bin.write("gh-exit.txt", Item::File("0"));
    let (code, posted) = repo.post();
    assert_eq!(code, 0, "{posted}");
    assert_eq!(posted["posted"], true);
    assert_eq!(repo.gh_calls(), 2);
}

#[test]
fn a_post_whose_gh_prints_another_url_records_no_source_and_one_printing_the_comment_posts() {
    let repo = Repo::new();
    repo.reported(&json!({}));
    repo.bin.write(
        "gh-url.txt",
        Item::File("https://github.com/o/r/pull/70#issuecomment-1\n"),
    );
    let (code, failed) = repo.post();
    assert_eq!((code, &failed["code"]), (1, &json!("review::gh::failed")));
    let message = failed["message"].as_str().unwrap();
    assert!(message.contains("may have posted the comment"), "{message}");
    assert_eq!(repo.get("/reviews/r1/report").get("source"), None);
    repo.bin.write("gh-url.txt", Item::Deleted);
    assert_eq!(
        repo.post(),
        (0, json!({"comment": COMMENT_URL, "posted": true}))
    );
}

#[test]
fn a_report_that_is_not_there_is_refused_as_not_found_and_one_that_is_there_posts() {
    let repo = Repo::new();
    let (code, missing) = repo.post();
    assert_eq!(
        (code, &missing["code"]),
        (1, &json!("review::report::not_found"))
    );
    repo.reported(&json!({}));
    repo.posted();
}

#[test]
fn a_report_its_schema_refuses_is_refused_as_not_found_and_a_valid_one_posts() {
    let repo = Repo::new();
    repo.reported(&json!({"by": {}}));
    let (code, invalid) = repo.post();
    assert_eq!(
        (code, &invalid["code"]),
        (1, &json!("review::report::not_found"))
    );
    assert_eq!(repo.gh_calls(), 0);
    repo.reported(&json!({}));
    repo.posted();
}

#[test]
fn a_pull_request_that_is_not_a_github_pull_request_url_is_refused_and_one_that_is_posts() {
    let repo = Repo::new();
    repo.reported(&json!({}));
    for pr in ["7", "https://github.com/o/r#x/pull/7"] {
        let (code, refused) = repo.post_to(pr);
        assert_eq!(
            (code, &refused["code"]),
            (1, &json!("board::plugin::bad_input")),
            "{pr}"
        );
    }
    repo.posted();
}

#[test]
fn a_post_checks_no_boundary_and_posts_with_a_personal_board_that_enables_none() {
    let repo = Repo::new();
    let named = json!({"findings": [{"severity": "low", "text": "Ask acme-123."}]});
    repo.reported(&named);
    let (code, posted) = repo.post();
    assert_eq!(code, 0, "{posted}");
    assert_eq!(posted, json!({"comment": COMMENT_URL, "posted": true}));
    assert_eq!(repo.gh_calls(), 1);
    assert!(repo.gh_file("gh-stdin.txt").contains("Ask acme-123."));
    assert_eq!(repo.get("/reviews/r1/report")["source"], COMMENT_URL);
}

#[test]
fn a_post_whose_report_changed_while_gh_ran_warns_with_the_comment_and_an_unchanged_one_records_it()
{
    let repo = Repo::new();
    repo.reported(&json!({}));
    let file = repo.root().join("reviews/r1/report.json");
    let changed = record(report(), &json!({"verdict": "comment"}));
    repo.bin.write(
        "gh-before.sh",
        Item::File(&format!("printf '%s' '{changed}' > '{}'\n", file.display())),
    );
    let ran = repo.run(
        &[
            "--json",
            "call",
            "review.post",
            "--report",
            "/reviews/r1/report",
            "--pr",
            PR,
        ],
        &[],
    );
    assert_eq!(ran.code, 1, "{}", text(&ran.stdout));
    let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(shown.contains(COMMENT_URL), "{shown}");
    assert_eq!(repo.get("/reviews/r1/report").get("source"), None);
    repo.bin.write("gh-before.sh", Item::Deleted);
    repo.git(&["checkout", "--", "reviews/r1/report.json"]);
    repo.posted();
    assert_eq!(repo.get("/reviews/r1/report")["source"], COMMENT_URL);
}

/// A comment leaves out a part of the report's author that holds a
/// right-to-left override, and keeps the same part without it.
#[test]
fn a_comment_leaves_out_an_author_part_with_a_hidden_character_and_keeps_its_twin() {
    for (agent, heading) in [
        ("x\u{202e}name", "**Review: changes** by claude-opus\n"),
        ("x name", "**Review: changes** by claude-opus, x name\n"),
    ] {
        let repo = Repo::new();
        repo.reported(&json!({"by": {"program": "claude-opus", "agent": agent}}));
        repo.posted();
        let comment = repo.gh_file("gh-stdin.txt");
        assert!(comment.starts_with(heading), "{comment}");
    }
}
