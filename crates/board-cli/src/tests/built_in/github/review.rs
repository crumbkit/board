//! `review`: a pull-request review with line comments reaches GitHub only
//! after the PR's head is read, the verdict's own checks pass and the
//! boundary passes the body and every comment, and each posted review is
//! recorded.
//!
//! The stub gh answers by rule, as `release.rs` describes, so a test sees
//! every call in order and no call reaches GitHub.

use super::desk::{Desk, put_file, remove};
use super::release::{GH, answer, log, stdin};
use super::*;

/// The commit the pull request is at.
const HEAD: &str = "1111111111111111111111111111111111111111";
/// A commit the pull request was at before a push.
const OLD: &str = "2222222222222222222222222222222222222222";
const REVIEW_URL: &str = "https://github.com/octo/widgets/pull/12#pullrequestreview-80";
/// The POST that sends a review of pull request 12.
const POST: &str = "api --method POST repos/octo/widgets/pulls/12/reviews --input -";
/// A comment on one line and one on a range, as `--comments` takes them.
const COMMENTS: &str = r#"[{"path": "src/lever.rs", "line": 4, "body": "Name this."}, {"path": "src/lever.rs", "start_line": 7, "line": 9, "side": "LEFT", "body": "Gone?"}]"#;

/// A desk whose stub gh answers by rule: pull request 12 by `octo-author`
/// at [`HEAD`], changing `files`, read by the account `login`, and a POST
/// of its review that GitHub takes as review 80.
fn desk(login: &str, files: &[&str]) -> Desk {
    let desk = Desk::new();
    put_file(&desk.bin().join("gh"), GH);
    let pull = json!({
        "number": 12,
        "title": "Add a lever",
        "user": {"login": "octo-author"},
        "head": {"sha": HEAD},
        "changed_files": files.len(),
    });
    answer(
        &desk,
        "api repos/octo/widgets/pulls/12",
        0,
        &pull.to_string(),
        "",
    );
    let user = json!({"login": login}).to_string();
    answer(&desk, "api user", 0, &user, "");
    let listed = files
        .iter()
        .fold(String::new(), |listed, file| listed + file + "\n");
    let pages = "api --paginate --jq * repos/octo/widgets/pulls/12/files*";
    answer(&desk, pages, 0, &listed, "");
    let taken = json!({
        "id": 80,
        "html_url": REVIEW_URL,
        "submitted_at": "2026-12-03T10:00:00Z",
    });
    answer(&desk, POST, 0, &taken.to_string(), "");
    desk
}

/// Makes the stub gh's rule numbered `rule` print `out` and `err` and
/// exit with `code`, keeping its pattern.
fn reanswer(desk: &Desk, rule: &str, code: u8, out: &str, err: &str) {
    let rule = desk.bin().join("rules").join(rule);
    put_file(&rule.join("out"), out);
    put_file(&rule.join("err"), err);
    put_file(&rule.join("exit"), &code.to_string());
}

/// The rule [`desk`] adds first, which answers the read of the pull
/// request, and the one it adds last, which answers the POST.
const PULL_RULE: &str = "000";
const POST_RULE: &str = "003";

/// A desk read by `octo-bot`, whose pull request changes two files.
fn plain() -> Desk {
    desk("octo-bot", &["src/lever.rs", "README.md"])
}

/// The flags of a review of pull request 12 at `head` with `verdict`.
fn flags<'a>(head: &'a str, verdict: &'a str, comments: &'a str) -> Vec<&'a str> {
    vec![
        "--number",
        "12",
        "--head",
        head,
        "--verdict",
        verdict,
        "--body",
        "Two notes.",
        "--comments",
        comments,
    ]
}

/// Whether any run of the stub gh posted a review.
fn posted(desk: &Desk) -> bool {
    log(desk).iter().any(|run| run == POST)
}

/// The JSON the last POST sent.
fn sent(desk: &Desk) -> Value {
    let runs = log(desk);
    let n = runs.iter().rposition(|run| run == POST).unwrap() + 1;
    serde_json::from_str(&stdin(desk, n)).unwrap()
}

/// The code and fields of a call that failed.
fn refusal(desk: &Desk, flags: &[&str]) -> (Value, Value) {
    let (ran, document) = desk.call("review", flags);
    assert_eq!(ran.code, 1, "{document}");
    (document["code"].clone(), document)
}

/// The review records the personal board holds, by file name.
fn reviews(desk: &Desk) -> Vec<String> {
    let folder = desk.personal.workdir().join("gh/octo/widgets/reviews");
    std::fs::read_dir(folder).map_or_default(|entries| {
        entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    })
}

/// A rule at /rules/widgets/signing-owner over the checkout's src/sign.rs.
fn signing_rule(desk: &Desk) {
    let rule = json!({
        "$type": "rules/rule/v1",
        "requirement": "Signing has one owner.",
        "purpose": "A test.",
        "paths": ["repos/widgets/src/sign.rs"],
    });
    desk.write("rules/widgets/signing-owner.json", &rule.to_string());
}

#[test]
fn an_approve_behind_the_pulls_head_is_refused_and_sends_and_writes_nothing_and_one_at_the_head_posts()
 {
    let desk = plain();
    let (code, document) = refusal(&desk, &flags(OLD, "approve", "[]"));
    assert_eq!(code, "github::review::head_moved", "{document}");
    let message = document["message"].as_str().unwrap();
    assert!(message.contains(OLD) && message.contains(HEAD), "{message}");
    assert!(!posted(&desk));
    assert_eq!(reviews(&desk), Vec::<String>::new());
    assert!(!desk.personal.workdir().join("crossings").exists());
    let output = desk.output("review", &flags(HEAD, "approve", "[]"));
    assert_eq!(output["review_id"], 80, "{output}");
    let body = sent(&desk);
    assert_eq!(
        (&body["event"], &body["commit_id"]),
        (&json!("APPROVE"), &json!(HEAD))
    );
}

#[test]
fn a_comment_or_request_changes_behind_the_head_posts_on_the_old_commit_as_stale_and_one_at_the_head_is_not_stale()
 {
    let desk = plain();
    for verdict in ["comment", "request-changes"] {
        let output = desk.output("review", &flags(OLD, verdict, COMMENTS));
        assert_eq!(
            (&output["head"], &output["pull_head"]),
            (&json!(OLD), &json!(HEAD)),
            "{output}"
        );
        assert_eq!(sent(&desk)["commit_id"], OLD);
        let record = desk.record("/gh/octo/widgets/reviews/80").unwrap();
        assert_eq!(
            (&record["head"], &record["pull_head"], &record["stale"]),
            (&json!(OLD), &json!(HEAD), &json!(true)),
            "{record}"
        );
        remove(
            &desk
                .personal
                .workdir()
                .join("gh/octo/widgets/reviews/80.json"),
        );
    }
    let output = desk.output("review", &flags(HEAD, "comment", COMMENTS));
    assert!(output.get("pull_head").is_none(), "{output}");
    let record = desk.record("/gh/octo/widgets/reviews/80").unwrap();
    assert_eq!(record["stale"], false);
}

#[test]
fn a_comment_review_sends_every_line_comment_and_writes_the_review_and_pull_records() {
    let desk = plain();
    let output = desk.output("review", &flags(HEAD, "comment", COMMENTS));
    assert_eq!(
        sent(&desk),
        json!({
            "commit_id": HEAD,
            "event": "COMMENT",
            "body": "Two notes.",
            "comments": [
                {"path": "src/lever.rs", "line": 4, "side": "RIGHT", "body": "Name this."},
                {
                    "path": "src/lever.rs",
                    "start_line": 7,
                    "start_side": "LEFT",
                    "line": 9,
                    "side": "LEFT",
                    "body": "Gone?"
                },
            ],
        })
    );
    assert_eq!(
        (&output["sent"], &output["path"], &output["review_id"]),
        (
            &json!(REVIEW_URL),
            &json!("/gh/octo/widgets/reviews/80"),
            &json!(80)
        )
    );
    let record = desk.record("/gh/octo/widgets/reviews/80").unwrap();
    let crossing = output["crossing"].as_str().unwrap();
    assert_eq!(
        record,
        json!({
            "$type": "github/review/v1",
            "pull": "/gh/octo/widgets/pulls/12",
            "review_id": 80,
            "url": REVIEW_URL,
            "head": HEAD,
            "pull_head": HEAD,
            "stale": false,
            "verdict": "comment",
            "body": "Two notes.",
            "comments": [
                {"path": "src/lever.rs", "line": 4, "side": "RIGHT", "body": "Name this."},
                {"path": "src/lever.rs", "start_line": 7, "line": 9, "side": "LEFT", "body": "Gone?"},
            ],
            "crossing": crossing,
            "digest": output["digest"],
            "by": {"agent": "gh account octo-bot"},
            "sent": "2026-12-03T10:00:00Z",
        })
    );
    assert_eq!(
        desk.record("/gh/octo/widgets/pulls/12").unwrap(),
        json!({
            "$type": "github/pull/v2",
            "repository": "/repositories/octo/widgets",
            "number": 12,
            "title": "Add a lever",
        })
    );
    let crossed = desk.record(crossing).unwrap();
    assert_eq!(
        (&crossed["action"], &crossed["result"]),
        (&json!("github.review"), &json!(REVIEW_URL))
    );
    let checked = desk.run_in(desk.personal.workdir(), &["--json", "check"], &[]);
    let checked = json(&checked);
    assert_eq!(checked["summary"]["degraded"], 0, "{checked}");
}

#[test]
fn comments_that_do_not_read_as_line_comments_are_refused_by_board_and_their_twins_post() {
    let desk = plain();
    for (bad, good) in [
        ("not json", "[]"),
        (
            r#"[{"path": "../x.rs", "line": 1, "body": "b"}]"#,
            r#"[{"path": "x.rs", "line": 1, "body": "b"}]"#,
        ),
        (
            r#"[{"path": "x.rs", "line": 0, "body": "b"}]"#,
            r#"[{"path": "x.rs", "line": 1, "body": "b"}]"#,
        ),
        (
            r#"[{"path": "x.rs", "start_line": 3, "line": 3, "body": "b"}]"#,
            r#"[{"path": "x.rs", "start_line": 2, "line": 3, "body": "b"}]"#,
        ),
        (
            r#"[{"path": "x.rs", "line": 1, "side": "MIDDLE", "body": "b"}]"#,
            r#"[{"path": "x.rs", "line": 1, "side": "RIGHT", "body": "b"}]"#,
        ),
        (
            r#"[{"path": "x.rs", "line": 1, "body": ""}]"#,
            r#"[{"path": "x.rs", "line": 1, "body": "b"}]"#,
        ),
    ] {
        let (code, document) = refusal(&desk, &flags(HEAD, "comment", bad));
        assert_eq!(code, "board::plugin::bad_input", "{bad}: {document}");
        let output = desk.output("review", &flags(HEAD, "comment", good));
        assert_eq!(output["review_id"], 80, "{good}");
        remove(
            &desk
                .personal
                .workdir()
                .join("gh/octo/widgets/reviews/80.json"),
        );
    }
}

#[test]
fn one_failing_comment_body_refuses_the_whole_review_and_clean_bodies_post() {
    let desk = plain();
    desk.refuse(&["review.*"], "github.*");
    let private = r#"[{"path": "src/lever.rs", "line": 4, "body": "Fine."}, {"path": "src/lever.rs", "line": 5, "body": "See acme-123."}]"#;
    let (code, document) = refusal(&desk, &flags(HEAD, "comment", private));
    assert_eq!(code, "github::boundary::refused", "{document}");
    let parts: Vec<&Value> = (document["fields"]["failures"].as_array().unwrap().iter())
        .map(|failure| &failure["part"])
        .collect();
    assert_eq!(parts, [&json!("review.comment.1.body")]);
    assert!(!posted(&desk));
    assert_eq!(reviews(&desk), Vec::<String>::new());
    let output = desk.output("review", &flags(HEAD, "comment", COMMENTS));
    assert_eq!(output["review_id"], 80);
}

#[test]
fn a_part_a_covering_boundary_leaves_unchecked_is_refused_and_naming_review_parts_posts() {
    let desk = plain();
    desk.refuse(&["comment.body"], "github.*");
    let (code, document) = refusal(&desk, &flags(HEAD, "comment", COMMENTS));
    assert_eq!(code, "github::review::unchecked", "{document}");
    let unchecked = &document["fields"]["unchecked"];
    assert_eq!(
        unchecked,
        &json!([
            "review.body",
            "review.comment.0.body",
            "review.comment.0.path",
            "review.comment.1.body",
            "review.comment.1.path"
        ])
    );
    let hint = document["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("review.*"), "{hint}");
    assert!(!posted(&desk));
    desk.refuse(&["comment.body", "review.*"], "github.*");
    let output = desk.output("review", &flags(HEAD, "comment", COMMENTS));
    assert_eq!(output["review_id"], 80);
}

#[test]
fn an_approve_touching_a_signing_owner_file_is_refused_and_a_comment_on_it_posts() {
    let desk = desk("octo-bot", &["src/sign.rs", "README.md"]);
    signing_rule(&desk);
    let (code, document) = refusal(&desk, &flags(HEAD, "approve", "[]"));
    assert_eq!(code, "github::review::signing_owner", "{document}");
    assert_eq!(document["fields"]["files"], json!(["src/sign.rs"]));
    assert!(!posted(&desk));
    let output = desk.output("review", &flags(HEAD, "comment", "[]"));
    assert_eq!(output["review_id"], 80);
}

#[test]
fn an_approve_with_a_mount_and_no_signing_owner_file_posts() {
    let desk = plain();
    signing_rule(&desk);
    let output = desk.output("review", &flags(HEAD, "approve", "[]"));
    assert_eq!(output["review_id"], 80);
}

#[test]
fn an_approve_from_a_checkout_no_board_mounts_is_refused_and_a_comment_posts() {
    let desk = plain();
    remove(&desk.personal.workdir().join("repos/widgets.json"));
    let (ran, document) = desk.call_at(None, true, "review", &flags(HEAD, "approve", "[]"), &[]);
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(document["code"], "github::review::signing_owner");
    assert!(!posted(&desk));
    let (ran, document) = desk.call_at(None, true, "review", &flags(HEAD, "comment", "[]"), &[]);
    assert_eq!(ran.code, 0, "{document}");
}

#[test]
fn an_approve_whose_file_list_github_cuts_short_is_refused_and_a_whole_list_posts() {
    let desk = plain();
    // GitHub lists at most 3,000 files, so a longer pull request reads short.
    let pull = |count: u64| {
        json!({"user": {"login": "o"}, "head": {"sha": HEAD}, "changed_files": count}).to_string()
    };
    reanswer(&desk, PULL_RULE, 0, &pull(3), "");
    let (code, _) = refusal(&desk, &flags(HEAD, "approve", "[]"));
    assert_eq!(code, "github::review::signing_owner");
    reanswer(&desk, PULL_RULE, 0, &pull(2), "");
    let output = desk.output("review", &flags(HEAD, "approve", "[]"));
    assert_eq!(output["review_id"], 80);
}

#[test]
fn an_approve_or_request_changes_on_the_gh_logins_own_pull_is_refused_and_a_comment_posts() {
    let desk = desk("Octo-Author", &["README.md"]);
    for verdict in ["approve", "request-changes"] {
        let (code, document) = refusal(&desk, &flags(HEAD, verdict, "[]"));
        assert_eq!(code, "github::review::own_pull", "{verdict}: {document}");
        let message = document["message"].as_str().unwrap();
        assert!(message.contains("comment"), "{message}");
    }
    assert!(!posted(&desk));
    let output = desk.output("review", &flags(HEAD, "comment", "[]"));
    assert_eq!(output["review_id"], 80);
}

#[test]
fn a_review_github_rejects_is_refused_with_its_message_and_writes_no_record_and_one_it_takes_does()
{
    let desk = plain();
    let rejected = json!({
        "message": "Validation Failed",
        "errors": ["Line could not be resolved"],
    });
    reanswer(
        &desk,
        POST_RULE,
        1,
        &rejected.to_string(),
        "gh: Validation Failed (HTTP 422)",
    );
    let (code, document) = refusal(&desk, &flags(HEAD, "comment", COMMENTS));
    assert_eq!(code, "github::review::rejected", "{document}");
    let message = document["message"].as_str().unwrap();
    assert!(message.contains("Line could not be resolved"), "{message}");
    assert_eq!(reviews(&desk), Vec::<String>::new());
    let taken = json!({"id": 80, "html_url": REVIEW_URL, "submitted_at": "2026-12-03T10:00:00Z"});
    reanswer(&desk, POST_RULE, 0, &taken.to_string(), "");
    desk.output("review", &flags(HEAD, "comment", COMMENTS));
    assert_eq!(reviews(&desk), ["80.json"]);
}

#[test]
fn a_record_write_refused_after_the_post_names_the_reviews_url_and_a_free_path_is_written() {
    let desk = plain();
    let taken = "gh/octo/widgets/reviews/80.json";
    desk.write(taken, r#"{"$type": "github/review/v1"}"#);
    let (code, document) = refusal(&desk, &flags(HEAD, "comment", COMMENTS));
    assert_ne!(code, "github::review::rejected", "{document}");
    let message = document["message"].as_str().unwrap();
    assert!(
        message.contains(REVIEW_URL) && message.contains("do not send it again"),
        "{message}"
    );
    assert_eq!(document["fields"]["sent"], REVIEW_URL);
    remove(&desk.personal.workdir().join(taken));
    let output = desk.output("review", &flags(HEAD, "comment", COMMENTS));
    assert_eq!(output["path"], "/gh/octo/widgets/reviews/80");
}

#[test]
fn covers_names_the_boundary_on_reviews_for_the_mod_and_none_where_it_names_only_comments() {
    let desk = plain();
    desk.refuse(&["*"], "github.review");
    let covered = |action: &str| {
        let flags = ["--action", action];
        let (ran, document) = desk.call_at(None, true, "covers", &flags, &[]);
        assert_eq!(ran.code, 0, "{document}");
        document["data"]["output"]["covered"].clone()
    };
    assert_eq!(
        covered("review"),
        json!([{"to": "github:octo/widgets", "boundaries": ["/boundaries/octo"]}])
    );
    assert_eq!(covered("comment"), json!([]));
}
