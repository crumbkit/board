//! `review.covered` passes when readable reports in the board or its mounts
//! cover each commit from the merge base of a base and a head to the head,
//! read with git in `--checkout`, by range, by patch id, or by a `follows`
//! chain whose last report approves the head.

use super::*;

const REPORT_SCHEMA: &str =
    include_str!("../../../../../../plugins/review/types/review/report/v1.schema.json");

/// Two commits on a branch, reviewed: the base, the head and the report.
/// The brief and the report are committed after the head, so each check
/// names the head.
fn reviewed(repo: &Repo) -> (String, String, String) {
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    repo.commit("src/a.txt", "one\n");
    let head = repo.commit("src/b.txt", "two\n");
    let brief = repo.brief("change", &format!("{base}..{head}"), &json!({}));
    let (code, output) = repo.review(&brief);
    assert_eq!(code, 0, "{output}");
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    (base, head, output["report"].as_str().unwrap().to_owned())
}

/// Commits a person's report at /reviews/<name>/report of `base..head`,
/// approving unless `fields` differ, and returns its path.
fn report(repo: &Repo, name: &str, base: &str, head: &str, fields: &Value) -> String {
    repo.commit(
        &format!("reviews/{name}/report.json"),
        &report_text(base, head, fields),
    );
    format!("/reviews/{name}/report")
}

fn report_text(base: &str, head: &str, fields: &Value) -> String {
    record(
        json!({
            "$type": "review/report/v1",
            "range": format!("{base}..{head}"),
            "patch_ids": [],
            "findings": [],
            "verdict": "approve",
            "by": {"person": "a-person"},
        }),
        fields,
    )
}

/// The fields of a `review::head::uncovered` refusal of `covered --base
/// main --head <head>`.
fn uncovered(repo: &Repo, head: &str) -> Value {
    let (code, document) = repo.covers(&["--base", "main", "--head", head]);
    assert_eq!(
        (code, &document["code"]),
        (1, &json!("review::head::uncovered")),
        "{document}"
    );
    document["fields"].clone()
}

/// The output of `covered --base main --head <head>`, which must pass.
fn covered(repo: &Repo, head: &str) -> Value {
    let (code, output) = repo.covers(&["--base", "main", "--head", head]);
    assert_eq!(code, 0, "{output}");
    output
}

/// The patch id of each commit from `base` to `head` that has one, as
/// `review.run` records them.
fn patch_ids(repo: &Repo, name: &str, base: &str, head: &str) -> Value {
    let brief = repo.brief(name, &format!("{base}..{head}"), &json!({}));
    assert_eq!(repo.review(&brief).0, 0);
    repo.get(&format!("/reviews/{name}/report"))["patch_ids"].clone()
}

fn finding(severity: &str) -> Value {
    json!({"findings": [{"severity": severity, "text": "A finding."}]})
}

#[test]
fn a_report_whose_range_ends_at_the_head_covers_it_and_a_later_head_is_refused() {
    let repo = Repo::new();
    let (base, head, path) = reviewed(&repo);
    assert_eq!(
        covered(&repo, &head),
        json!({"head": head, "merge_base": base, "commits": 2, "reports": [path]})
    );
    // With no review-only skip, the commits that record the review are
    // checked like any other.
    let tip = repo.git(&["rev-parse", "HEAD"]);
    let fields = uncovered(&repo, &tip);
    assert_eq!(
        (
            &fields["head"],
            &fields["uncovered"].as_array().unwrap().len()
        ),
        (&json!(tip), &2)
    );
    assert_eq!(fields["range"], format!("{head}..{tip}"));
}

/// Branches `name` from main, remakes the reviewed commits with
/// `src/b.txt` as `b`, copies the commits that record the review, and
/// returns the two remade commits.
fn replayed(repo: &Repo, head: &str, name: &str, b: &str) -> (String, String) {
    let records = repo.git(&["rev-list", "--reverse", &format!("{head}..change")]);
    repo.git(&["checkout", "-q", "-b", name, "main"]);
    let a = repo.commit("src/a.txt", "one\n");
    let b = repo.commit("src/b.txt", b);
    let mut pick = vec!["cherry-pick"];
    pick.extend(records.split_whitespace());
    repo.git(&pick);
    (a, b)
}

#[test]
fn a_rebased_branch_is_covered_by_patch_id_and_a_changed_one_is_not() {
    let repo = Repo::new();
    let (_, head, path) = reviewed(&repo);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("other.txt", "unrelated\n");
    let (a, edited) = replayed(&repo, &head, "edited", "two, edited\n");
    // The report lists a patch id the edited branch lacks, so it covers
    // neither commit by patch id.
    assert_eq!(uncovered(&repo, &edited)["uncovered"], json!([a, edited]));
    let (_, same) = replayed(&repo, &head, "same", "two\n");
    let output = covered(&repo, &same);
    assert_eq!(output["reports"], json!([path]));
    assert_ne!(output["head"], json!(head));
}

#[test]
fn a_rebased_commit_whose_indentation_changed_is_refused_and_an_unchanged_one_admitted() {
    let repo = Repo::new();
    let (_, head, _) = reviewed(&repo);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("other.txt", "unrelated\n");
    let (_, reindented) = replayed(&repo, &head, "reindented", "    two\n");
    uncovered(&repo, &reindented);
    let (_, same) = replayed(&repo, &head, "same", "two\n");
    covered(&repo, &same);
}

#[test]
fn a_merge_is_refused_by_patch_ids_and_admitted_by_a_range_that_contains_it() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    repo.commit("src/a.txt", "one\n");
    let head = repo.commit("src/b.txt", "two\n");
    let ids = patch_ids(&repo, "ids", &base, &head);
    repo.git(&["reset", "-q", "--hard", &head]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("other.txt", "unrelated\n");
    repo.git(&["checkout", "-q", "change"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge main", "main"]);
    let merge = repo.git(&["rev-parse", "HEAD"]);
    let branch = report(&repo, "branch", &base, &base, &json!({"patch_ids": ids}));
    assert_eq!(uncovered(&repo, &merge)["uncovered"], json!([merge]));
    let merged = report(&repo, "merged", &head, &merge, &json!({}));
    assert_eq!(covered(&repo, &merge)["reports"], json!([branch, merged]));
}

#[test]
fn an_empty_commit_is_refused_by_patch_ids_and_admitted_by_a_range_that_contains_it() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    repo.commit("src/a.txt", "one\n");
    repo.git(&["commit", "-q", "--allow-empty", "-m", "nothing"]);
    let head = repo.commit("src/b.txt", "two\n");
    let ids = patch_ids(&repo, "change", &base, &head);
    assert_eq!(ids.as_array().unwrap().len(), 2);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("other.txt", "unrelated\n");
    repo.git(&["checkout", "-q", "change"]);
    repo.git(&["rebase", "-q", "--empty=keep", "main"]);
    let rebased = repo.git(&["rev-list", "-n1", "--grep=change src/b.txt", "HEAD"]);
    let empty = repo.git(&["rev-list", "-n1", "--grep=nothing", "HEAD"]);
    assert_eq!(uncovered(&repo, &rebased)["uncovered"], json!([empty]));
    let parent = repo.git(&["rev-parse", &format!("{empty}~1")]);
    let whole = report(&repo, "empty", &parent, &empty, &json!({}));
    assert_eq!(
        covered(&repo, &rebased)["reports"],
        json!(["/reviews/change/report", whole])
    );
}

#[test]
fn reports_together_cover_a_range_none_covers_alone() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let first = repo.commit("src/a.txt", "one\n");
    let head = repo.commit("src/b.txt", "two\n");
    let tip = report(&repo, "tip", &first, &head, &json!({}));
    assert_eq!(uncovered(&repo, &head)["uncovered"], json!([first]));
    let start = report(&repo, "start", &base, &first, &json!({}));
    assert_eq!(covered(&repo, &head)["reports"], json!([start, tip]));
}

#[test]
fn a_base_sharing_no_commit_with_the_head_is_refused_and_a_related_one_admitted() {
    let repo = Repo::new();
    let (_, head, _) = reviewed(&repo);
    let empty_tree = repo.git(&["hash-object", "-t", "tree", "/dev/null"]);
    let orphan = repo.git(&["commit-tree", &empty_tree, "-m", "orphan"]);
    let (code, document) = repo.covers(&["--base", &orphan, "--head", &head]);
    assert_eq!(
        (code, &document["code"]),
        (1, &json!("review::range::unrelated"))
    );
    let message = document["message"].as_str().unwrap();
    assert!(message.contains("fetch-depth: 0"), "{message}");
    covered(&repo, &head);
}

#[test]
fn a_report_in_a_mounted_board_covers_and_without_the_mount_the_head_is_uncovered() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let head = repo.commit("src/a.txt", "one\n");
    let text = report_text(&base, &head, &json!({}));
    // The mounted board holds the report's schema, as a board that enables
    // review does, so Board reads the report there as valid.
    let (_library, mount) = library(&[
        ("reviews/shared/report.json", &text),
        (".board/types/review/report/v1.schema.json", REPORT_SCHEMA),
    ]);
    assert_eq!(uncovered(&repo, &head)["reports"], 0);
    repo.commit("shared.json", &mount.to_string());
    assert_eq!(
        repo.run(&["get", "/shared/reviews/shared/report"], &[])
            .code,
        0
    );
    assert_eq!(
        covered(&repo, &head)["reports"],
        json!(["/shared/reviews/shared/report"])
    );
}

#[test]
fn a_report_with_none_of_the_fields_for_re_checks_is_valid_and_covers_as_one_with_them_does() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let first = repo.commit("src/a.txt", "one\n");
    let head = repo.commit("src/a.txt", "one, fixed\n");
    // The report as Board wrote it before a finding had an id.
    let old = format!(
        r#"{{"$type": "review/report/v1", "brief": "/reviews/old/brief", "range": "{base}..{first}", "patch_ids": [], "findings": [{{"severity": "low", "text": "Name it.", "file": "src/a.txt", "line": 1}}], "verdict": "comment", "by": {{"program": "claude-code"}}, "cost": {{"seconds": 2.5}}}}"#
    );
    repo.brief("old", &format!("{base}..{first}"), &json!({}));
    repo.commit("reviews/old/report.json", &old);
    let fields = json!({
        "follows": "/reviews/old/report",
        "closes": [{"report": "/reviews/old/report", "finding": "f1"}],
        "findings": [{"id": "f1", "severity": "low", "text": "Another."}],
    });
    let new = report(&repo, "re-check", &first, &head, &fields);
    let malformed = json!({"findings": [{"id": "F 1", "severity": "low", "text": "x"}]});
    report(&repo, "malformed", &first, &head, &malformed);
    assert_eq!(
        repo.checked(),
        codes(&[
            ("/reviews/malformed/report", Some("board::record::invalid")),
            ("/reviews/old/brief", None),
            ("/reviews/old/report", None),
            ("/reviews/re-check/report", None),
        ])
    );
    assert_eq!(
        covered(&repo, &head)["reports"],
        json!(["/reviews/old/report", new])
    );
}

#[test]
fn a_report_written_on_disk_counts_as_board_reads_it() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let head = repo.commit("src/a.txt", "one\n");
    assert_eq!(uncovered(&repo, &head)["uncovered"], json!([head]));
    repo.write(
        "reviews/manual/report.json",
        &report_text(&base, &head, &json!({})),
    );
    assert_eq!(
        covered(&repo, &head)["reports"],
        json!(["/reviews/manual/report"])
    );
}

#[test]
fn a_head_git_cannot_resolve_is_refused_and_one_it_can_is_checked() {
    let repo = Repo::new();
    for flags in [
        ["--base", "main", "--head", "no-such-branch"],
        ["--base", "no-such-branch", "--head", "main"],
    ] {
        let (code, document) = repo.covers(&flags);
        assert_eq!(
            (code, &document["code"]),
            (1, &json!("review::range::unknown")),
            "{flags:?}"
        );
    }
    repo.git(&["checkout", "-q", "-b", "change"]);
    let head = repo.commit("src/a.txt", "one\n");
    uncovered(&repo, &head);
}

#[test]
fn a_call_without_a_base_or_a_checkout_is_refused_and_one_with_both_is_checked() {
    let repo = Repo::new();
    let (_, head, _) = reviewed(&repo);
    let (code, document) = repo.covers(&["--head", &head]);
    assert_eq!(
        (code, &document["code"]),
        (1, &json!("board::plugin::bad_input"))
    );
    let (code, document) = repo.call("covered", &["--base", "main", "--head", &head]);
    assert_eq!(
        (code, &document["code"]),
        (1, &json!("board::plugin::bad_input"))
    );
    covered(&repo, &head);
}

#[test]
fn a_report_of_only_the_tip_is_refused_and_one_of_every_commit_since_the_base_admitted() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let first = repo.commit("src/a.txt", "one\n");
    let head = repo.commit("src/b.txt", "two\n");
    report(&repo, "tip", &first, &head, &json!({}));
    assert_eq!(uncovered(&repo, &head)["merge_base"], json!(base));
    let whole = report(&repo, "whole", &base, &head, &json!({}));
    let reports = covered(&repo, &head)["reports"].clone();
    assert_eq!(reports.as_array().unwrap().last(), Some(&json!(whole)));
}

#[test]
fn a_lone_report_asking_for_changes_is_refused_and_one_approving_admitted() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let head = repo.commit("src/a.txt", "one\n");
    report(&repo, "first", &base, &head, &json!({"verdict": "changes"}));
    let (code, document) = repo.covers(&["--base", "main", "--head", &head]);
    assert_eq!(code, 1, "{document}");
    let message = document["message"].as_str().unwrap();
    assert!(
        message.contains("of 1 reports, 1 ask for changes and 0 have a high finding"),
        "{message}"
    );
    let second = report(&repo, "second", &base, &head, &json!({}));
    assert_eq!(covered(&repo, &head)["reports"], json!([second]));
}

#[test]
fn a_lone_report_with_a_high_finding_is_refused_and_one_with_a_low_finding_admitted() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let head = repo.commit("src/a.txt", "one\n");
    report(&repo, "one", &base, &head, &finding("high"));
    let (code, document) = repo.covers(&["--base", "main", "--head", &head]);
    assert_eq!(code, 1, "{document}");
    let message = document["message"].as_str().unwrap();
    assert!(
        message.contains("of 1 reports, 0 ask for changes and 1 have a high finding"),
        "{message}"
    );
    let path = report(&repo, "one", &base, &head, &finding("low"));
    assert_eq!(covered(&repo, &head)["reports"], json!([path]));
}

#[test]
fn a_chain_whose_last_report_approves_the_head_covers_the_report_asking_for_changes() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let first = repo.commit("src/a.txt", "one\n");
    let head = repo.commit("src/a.txt", "one, fixed\n");
    let asked = report(
        &repo,
        "asked",
        &base,
        &first,
        &json!({"verdict": "changes"}),
    );
    report(&repo, "fix", &first, &head, &json!({"verdict": "comment"}));
    // The fix's report comments, so it ends no approving chain, and the
    // report asking for changes covers nothing alone.
    assert_eq!(uncovered(&repo, &head)["uncovered"], json!([first]));
    let fix = report(&repo, "fix", &first, &head, &json!({"follows": asked}));
    assert_eq!(covered(&repo, &head)["reports"], json!([asked, fix]));
}

/// Two commits on a branch, `first` then `head`, after `base`.
fn fixed(repo: &Repo) -> (String, String, String) {
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    let first = repo.commit("src/a.txt", "one\n");
    let head = repo.commit("src/a.txt", "one, fixed\n");
    (base, first, head)
}

/// Mounts at /shared a board holding each of `reports`, by its path under
/// /reviews, with the report schema.
fn mount_reports(repo: &Repo, reports: &[(&str, String)]) -> Scenario {
    let mut files: Vec<(String, String)> = (reports.iter())
        .map(|(name, text)| (format!("reviews/{name}/report.json"), text.clone()))
        .collect();
    files.push((
        ".board/types/review/report/v1.schema.json".to_owned(),
        REPORT_SCHEMA.to_owned(),
    ));
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let (library, mount) = library(&files);
    repo.commit("shared.json", &mount.to_string());
    library
}

#[test]
fn a_chain_in_a_mounted_board_covers_every_commit_in_it_and_a_comment_ending_it_does_not() {
    let repo = Repo::new();
    let (base, first, head) = fixed(&repo);
    let asked = report_text(&base, &first, &json!({"verdict": "changes"}));
    let commenting = report_text(
        &first,
        &head,
        &json!({"verdict": "comment", "follows": "/reviews/asked/report"}),
    );
    let mounted = mount_reports(&repo, &[("asked", asked.clone()), ("fix", commenting)]);
    assert_eq!(uncovered(&repo, &head)["uncovered"], json!([first]));
    drop(mounted);
    let approving = report_text(&first, &head, &json!({"follows": "/reviews/asked/report"}));
    let _mounted = mount_reports(&repo, &[("asked", asked), ("fix", approving)]);
    assert_eq!(
        covered(&repo, &head)["reports"],
        json!(["/shared/reviews/asked/report", "/shared/reviews/fix/report"])
    );
}

#[test]
fn a_mounted_reports_follows_never_reaches_the_boards_own_report_at_that_path_and_its_own_does() {
    let repo = Repo::new();
    let (base, first, head) = fixed(&repo);
    // The board's own tree holds a report asking for changes at the path a
    // mounted report's `follows` names inside its own board.
    let own = report(
        &repo,
        "asked",
        &base,
        &first,
        &json!({"verdict": "changes"}),
    );
    let approving = report_text(&first, &head, &json!({"follows": "/reviews/asked/report"}));
    let _mounted = mount_reports(&repo, &[("fix", approving.clone())]);
    assert_eq!(uncovered(&repo, &head)["uncovered"], json!([first]));
    // The same chain in the board's own tree covers both commits.
    let fix = report(&repo, "fix", &first, &head, &json!({"follows": own}));
    assert_eq!(
        covered(&repo, &head)["reports"],
        json!([own, fix, "/shared/reviews/fix/report"])
    );
}

#[test]
fn a_branch_that_drops_a_reviewed_commit_is_refused_and_one_that_keeps_both_admitted() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    repo.commit("src/a.txt", "one\nextra\n");
    let undone = repo.commit("src/a.txt", "one\n");
    let ids = patch_ids(&repo, "ids", &base, &undone);
    repo.git(&["reset", "-q", "--hard", &undone]);
    let path = report(&repo, "both", &base, &base, &json!({"patch_ids": ids}));
    let record = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("other.txt", "unrelated\n");
    repo.git(&["checkout", "-q", "-b", "dropped"]);
    let kept = repo.commit("src/a.txt", "one\nextra\n");
    repo.git(&["cherry-pick", &record]);
    assert_eq!(uncovered(&repo, &kept)["uncovered"], json!([kept]));
    repo.git(&["checkout", "-q", "-b", "both", "main"]);
    repo.commit("src/a.txt", "one\nextra\n");
    let both = repo.commit("src/a.txt", "one\n");
    repo.git(&["cherry-pick", &record]);
    assert_eq!(covered(&repo, &both)["reports"], json!([path]));
}

#[test]
fn a_commit_whose_patch_is_larger_than_board_keeps_of_a_program_is_covered_by_its_range() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    // More than the 16 MiB of stdout Board keeps of a program.
    let large = "a line of a large generated file\n".repeat(600_000);
    let head = repo.commit("src/large.txt", &large);
    uncovered(&repo, &head);
    let path = report(&repo, "large", &base, &head, &json!({}));
    let output = covered(&repo, &head);
    assert_eq!(
        (&output["commits"], &output["reports"]),
        (&json!(1), &json!([path]))
    );
}

#[test]
fn git_printing_a_hint_on_stderr_does_not_stop_a_range_being_covered() {
    let repo = Repo::new();
    let (_, head, _) = reviewed(&repo);
    // git prints hints like this one for a repository with a grafts file,
    // and exits 0.
    let git = stand_in_git(r#"echo "hint: support for grafts is deprecated" >&2"#);
    repo.bin.write("git", Item::Executable(&git));
    assert_eq!(covered(&repo, &head)["commits"], json!(2));
}

#[test]
fn git_diff_tree_failing_inside_the_patch_id_pipeline_is_refused_and_named() {
    let repo = Repo::new();
    let (_, head, _) = reviewed(&repo);
    let git = stand_in_git(
        r#"case " $* " in *" diff-tree --stdin "*) echo "fatal: bad object" >&2; exit 128;; esac"#,
    );
    repo.bin.write("git", Item::Executable(&git));
    let (code, refused) = repo.covers(&["--base", "main", "--head", &head]);
    assert_eq!(
        (code, &refused["code"]),
        (1, &json!("review::git::failed")),
        "{refused}"
    );
    let message = refused["message"].as_str().unwrap();
    assert!(
        message.starts_with("`git diff-tree` failed in "),
        "{message}"
    );
    assert!(message.contains(": fatal: bad object; "), "{message}");
    repo.bin.write("git", Item::Deleted);
    covered(&repo, &head);
}
