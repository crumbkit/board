//! `review.run` reviews a brief's range, read with git in `--checkout`, with
//! the stand-in agent and records a report beside the brief. The tests of
//! the agent's deadline, its signals and its escaped children are
//! board-plugin's child tests and board-ops's agent tests, which start every
//! program a plugin runs.

use std::path::PathBuf;

use super::*;

/// The patch id the plan defines: `git diff-tree -p --no-renames
/// --no-ext-diff --no-textconv --full-index <commit> | git patch-id
/// --verbatim`, or none for a commit with no diff.
#[expect(
    clippy::disallowed_methods,
    reason = "the expected patch id comes from git's own pipeline, as a person runs it"
)]
fn plan_patch_id(root: &Path, commit: &str) -> Option<String> {
    let command = format!(
        "git diff-tree -p --no-renames --no-ext-diff --no-textconv --full-index {commit} | git patch-id --verbatim"
    );
    let ran = std::process::Command::new("sh")
        .args(["-c", &command])
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    text(&ran.stdout)
        .split_whitespace()
        .next()
        .map(str::to_owned)
}

const FINDING: &str =
    r#"{"severity": "high", "file": "src/sync.rs", "line": 3, "text": "The retry never stops."}"#;

/// `finding` with `value` at `name`.
fn with(finding: &Value, name: &str, value: impl Into<Value>) -> Value {
    let mut finding = finding.clone();
    finding[name] = value.into();
    finding
}

/// Two commits on top of the fixture's: the base and head of the range
/// under review.
fn changed(repo: &Repo) -> (String, String) {
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.commit("src/sync.rs", "fn sync() {}\n");
    let head = repo.commit("src/sync.rs", "fn sync() {\n    loop {}\n}\n");
    (base, head)
}

/// A brief at /reviews/fix-sync/brief of the range `changed` makes.
fn fix_sync(repo: &Repo) -> String {
    let (base, head) = changed(repo);
    repo.brief("fix-sync", &format!("{base}..{head}"), &json!({}))
}

/// The code of a refused run of `brief`, after checking it wrote no report.
fn failed(repo: &Repo, brief: &str, extra: &[(&str, &str)]) -> Value {
    let (code, document) = repo.review_with(brief, extra);
    assert_eq!(code, 1, "{document}");
    let report = format!(
        "{}report.json",
        brief.trim_end_matches("brief").trim_start_matches('/')
    );
    assert!(!repo.root().join(report).exists());
    document
}

#[test]
fn a_run_writes_the_report_beside_the_brief() {
    let repo = Repo::new();
    let (base, head) = changed(&repo);
    let brief = repo.brief("fix-sync", &format!("{base}..{head}"), &json!({}));
    let low = json!({"severity": "low", "text": "Name the loop."});
    let finding: Value = serde_json::from_str(FINDING).unwrap();
    repo.answers(&answer("changes", &json!([finding, low])), 0);
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    assert_eq!(
        output,
        json!({"report": "/reviews/fix-sync/report", "range": format!("{base}..{head}"), "verdict": "changes", "findings": 2, "closed": 0, "repeated": 0, "dropped": []})
    );
    let report = repo.get("/reviews/fix-sync/report");
    let commits = repo.git(&["rev-list", "--reverse", &format!("{base}..{head}")]);
    let expected: Vec<String> = (commits.split_whitespace())
        .filter_map(|commit| plan_patch_id(repo.root(), commit))
        .collect();
    assert_eq!(report["patch_ids"], json!(expected));
    assert_eq!(report["brief"], brief);
    assert_eq!(
        report["findings"],
        json!([with(&finding, "id", "f1"), with(&low, "id", "f2")])
    );
    assert_eq!(report.get("closes"), None);
    // Plain text names no reviewer and no cost; only Claude Code's envelope
    // does.
    assert_eq!(report["verdict"], "changes");
    assert_eq!((report.get("by"), report.get("cost")), (None, None));
    let mut written: Vec<String> = std::fs::read_dir(repo.root().join("reviews/fix-sync"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    written.sort();
    assert_eq!(written, ["brief.json", "report.json"]);
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert_eq!(repo.run(&["check"], &[]).code, 0);
}

#[test]
fn patch_ids_are_the_ones_the_plans_per_commit_command_gives() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.commit("src/a.txt", "one\n  indented\n");
    repo.commit("src/a.txt", "one\n\tindented\n");
    repo.commit("src/b.bin", "\0binary\0");
    repo.git(&["mv", "src/a.txt", "src/moved.txt"]);
    repo.git(&["commit", "-qm", "move"]);
    repo.git(&["rm", "-q", "src/b.bin"]);
    repo.git(&["commit", "-qm", "delete"]);
    repo.git(&["commit", "-q", "--allow-empty", "-m", "nothing"]);
    let head = repo.git(&["rev-parse", "HEAD"]);
    let commits = repo.git(&["rev-list", "--reverse", &format!("{base}..{head}")]);
    let expected: Vec<String> = (commits.split_whitespace())
        .filter_map(|commit| plan_patch_id(repo.root(), commit))
        .collect();
    assert_eq!(expected.len(), commits.split_whitespace().count() - 1);
    let brief = repo.brief("ids", &format!("{base}..{head}"), &json!({}));
    assert_eq!(repo.review(&brief).0, 0);
    assert_eq!(
        repo.get("/reviews/ids/report")["patch_ids"],
        json!(expected)
    );
}

#[test]
fn two_binary_changes_to_one_path_get_different_patch_ids_and_one_change_on_two_bases_gets_one() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    let ids = |name: &str, from: &str, to: &str| {
        let brief = repo.brief(name, &format!("{from}..{to}"), &json!({}));
        assert_eq!(repo.review(&brief).0, 0);
        repo.get(&format!("/reviews/{name}/report"))["patch_ids"].clone()
    };
    let first = repo.commit("src/image.bin", "\0one\0");
    let first_ids = ids("first", &base, &first);
    repo.git(&["reset", "-q", "--hard", &base]);
    let second = repo.commit("src/image.bin", "\0two\0");
    let second_ids = ids("second", &base, &second);
    repo.git(&["reset", "-q", "--hard", &base]);
    let other = repo.commit("src/other.txt", "other\n");
    let rebased = repo.commit("src/image.bin", "\0one\0");
    let rebased_ids = ids("rebased", &other, &rebased);
    assert_ne!(first_ids, second_ids);
    assert_eq!(first_ids, rebased_ids);
}

#[test]
fn the_agent_reads_the_focus_questions_and_diff_and_a_briefs_follows_passes_to_the_report() {
    let repo = Repo::new();
    let (base, head) = changed(&repo);
    let range = format!("{base}..{head}");
    let (_, first) = repo.review(&repo.brief("one", &range, &json!({})));
    let fields = json!({"questions": ["Does it stop?"], "follows": first["report"]});
    let brief = repo.brief("two", &range, &fields);
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    let prompt = repo.prompt();
    for expected in [
        "Focus: Check the sync change.",
        "- Does it stop?",
        "+    loop {}",
    ] {
        assert!(prompt.contains(expected), "{expected}: {prompt}");
    }
    assert_eq!(repo.get("/reviews/two/report")["follows"], first["report"]);
}

/// Commits a person's report at /reviews/one/report with two findings, the
/// first with no id, as every report had before findings took one, and a
/// brief that follows it. Returns the brief.
fn rechecked(repo: &Repo) -> String {
    let (base, head) = changed(repo);
    let range = format!("{base}..{head}");
    let first = json!({
        "$type": "review/report/v1",
        "range": range,
        "patch_ids": [],
        "findings": [
            {"severity": "high", "file": "src/sync.rs", "line": 3, "text": "The retry\nnever stops."},
            {"id": "no-test", "severity": "low", "text": "No test."},
        ],
        "verdict": "changes",
    });
    repo.commit("reviews/one/report.json", &first.to_string());
    repo.brief("two", &range, &json!({"follows": "/reviews/one/report"}))
}

fn earlier(finding: &str) -> Value {
    json!({"report": "/reviews/one/report", "finding": finding})
}

#[test]
fn the_prompt_of_a_brief_that_follows_a_report_holds_its_findings_with_their_ids() {
    let repo = Repo::new();
    let brief = rechecked(&repo);
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    let prompt = repo.prompt();
    for expected in [
        "## Earlier findings\n",
        "/reviews/one/report",
        r#"- {"id":"f1","severity":"high","file":"src/sync.rs","line":3,"text":"The retry\nnever stops."}"#,
        r#"- {"id":"no-test","severity":"low","text":"No test."}"#,
        r#""closes""#,
        r#""repeats""#,
    ] {
        assert!(prompt.contains(expected), "{expected}: {prompt}");
    }
}

#[test]
fn the_prompt_of_a_brief_that_follows_nothing_is_the_one_before_closures() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    assert_eq!(repo.review(&brief).0, 0);
    let expected = r#"You review a change to a git repository. You have not seen it before.
Read the brief, then the diff. You have no tools and no copy of the repository, so the diff is all you have.

Answer with your review, and end your answer with one JSON object and nothing after it:
{"verdict": "approve" | "changes" | "comment",
 "findings": [{"severity": "high" | "medium" | "low", "file": "<path>", "line": <number>, "text": "<what is wrong>"}]}
Leave out "file" and "line" for a finding about the whole diff. Use "changes" when any finding must be fixed.

## Brief /reviews/fix-sync/brief

Focus: Check the sync change.

Range: "#;
    let prompt = repo.prompt();
    assert!(prompt.starts_with(expected), "{prompt}");
}

#[test]
fn a_run_records_the_agents_closures_and_repeats_as_references() {
    let repo = Repo::new();
    let brief = rechecked(&repo);
    let object = json!({
        "verdict": "changes",
        "closes": ["no-test", "no-test"],
        "findings": [
            {"severity": "high", "text": "It still never stops.", "repeats": "f1"},
            {"severity": "low", "text": "Name the loop.", "repeats": null},
        ],
    });
    repo.answers(&object.to_string(), 0);
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    assert_eq!(
        (&output["closed"], &output["repeated"], &output["dropped"]),
        (&json!(1), &json!(1), &json!([]))
    );
    let report = repo.get("/reviews/two/report");
    assert_eq!(report["closes"], json!([earlier("no-test")]));
    assert_eq!(
        report["findings"],
        json!([
            {"id": "f1", "severity": "high", "text": "It still never stops.", "repeats": earlier("f1")},
            {"id": "f2", "severity": "low", "text": "Name the loop."},
        ])
    );
    assert_eq!(repo.checked()["/reviews/two/report"], None);
}

#[test]
fn an_id_that_names_no_earlier_finding_is_dropped_with_a_warning_and_the_report_is_written() {
    let repo = Repo::new();
    let brief = rechecked(&repo);
    // `f1` is both closed and repeated, so it is not fixed.
    let object = json!({
        "verdict": "changes",
        "closes": ["f1", "f9", 7],
        "findings": [
            {"severity": "high", "text": "It still never stops.", "repeats": "f1"},
            {"severity": "low", "text": "Name the loop.", "repeats": "f8"},
        ],
    });
    repo.answers(&object.to_string(), 0);
    let checkout = repo.checkout();
    let arguments = [
        "--json",
        "call",
        "review.run",
        "--brief",
        &brief,
        "--checkout",
        &checkout,
    ];
    let ran = repo.run(&arguments, &[]);
    let document = json(&ran);
    assert_eq!(ran.code, 0, "{document}");
    let output = &document["data"]["output"];
    assert_eq!(output["dropped"], json!(["f8", "f1", "f9", "7"]));
    assert_eq!(
        (&output["closed"], &output["repeated"]),
        (&json!(0), &json!(1))
    );
    let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(shown.contains("dropped f8, f1, f9, 7"), "{shown}");
    let report = repo.get("/reviews/two/report");
    assert_eq!(report.get("closes"), None);
    assert_eq!(report["findings"][0]["repeats"], earlier("f1"));
    assert_eq!(report["findings"][1].get("repeats"), None);
}

#[test]
fn earlier_findings_whose_names_clash_all_reach_the_agent_under_different_names_with_a_warning() {
    let repo = Repo::new();
    let brief = rechecked(&repo);
    let mut first = repo.get("/reviews/one/report");
    first["findings"] = clashing();
    repo.commit("reviews/one/report.json", &first.to_string());
    let object = json!({"verdict": "comment", "findings": [], "closes": ["f2-3", "dup"]});
    repo.answers(&object.to_string(), 0);
    let checkout = repo.checkout();
    let arguments = [
        "--json",
        "call",
        "review.run",
        "--brief",
        &brief,
        "--checkout",
        &checkout,
    ];
    let ran = repo.run(&arguments, &[]);
    let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert_eq!(ran.code, 0, "{shown}");
    let prompt = repo.prompt();
    let listed: Vec<&str> = (prompt.lines())
        .filter(|line| line.starts_with("- {"))
        .collect();
    assert_eq!(
        listed,
        [
            r#"- {"id":"f2","severity":"high","text":"A."}"#,
            r#"- {"id":"f2-3","severity":"high","text":"B."}"#,
            r#"- {"id":"f2-2","severity":"low","text":"C."}"#,
            r#"- {"id":"dup","severity":"low","text":"D."}"#,
            r#"- {"id":"dup-2","severity":"low","text":"E."}"#,
        ]
    );
    for clash in CLASHES {
        assert!(shown.contains(clash), "{clash}: {shown}");
    }
    assert_eq!(
        repo.get("/reviews/two/report")["closes"],
        json!([earlier("f2-3"), earlier("dup")])
    );
}

#[test]
fn closures_in_an_answer_to_a_brief_that_follows_nothing_readable_are_dropped_and_it_runs() {
    let repo = Repo::new();
    let (base, head) = changed(&repo);
    let range = format!("{base}..{head}");
    let object = json!({"verdict": "approve", "findings": [], "closes": "f1"});
    repo.answers(&object.to_string(), 0);
    for (name, fields) in [
        ("none", json!({})),
        ("gone", json!({"follows": "/reviews/missing/report"})),
    ] {
        let (code, output) = repo.review(&repo.brief(name, &range, &fields));
        assert_eq!((code, &output["dropped"]), (0, &json!(["f1"])), "{output}");
        assert!(!repo.prompt().contains("Earlier findings"));
    }
}

#[test]
fn a_second_run_of_a_reviewed_brief_is_refused_and_a_brief_that_follows_it_runs() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let (_, first) = repo.review(&brief);
    let (code, document) = repo.review(&brief);
    assert_eq!(
        (code, &document["code"], &document["fields"]["report"]),
        (1, &json!("review::report::exists"), &first["report"])
    );
    let range = repo.get("/reviews/fix-sync/brief")["range"]
        .as_str()
        .unwrap()
        .to_owned();
    let follows = json!({"follows": first["report"]});
    let (code, second) = repo.review(&repo.brief("fix-sync-2", &range, &follows));
    assert_eq!(
        (code, &second["report"]),
        (0, &json!("/reviews/fix-sync-2/report")),
        "{second}"
    );
}

#[test]
fn claudes_json_envelope_gives_the_answer_seconds_and_tokens_and_names_claude_code() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let envelope = json!({
        "type": "result",
        "is_error": false,
        "duration_ms": 2500,
        "result": approving(),
        "usage": {
            "input_tokens": 10,
            "cache_creation_input_tokens": 5,
            "cache_read_input_tokens": 100,
            "output_tokens": 40,
        },
        "modelUsage": {"claude-test-model": {}},
    });
    repo.answers(&envelope.to_string(), 0);
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    let report = repo.get("/reviews/fix-sync/report");
    assert_eq!(report["by"], json!({"program": "claude-code"}));
    assert_eq!(
        report["cost"],
        json!({"seconds": 2.5, "input_tokens": 115, "output_tokens": 40})
    );
}

#[test]
fn a_range_brief_without_a_checkout_is_refused_before_the_agent_and_one_with_it_runs() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let (code, refused) = repo.call("run", &["--brief", &brief]);
    assert_eq!(
        (code, &refused["code"]),
        (1, &json!("review::checkout::missing")),
        "{refused}"
    );
    assert!(!repo.agent.workdir().join("prompt.txt").exists());
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn a_checkout_that_is_no_git_repository_or_is_missing_is_refused_as_git_failing_and_a_repository_runs()
 {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    // A temporary directory outside any repository.
    let plain = tempfile::tempdir().unwrap();
    let missing = plain.path().join("missing");
    for checkout in [plain.path(), missing.as_path()] {
        let checkout = checkout.display().to_string();
        let (code, refused) = repo.call("run", &["--brief", &brief, "--checkout", &checkout]);
        assert_eq!(
            (code, &refused["code"]),
            (1, &json!("review::git::failed")),
            "{refused}"
        );
        let message = refused["message"].as_str().unwrap();
        assert!(message.contains("--checkout"), "{message}");
    }
    assert!(!repo.agent.workdir().join("prompt.txt").exists());
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn a_range_in_a_mounted_repository_is_refused_in_the_boards_root_and_runs_in_its_checkout() {
    let repo = Repo::new();
    let (library, _) = library(&[("src/lib.rs", "fn one() {}\n")]);
    identify(library.workdir());
    let base = git(library.workdir(), &["rev-parse", "HEAD"]);
    // A rewrite of the same size within the index's second can look
    // unchanged to git, so the new text is longer.
    library.write("src/lib.rs", Item::File("fn two_more() {}\n"));
    let head = commit_all(library.workdir(), "two");
    let brief = repo.brief("library", &format!("{base}..{head}"), &json!({}));
    assert_eq!(failed(&repo, &brief, &[])["code"], "review::range::unknown");
    let checkout = library.workdir().display().to_string();
    let (code, output) = repo.call("run", &["--brief", &brief, "--checkout", &checkout]);
    assert_eq!(code, 0, "{output}");
    assert_eq!(output["range"], format!("{base}..{head}"));
    assert!(
        repo.prompt().contains("+fn two_more() {}"),
        "{}",
        repo.prompt()
    );
}

#[test]
fn a_report_another_writer_put_while_the_agent_ran_is_kept_and_an_unraced_run_writes() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let other = r#"{"$type": "review/report/v1", "range": "RANGE", "patch_ids": [], "findings": [], "verdict": "comment", "by": {"person": "a-person"}}"#;
    let range = repo.get("/reviews/fix-sync/brief")["range"].clone();
    let other = other.replace("RANGE", range.as_str().unwrap());
    let report = repo.root().join("reviews/fix-sync/report.json");
    repo.agent.write(
        "before.sh",
        Item::File(&format!("printf '%s' '{other}' > '{}'\n", report.display())),
    );
    let (code, refused) = repo.review(&brief);
    // Board refuses the put that expects no report there, and the plugin
    // passes its code on.
    assert_eq!(
        (code, &refused["code"], &refused["fields"]["code"]),
        (
            1,
            &json!("review::board::refused"),
            &json!("board::put::stale")
        ),
        "{refused}"
    );
    assert_eq!(repo.get("/reviews/fix-sync/report")["verdict"], "comment");
    repo.agent.write("before.sh", Item::Deleted);
    let raced = repo.brief("fix-sync-2", range.as_str().unwrap(), &json!({}));
    let (code, output) = repo.review(&raced);
    assert_eq!(
        (code, &output["verdict"]),
        (0, &json!("approve")),
        "{output}"
    );
}

#[test]
fn a_diff_larger_than_board_keeps_is_refused_before_the_agent_and_a_smaller_one_runs() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    // More than the 16 MiB of stdout Board keeps of a program.
    let large = "a line of a large generated file\n".repeat(600_000);
    let head = repo.commit("src/large.txt", &large);
    let brief = repo.brief("large", &format!("{base}..{head}"), &json!({}));
    let refused = failed(&repo, &brief, &[]);
    assert_eq!(refused["code"], "review::range::too_large", "{refused}");
    assert!(!repo.agent.workdir().join("prompt.txt").exists());
    let small = repo.commit("src/small.txt", "small\n");
    let fits = repo.brief("small", &format!("{head}..{small}"), &json!({}));
    assert_eq!(repo.review(&fits).0, 0);
}

#[test]
fn the_agent_sees_the_variables_the_manifest_names_and_not_others() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let extra = [("ANTHROPIC_API_KEY", "test-key"), ("OTHER_SECRET", "x")];
    let (code, output) = repo.review_with(&brief, &extra);
    assert_eq!(code, 0, "{output}");
    let seen = repo.agent_file("env.txt");
    assert!(
        seen.lines()
            .any(|line| line == "ANTHROPIC_API_KEY=test-key"),
        "{seen}"
    );
    assert!(
        !seen.lines().any(|line| line.starts_with("OTHER_SECRET=")),
        "{seen}"
    );
}

#[test]
fn git_does_not_see_the_model_credentials_that_the_agent_sees() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    // The stand-in appends its environment to `git-env.txt`.
    let git = stand_in_git(r#"env >> "$(dirname "$0")/git-env.txt""#);
    repo.bin.write("git", Item::Executable(&git));
    let extra = [
        ("ANTHROPIC_API_KEY", "test-key"),
        ("CLAUDE_CODE_OAUTH_TOKEN", "test-token"),
    ];
    let (code, output) = repo.review_with(&brief, &extra);
    assert_eq!(code, 0, "{output}");
    let agent = repo.agent_file("env.txt");
    let git = std::fs::read_to_string(repo.bin.workdir().join("git-env.txt")).unwrap();
    assert!(git.lines().any(|line| line.starts_with("PATH=")), "{git}");
    for (name, value) in extra {
        let line = format!("{name}={value}");
        assert!(agent.lines().any(|seen| seen == line), "{agent}");
        assert!(
            !git.lines()
                .any(|seen| seen.starts_with(&format!("{name}="))),
            "{git}"
        );
    }
}

#[test]
fn a_brief_that_is_not_there_is_refused_and_one_that_is_runs() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let refused = failed(&repo, "/reviews/missing/brief", &[]);
    assert_eq!(refused["code"], "review::brief::not_found");
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn a_range_git_cannot_resolve_is_refused_and_one_it_can_runs() {
    let repo = Repo::new();
    let (base, head) = changed(&repo);
    let bad = repo.brief("bad", &format!("{}..{head}", "0".repeat(40)), &json!({}));
    assert_eq!(failed(&repo, &bad, &[])["code"], "review::range::unknown");
    let good = repo.brief("good", &format!("{base}..{head}"), &json!({}));
    assert_eq!(repo.review(&good).0, 0);
}

#[test]
fn a_range_of_names_or_options_is_invalid_and_one_of_full_commit_ids_runs() {
    let repo = Repo::new();
    let (base, head) = changed(&repo);
    let written = repo.root().join("written");
    let ranges = [
        "main..HEAD".to_owned(),
        format!("{base}..--output={}", written.display()),
        format!("{}..{head}", &base[..12]),
    ];
    for range in &ranges {
        let brief = repo.brief("named", range, &json!({}));
        assert_eq!(
            failed(&repo, &brief, &[])["code"],
            "review::brief::not_found",
            "{range}"
        );
    }
    assert!(!written.exists());
    let good = repo.brief("good", &format!("{base}..{head}"), &json!({}));
    assert_eq!(repo.review(&good).0, 0);
}

#[test]
fn an_agent_that_fails_is_refused_and_one_that_succeeds_runs() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    repo.answers(&approving(), 3);
    let refused = failed(&repo, &brief, &[]);
    assert_eq!(
        (&refused["code"], &refused["fields"]["exit"]),
        (&json!("review::agent::failed"), &json!(3))
    );
    repo.answers(&approving(), 0);
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn an_agent_that_fails_with_its_error_on_stdout_carries_that_error_in_the_message() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    repo.answers(
        r#"{"type": "result", "is_error": true, "result": "Credit balance is too low"}"#,
        1,
    );
    let refused = failed(&repo, &brief, &[]);
    assert_eq!(refused["code"], "review::agent::failed");
    let message = refused["message"].as_str().unwrap();
    assert!(message.contains("Credit balance is too low"), "{message}");
}

#[test]
fn an_answer_without_a_valid_verdict_and_findings_is_refused_and_a_valid_one_runs() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    for stdout in [
        "No JSON here.".to_owned(),
        answer("maybe", &json!([])),
        answer("approve", &json!([{"severity": "urgent", "text": "x"}])),
        answer("approve", &json!([{"severity": "low", "text": ""}])),
    ] {
        repo.answers(&stdout, 0);
        assert_eq!(
            failed(&repo, &brief, &[])["code"],
            "review::agent::bad_output",
            "{stdout}"
        );
    }
    repo.answers(
        &answer("approve", &json!([{"severity": "low", "text": "x"}])),
        0,
    );
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn an_agent_that_cannot_start_is_refused_and_one_that_can_runs() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let missing = json!([repo.agent.workdir().join("no-such-agent")]).to_string();
    let refused = failed(&repo, &brief, &[("BOARD_REVIEW_AGENT", &missing)]);
    assert_eq!(refused["code"], "review::agent::not_started");
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn an_agent_variable_unset_or_not_an_array_of_strings_is_refused_and_one_that_is_runs() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let unset = failed(&repo, &brief, &[("BOARD_REVIEW_AGENT", "")]);
    assert_eq!(unset["code"], "review::agent::not_set");
    for value in ["sh agent.sh", "[]", r#"["", "agent.sh"]"#, r#""sh""#, "[1]"] {
        let refused = failed(&repo, &brief, &[("BOARD_REVIEW_AGENT", value)]);
        assert_eq!(refused["code"], "review::agent::invalid", "{value}");
    }
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn the_readmes_agent_with_an_empty_argument_runs_and_one_with_an_empty_program_is_refused() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let readme = include_str!("../../../../../../plugins/review/README.md");
    let line = (readme.lines())
        .find_map(|line| line.strip_prefix("export BOARD_REVIEW_AGENT='"))
        .expect("README.md shows BOARD_REVIEW_AGENT");
    let example: Vec<String> = serde_json::from_str(line.trim_end_matches('\'')).unwrap();
    assert_eq!(example[0], "claude");
    assert!(example[1..].contains(&String::new()));
    // A `claude` on PATH that records its argv, one argument a line, and
    // runs the stand-in agent.
    let argv = repo.agent.workdir().join("argv.txt");
    let claude = format!(
        "#!/bin/sh\nprintf \"%s\\n\" \"$@\" > \"{}\"\nexec sh \"{}\"\n",
        argv.display(),
        repo.agent_path()
    );
    repo.bin.write("claude", Item::Executable(&claude));
    let mut empty = example.clone();
    empty[0] = String::new();
    let empty = serde_json::to_string(&empty).unwrap();
    let refused = failed(&repo, &brief, &[("BOARD_REVIEW_AGENT", &empty)]);
    assert_eq!(refused["code"], "review::agent::invalid");
    let named = serde_json::to_string(&example).unwrap();
    let (code, output) = repo.review_with(&brief, &[("BOARD_REVIEW_AGENT", &named)]);
    assert_eq!(code, 0, "{output}");
    let recorded = std::fs::read_to_string(argv).unwrap();
    let recorded: Vec<&str> = recorded.split('\n').collect();
    assert_eq!(recorded[..recorded.len() - 1], example[1..]);
}

#[test]
fn an_agent_named_in_the_boards_tree_is_never_started() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    let marker = repo.root().join("started");
    let command = json!({"command": ["touch", marker]}).to_string();
    repo.commit("reviews/agent.json", &command);
    assert_eq!(
        failed(&repo, &brief, &[("BOARD_REVIEW_AGENT", "")])["code"],
        "review::agent::not_set"
    );
    assert!(!marker.exists());
    assert_eq!(repo.review(&brief).0, 0);
}

#[test]
fn a_brief_reached_through_a_mount_is_refused_and_one_in_the_boards_own_tree_runs() {
    let repo = Repo::new();
    let (base, head) = changed(&repo);
    let brief = json!({"$type": "review/brief/v1", "range": format!("{base}..{head}"), "focus": "Check it."})
        .to_string();
    let (_library, mount) = library(&[("brief.json", &brief)]);
    repo.commit("reviews/shared.json", &mount.to_string());
    assert_eq!(repo.run(&["get", "/reviews/shared/brief"], &[]).code, 0);
    assert_eq!(
        failed(&repo, "/reviews/shared/brief", &[])["code"],
        "review::brief::not_found"
    );
    repo.commit("reviews/own/brief.json", &brief);
    assert_eq!(repo.review("/reviews/own/brief").0, 0);
}

#[test]
fn a_base_that_moved_after_the_branch_point_is_replaced_by_the_merge_base() {
    let repo = Repo::new();
    let point = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let head = repo.commit("src/sync.rs", "fn sync() {}\n");
    repo.git(&["checkout", "-q", "main"]);
    let moved = repo.commit("src/later.rs", "fn later() {}\n");
    repo.git(&["checkout", "-q", "change"]);
    let brief = repo.brief("fix-sync", &format!("{moved}..{head}"), &json!({}));
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    assert_eq!(output["range"], format!("{point}..{head}"));
    let prompt = repo.prompt();
    assert!(!prompt.contains("later"), "{prompt}");
    assert!(prompt.contains("+fn sync() {}"), "{prompt}");
}

#[test]
fn the_agent_starts_in_an_empty_directory_away_from_the_boards_mcp_servers() {
    let repo = Repo::new();
    let brief = fix_sync(&repo);
    repo.write(
        ".mcp.json",
        r#"{"mcpServers": {"tasks": {"command": "tasks-server"}}}"#,
    );
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    let listed = repo.agent_file("directory.txt");
    let mut lines = listed.lines();
    let directory = PathBuf::from(lines.next().unwrap());
    assert_eq!(lines.collect::<Vec<_>>(), Vec::<&str>::new());
    let root = repo.root().canonicalize().unwrap();
    assert!(!directory.starts_with(&root), "{}", directory.display());
    assert!(!directory.exists());
}
