//! `review.post` has the personal board's boundary check the comment,
//! posts the whole comment with the stand-in gh, and records where it went.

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

    /// A rule in the personal board that refuses `acme-` and three digits,
    /// and a boundary on o's repositories that lists only the actions
    /// `github.*`, as every real boundary does, and checks comments against
    /// it.
    fn guarded(&self) {
        let personal = &self.personal;
        personal.write("private/names.txt", "acme-\\d{3}\n");
        let rule = json!({
            "$type": "controls/control/v1",
            "requirement": "A test.",
            "purpose": "A test.",
            "rule": {"check": "pattern", "file": "/private/names.txt", "quote": "match-only"},
        });
        personal.write("controls/names.json", &rule.to_string());
        let boundary = json!({
            "$type": "boundary/boundary/v1",
            "to": "github:o/*",
            "actions": ["github.*"],
            "checks": [{"control": "/controls/names", "parts": ["comment.body"]}],
        });
        personal.write("boundaries/o.json", &boundary.to_string());
    }

    /// The crossings the personal board holds.
    fn crossings(&self) -> Vec<Value> {
        let directory = self.personal.board.workdir().join("crossings");
        std::fs::read_dir(directory).map_or_else(
            |_| Vec::new(),
            |entries| {
                (entries.map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap()))
                    .map(|text| serde_json::from_str(&text).unwrap())
                    .collect()
            },
        )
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
fn a_post_whose_comment_the_boundary_refuses_sends_nothing_and_one_it_passes_posts_and_records_the_crossing()
 {
    let repo = Repo::new();
    repo.guarded();
    let private = json!({"findings": [{"severity": "low", "text": "Ask acme-123."}]});
    repo.reported(&private);
    let (code, refused) = repo.post();
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "review::boundary::refused", "{refused}");
    assert_eq!(refused["fields"]["code"], "boundary::check::failed");
    assert_eq!(repo.gh_calls(), 0);
    assert_eq!(repo.get("/reviews/r1/report").get("source"), None);
    repo.reported(&json!({}));
    let (code, posted) = repo.post();
    assert_eq!(code, 0, "{posted}");
    assert_eq!(posted, json!({"comment": COMMENT_URL, "posted": true}));
    assert_eq!(repo.gh_calls(), 1);
    let passed: Vec<Value> = (repo.crossings().into_iter())
        .filter(|crossing| crossing.get("result").is_some())
        .collect();
    assert_eq!(passed.len(), 1, "{passed:?}");
    assert_eq!(passed[0]["action"], "github.comment");
    assert_eq!(passed[0]["to"], "github:o/r");
    assert_eq!(passed[0]["result"], COMMENT_URL);
}

#[test]
fn a_post_whose_personal_board_has_no_boundary_sends_nothing_and_one_with_the_boundary_posts() {
    let repo = Repo::without_boundary();
    repo.reported(&json!({}));
    let (code, refused) = repo.post();
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "review::board::refused", "{refused}");
    assert_eq!(repo.gh_calls(), 0);
    let repo = Repo::new();
    repo.reported(&json!({}));
    repo.posted();
}
