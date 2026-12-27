//! The slow lane keeps one open issue, "Missed mutants", whose body lists the
//! mutants the whole workspace's tests did not catch, grouped by file.
//! `bin/missed-mutants body <dir>` writes that body from the issue's body now,
//! this run's outcomes, `cargo mutants --list` at the run's commit and the
//! texts of the old "Mutants missed in <file>" issues. These tests drive it
//! with fixture files, and check that slow.yml's `missed-mutants` job reads
//! only what GitHub's Actions bot wrote, never lets a shell evaluate it, and
//! holds only the permissions it needs.
#![expect(
    clippy::unwrap_used,
    reason = "a test support function panics on a broken fixture, as a test does"
)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Output;

const RUN: &str = "https://github.com/crumbkit/board/actions/runs/7";
const SHA: &str = "1111111111111111111111111111111111111111";
const BASE: &str = "2222222222222222222222222222222222222222";

/// Writes the fixture files of one run into a new directory. Each pair is a
/// path under the directory and its text.
#[expect(
    clippy::disallowed_methods,
    reason = "the one test-support function that writes this file's fixtures"
)]
fn fixture(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin/missed-mutants")
}

/// Runs `bin/missed-mutants` with `args`, as slow.yml does.
#[expect(
    clippy::disallowed_methods,
    reason = "the test runs the script as slow.yml does, as a child process"
)]
fn run(args: &[&Path]) -> Output {
    std::process::Command::new(script())
        .args(args)
        .env("RUN", RUN)
        .env("SHA", SHA)
        .env("BASE", BASE)
        .output()
        .unwrap()
}

/// The body `bin/missed-mutants body` prints for the fixture `dir`.
fn body(dir: &tempfile::TempDir) -> String {
    let output = run(&[Path::new("body"), dir.path()]);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// The entries of `body`: each `### <file>` heading's file with each entry
/// line below it.
fn entries(body: &str) -> Vec<String> {
    let mut file = String::new();
    let mut found = Vec::new();
    for line in body.lines() {
        if let Some(heading) = line.strip_prefix("### ") {
            heading.trim_matches('`').clone_into(&mut file);
        } else if line.starts_with("- ") {
            found.push(format!("{file} {line}"));
        }
    }
    found
}

/// A body in the layout the script writes, holding `sections`: each a file
/// and its entry lines.
fn earlier(sections: &[(&str, &[&str])]) -> String {
    let mut text = format!(
        "The slow lane keeps this list.\n\nLast run: {RUN}, at commit {BASE}, mutated the changes since {BASE}.\n"
    );
    for (file, lines) in sections {
        text.push_str("\n### `");
        text.push_str(file);
        text.push_str("`\n\n");
        for line in *lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

const A: &str = "crates/a/src/lib.rs";
const B: &str = "crates/b/src/main.rs";

#[test]
fn a_new_miss_is_added_under_its_file_heading() {
    let dir = fixture(&[
        (
            "list.txt",
            &format!("{A}:3:5: replace > with >= in prune\n{B}:9:1: replace main with ()\n"),
        ),
        (
            "missed.txt",
            &format!("{A}:3:5: replace > with >= in prune\n"),
        ),
        ("timeout.txt", &format!("{B}:9:1: replace main with ()\n")),
    ]);
    let body = body(&dir);
    assert!(
        body.contains(&format!(
            "Last run: {RUN}, at commit {SHA}, mutated the changes since {BASE}."
        )),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            "### `{A}`\n\n- missed: `3:5: replace > with >= in prune`\n\n### `{B}`\n\n- timed out: `9:1: replace main with ()`\n"
        )),
        "{body}"
    );
}

#[test]
fn an_entry_this_run_did_not_test_is_kept() {
    let dir = fixture(&[
        (
            "list.txt",
            &format!("{A}:3:5: replace > with >= in prune\n{B}:9:1: replace main with ()\n"),
        ),
        (
            "body.md",
            &earlier(&[(A, &["- timed out: `3:5: replace > with >= in prune`"])]),
        ),
        ("missed.txt", &format!("{B}:9:1: replace main with ()\n")),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [
            format!("{A} - timed out: `3:5: replace > with >= in prune`"),
            format!("{B} - missed: `9:1: replace main with ()`"),
        ]
    );
    let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.starts_with(
            "This run added 1 entries, updated 0, kept 1 it did not test and removed 0."
        ),
        "{summary}"
    );
}

#[test]
fn an_entry_this_run_caught_or_found_unviable_is_removed_with_its_reason() {
    for (outcome, reason) in [("caught.txt", "caught"), ("unviable.txt", "unviable")] {
        let dir = fixture(&[
            (
                "list.txt",
                &format!("{A}:4:5: replace > with >= in prune\n{A}:8:1: replace keep with ()\n"),
            ),
            (
                "body.md",
                &earlier(&[(
                    A,
                    &[
                        "- missed: `3:5: replace > with >= in prune`",
                        "- missed: `7:1: replace keep with ()`",
                    ],
                )]),
            ),
            (outcome, &format!("{A}:4:5: replace > with >= in prune\n")),
        ]);
        assert_eq!(
            entries(&body(&dir)),
            [format!("{A} - missed: `8:1: replace keep with ()`")],
            "{outcome}"
        );
        let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
        assert!(
            summary.contains(&format!(
                "- {reason}: `{A}:3:5: replace > with >= in prune`"
            )),
            "{summary}"
        );
    }
}

#[test]
fn an_entry_whose_code_is_gone_is_removed_and_one_still_listed_is_kept() {
    let dir = fixture(&[
        ("list.txt", &format!("{A}:20:1: replace keep with ()\n")),
        (
            "body.md",
            &earlier(&[(
                A,
                &[
                    "- missed: `3:5: replace > with >= in prune`",
                    "- missed: `7:1: replace keep with ()`",
                ],
            )]),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [format!("{A} - missed: `20:1: replace keep with ()`")]
    );
    let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains(&format!("- gone: `{A}:3:5: replace > with >= in prune`")),
        "{summary}"
    );
}

#[test]
fn a_list_in_colour_matches_entries_as_the_same_list_without_colour_does() {
    // slow.yml sets CARGO_TERM_COLOR=always, and `cargo mutants --list` then
    // colours parts of each mutant's name.
    let dir = fixture(&[
        (
            "list.txt",
            &format!(
                "{A}:20:1: replace \x1b[95mkeep\x1b[0m with \x1b[1;33m()\x1b[0m\n{B}:9:1: replace \x1b[95mmain\x1b[0m with \x1b[33m()\x1b[0m\n"
            ),
        ),
        (
            "body.md",
            &earlier(&[(A, &["- missed: `7:1: replace keep with ()`"])]),
        ),
        (
            "legacy/00000101-0000.md",
            &legacy(
                B,
                &[&format!("- timed out: `{B}:9:1: replace main with ()`")],
            ),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [
            format!("{A} - missed: `20:1: replace keep with ()`"),
            format!("{B} - timed out: `9:1: replace main with ()`"),
        ]
    );
}

#[test]
fn a_time_out_that_is_now_a_miss_changes_its_kind_and_line() {
    let dir = fixture(&[
        (
            "list.txt",
            &format!("{A}:12:9: replace > with >= in prune\n"),
        ),
        (
            "body.md",
            &earlier(&[(A, &["- timed out: `3:5: replace > with >= in prune`"])]),
        ),
        (
            "missed.txt",
            &format!("{A}:12:9: replace > with >= in prune\n"),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [format!("{A} - missed: `12:9: replace > with >= in prune`")]
    );
}

#[test]
fn two_identical_mutants_in_one_file_stay_two_entries() {
    let twice = format!("{A}:10:5: replace + with - in add\n{A}:20:5: replace + with - in add\n");
    let dir = fixture(&[
        ("list.txt", &twice),
        (
            "body.md",
            &earlier(&[(
                A,
                &[
                    "- missed: `9:5: replace + with - in add`",
                    "- missed: `19:5: replace + with - in add`",
                ],
            )]),
        ),
        (
            "timeout.txt",
            &format!("{A}:20:5: replace + with - in add\n"),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [
            format!("{A} - missed: `10:5: replace + with - in add`"),
            format!("{A} - timed out: `20:5: replace + with - in add`"),
        ]
    );
    // When the code holds one of them only, the second is gone.
    let dir = fixture(&[
        ("list.txt", &format!("{A}:10:5: replace + with - in add\n")),
        (
            "body.md",
            &earlier(&[(
                A,
                &[
                    "- missed: `9:5: replace + with - in add`",
                    "- missed: `19:5: replace + with - in add`",
                ],
            )]),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [format!("{A} - missed: `10:5: replace + with - in add`")]
    );
}

/// An old issue's body in the layout slow.yml wrote until this change.
fn legacy(file: &str, lines: &[&str]) -> String {
    format!(
        "Slow lane run {RUN}, at {BASE}, mutated the changes since {BASE}. The whole workspace's tests did not catch these mutants in `{file}`:\n\n{}\n\nA missed mutant needs a test that fails when the code changes as it says. A timed-out mutant needs a test that finishes, or a note on why the mutant hangs. Close this issue when every mutant listed on it is caught.\n",
        lines.join("\n")
    )
}

#[test]
fn entries_are_read_from_an_old_issues_body_and_comments_and_the_newest_wins() {
    let dir = fixture(&[
        (
            "list.txt",
            &format!(
                "{A}:30:5: replace > with >= in prune\n{A}:40:1: replace keep with ()\n{B}:9:1: replace main with ()\n"
            ),
        ),
        (
            "legacy/00000101-0000.md",
            &legacy(
                A,
                &[
                    &format!("- missed: `{A}:3:5: replace > with >= in prune`"),
                    &format!("- timed out: `{A}:7:1: replace keep with ()`"),
                ],
            ),
        ),
        (
            "legacy/00000101-0001.md",
            &legacy(
                A,
                &[&format!("- missed: `{A}:30:5: replace > with >= in prune`")],
            ),
        ),
        (
            "legacy/00000102-0000.md",
            &legacy(B, &[&format!("- missed: `{B}:9:1: replace main with ()`")]),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [
            format!("{A} - missed: `30:5: replace > with >= in prune`"),
            format!("{A} - timed out: `40:1: replace keep with ()`"),
            format!("{B} - missed: `9:1: replace main with ()`"),
        ]
    );
}

#[test]
fn text_from_an_issue_is_kept_as_data_and_never_run() {
    let dir = fixture(&[]);
    let marker = dir.path().join("ran");
    let hostile = format!(
        "replace $(touch {m}) with `touch {m}`; touch {m} in f",
        m = marker.display()
    );
    let dir2 = fixture(&[
        ("list.txt", &format!("{A}:3:5: {hostile}\n")),
        (
            "body.md",
            &earlier(&[(A, &[&format!("- missed: `3:5: {hostile}`")])]),
        ),
    ]);
    let body = body(&dir2);
    assert!(!marker.exists(), "the script ran text from the issue");
    assert!(
        body.contains(&format!("- missed: `3:5: {hostile}`")),
        "{body}"
    );
}

#[test]
fn a_body_over_the_limit_fails_and_prints_nothing_and_one_under_it_is_printed() {
    let lines = |count: usize| -> String {
        let mut text = String::new();
        for line in 1..=count {
            writeln!(
                text,
                "{A}:{line}:1: replace a long function name number {line:05} with () in a module with a long name"
            )
            .unwrap();
        }
        text
    };
    // Each entry takes about 100 bytes, so 700 pass the 65,000-byte limit.
    let over = fixture(&[("list.txt", &lines(700)), ("missed.txt", &lines(700))]);
    let output = run(&[Path::new("body"), over.path()]);
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("over the limit of 65000"));
    let full = std::fs::read_to_string(over.path().join("full.md")).unwrap();
    assert_eq!(entries(&full).len(), 700);

    let under = fixture(&[("list.txt", &lines(500)), ("missed.txt", &lines(500))]);
    assert_eq!(entries(&body(&under)).len(), 500);
}

#[test]
fn a_run_without_the_list_of_mutants_is_refused_and_one_with_it_is_admitted() {
    let earlier = earlier(&[(A, &["- missed: `3:5: replace keep with ()`"])]);
    let without = fixture(&[("body.md", &earlier)]);
    let output = run(&[Path::new("body"), without.path()]);
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("list.txt is missing or empty"));

    let with = fixture(&[
        ("body.md", &earlier),
        ("list.txt", &format!("{A}:3:5: replace keep with ()\n")),
    ]);
    assert_eq!(entries(&body(&with)).len(), 1);
}

#[test]
fn commit_prints_the_commit_a_body_names_and_nothing_for_an_old_issue_body() {
    let dir = fixture(&[("list.txt", &format!("{A}:3:5: replace keep with ()\n"))]);
    let written = body(&dir);
    let named = fixture(&[("body.md", &written), ("old.md", &legacy(A, &[]))]);
    let output = run(&[Path::new("commit"), &named.path().join("body.md")]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{SHA}\n")
    );
    let output = run(&[Path::new("commit"), &named.path().join("old.md")]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"");
}

/// The lines of slow.yml's `missed-mutants` job, comment lines left out.
fn job() -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/slow.yml");
    job_in(&std::fs::read_to_string(path).unwrap())
}

fn job_in(workflow: &str) -> Vec<String> {
    let mut lines = workflow
        .lines()
        .skip_while(|line| *line != "  missed-mutants:");
    let mut found: Vec<String> = Vec::new();
    lines.next();
    for line in lines {
        if line.starts_with("  ") && !line.starts_with("   ") && !line.trim().is_empty() {
            break;
        }
        if !line.trim_start().starts_with('#') {
            found.push(line.to_owned());
        }
    }
    found
}

/// What breaks the lead's conditions on the job: it reads only issues and
/// comments that GitHub's Actions bot wrote, no shell evaluates their text,
/// and it holds only `contents: read` and `issues: write`.
fn job_problems(job: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    let start = job.iter().position(|line| line.trim() == "permissions:");
    let permissions: Vec<&str> = start.map_or_else(Vec::new, |start| {
        job[start + 1..]
            .iter()
            .take_while(|line| line.starts_with("      "))
            .map(|line| line.trim())
            .collect()
    });
    if permissions != ["contents: read", "issues: write"] {
        problems.push(format!("the job's permissions are {permissions:?}"));
    }
    let bot = r#"select(.user.login == "github-actions[bot]""#;
    for line in job.iter().filter(|line| line.contains("gh api")) {
        if !line.contains(bot) {
            problems.push(format!(
                "`{}` reads text the Actions bot may not have written",
                line.trim()
            ));
        }
    }
    for line in job {
        let words: Vec<&str> = line
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .collect();
        if words.iter().any(|word| ["eval", "source"].contains(word))
            || line.contains("sh -c")
            || line.contains("--body \"$")
            || line.contains("gh issue comment")
        {
            problems.push(format!(
                "`{}` may let a shell evaluate issue text or comments",
                line.trim()
            ));
        }
    }
    if !job
        .iter()
        .any(|line| line.trim() == "group: missed-mutants")
    {
        problems.push("the job has no concurrency group".to_owned());
    }
    problems
}

#[test]
fn slow_yml_reads_only_the_actions_bots_text_and_holds_only_the_permissions_it_needs() {
    assert_eq!(job_problems(&job()), Vec::<String>::new());
}

#[test]
fn a_job_that_reads_text_anyone_wrote_or_holds_more_permissions_is_refused() {
    let job = job();
    let edit = |from: &str, to: &str| -> Vec<String> {
        assert!(
            job.iter().any(|line| line.contains(from)),
            "{from} is not in the job"
        );
        job.iter().map(|line| line.replacen(from, to, 1)).collect()
    };
    for (from, to, problem) in [
        (
            r#"select(.user.login == "github-actions[bot]""#,
            "select(true",
            "the Actions bot may not have written",
        ),
        (
            "issues: write",
            "issues: write\n      pull-requests: write",
            "permissions are",
        ),
        (
            "--body-file body.md",
            "--body \"$(cat body.md)\"",
            "may let a shell evaluate",
        ),
        (
            "group: missed-mutants",
            "group: other",
            "no concurrency group",
        ),
    ] {
        let edited: Vec<String> = edit(from, to)
            .join("\n")
            .lines()
            .map(str::to_owned)
            .collect();
        let problems = job_problems(&edited);
        assert!(
            problems.iter().any(|each| each.contains(problem)),
            "{from}: {problems:?}"
        );
    }
}

/// The list at tonight's commit holds two identical mutants in `A`, at lines
/// 10 and 20.
fn two_in_a() -> String {
    format!("{A}:10:5: replace == with != in f\n{A}:20:5: replace == with != in f\n")
}

#[test]
fn an_entry_stays_when_this_run_catches_only_an_identical_mutant_elsewhere_in_its_file() {
    let dir = fixture(&[
        ("list.txt", &two_in_a()),
        (
            "body.md",
            &earlier(&[(A, &["- missed: `20:5: replace == with != in f`"])]),
        ),
        (
            "caught.txt",
            &format!("{A}:10:5: replace == with != in f\n"),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [format!("{A} - missed: `20:5: replace == with != in f`")]
    );
    let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(summary.contains("removed 0."), "{summary}");
}

#[test]
fn an_old_issue_whose_comment_lists_only_the_second_identical_mutant_keeps_both() {
    let dir = fixture(&[
        ("list.txt", &two_in_a()),
        (
            "legacy/00000101-0000.md",
            &legacy(
                A,
                &[&format!("- missed: `{A}:10:5: replace == with != in f`")],
            ),
        ),
        (
            "legacy/00000101-0001.md",
            &legacy(
                A,
                &[&format!("- timed out: `{A}:20:5: replace == with != in f`")],
            ),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [
            format!("{A} - missed: `10:5: replace == with != in f`"),
            format!("{A} - timed out: `20:5: replace == with != in f`"),
        ]
    );
}

#[test]
fn the_gone_rule_removes_only_the_identical_mutant_the_list_no_longer_has() {
    let dir = fixture(&[
        ("list.txt", &format!("{A}:20:5: replace == with != in f\n")),
        (
            "body.md",
            &earlier(&[(
                A,
                &[
                    "- missed: `10:5: replace == with != in f`",
                    "- timed out: `20:5: replace == with != in f`",
                ],
            )]),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [format!("{A} - timed out: `20:5: replace == with != in f`")]
    );
    let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains(&format!("- gone: `{A}:10:5: replace == with != in f`")),
        "{summary}"
    );
}

#[test]
fn identical_mutants_whose_lines_moved_are_kept_when_this_run_did_not_test_them() {
    let dir = fixture(&[
        (
            "list.txt",
            &format!("{A}:13:5: replace == with != in f\n{A}:23:5: replace == with != in f\n"),
        ),
        (
            "body.md",
            &earlier(&[(
                A,
                &[
                    "- missed: `10:5: replace == with != in f`",
                    "- missed: `20:5: replace == with != in f`",
                ],
            )]),
        ),
        (
            "caught.txt",
            &format!("{A}:13:5: replace == with != in f\n"),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [format!("{A} - missed: `23:5: replace == with != in f`")]
    );
}

/// Runs one night per list of lines: the list holds an identical mutant at
/// each line, the night catches the mutant at `caught`, if any, and the body
/// one night writes is the next night's. Returns the last body's entries.
fn nights(first: &[&str], lists: &[(&[u32], Option<u32>)]) -> Vec<String> {
    let mut written = earlier(&[(A, first)]);
    for (lines, caught) in lists {
        let mut list = String::new();
        for line in *lines {
            writeln!(list, "{A}:{line}:5: replace == with != in f").unwrap();
        }
        let mut caught_text = String::new();
        if let Some(line) = caught {
            writeln!(caught_text, "{A}:{line}:5: replace == with != in f").unwrap();
        }
        let caught = caught_text;
        let dir = fixture(&[
            ("list.txt", &list),
            ("caught.txt", &caught),
            ("body.md", &written),
        ]);
        written = body(&dir);
    }
    entries(&written)
}

#[test]
fn an_untested_entry_follows_its_mutant_over_nights_of_small_moves() {
    // Two copies 10 lines apart move 2 lines a night. After three nights
    // the untested entry is 6 lines from where it was written, more than
    // half the gap, and the night catches the other copy.
    assert_eq!(
        nights(
            &["- missed: `20:5: replace == with != in f`"],
            &[(&[12, 22], None), (&[14, 24], None), (&[16, 26], Some(16)),],
        ),
        [format!("{A} - missed: `26:5: replace == with != in f`")]
    );
    // Three copies; the body lists the first and the last, and the night
    // catches the middle one.
    assert_eq!(
        nights(
            &[
                "- missed: `10:5: replace == with != in f`",
                "- missed: `30:5: replace == with != in f`",
            ],
            &[
                (&[12, 22, 32], None),
                (&[14, 24, 34], None),
                (&[16, 26, 36], Some(26)),
            ],
        ),
        [
            format!("{A} - missed: `16:5: replace == with != in f`"),
            format!("{A} - missed: `36:5: replace == with != in f`"),
        ]
    );
}

#[test]
fn an_entry_in_a_file_out_of_scope_is_removed_as_out_of_scope_and_one_whose_code_is_gone_as_gone() {
    let dir = fixture(&[
        ("scope.txt", &format!("{A}\n")),
        ("list.txt", &format!("{A}:20:1: replace keep with ()\n")),
        (
            "body.md",
            &earlier(&[
                (
                    A,
                    &[
                        "- missed: `3:5: replace > with >= in prune`",
                        "- missed: `7:1: replace keep with ()`",
                    ],
                ),
                (B, &["- timed out: `9:1: replace main with ()`"]),
            ]),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [format!("{A} - missed: `20:1: replace keep with ()`")]
    );
    let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains(&format!("- gone: `{A}:3:5: replace > with >= in prune`")),
        "{summary}"
    );
    assert!(
        summary.contains(&format!(
            "\nOut of scope: 1 entry removed, in files the slow lane does not mutate.\n\n- out of scope: `{B}:9:1: replace main with ()`\n"
        )),
        "{summary}"
    );
    assert!(!summary.contains(&format!("- gone: `{B}")), "{summary}");
    assert!(
        !summary.contains(&format!("- out of scope: `{A}")),
        "{summary}"
    );
}

#[test]
fn a_scope_line_in_colour_or_with_a_carriage_return_still_names_its_file() {
    // D's code is gone, so only its scope line keeps it in scope; C is in
    // scope because the list names it, though the scope lacks it.
    const C: &str = "crates/c/src/lib.rs";
    const D: &str = "crates/d/src/lib.rs";
    let dir = fixture(&[
        (
            "scope.txt",
            &format!("\u{1b}[1;32m{A}\u{1b}[0m\r\n\u{1b}[1;32m{D}\u{1b}[0m \r\n"),
        ),
        (
            "list.txt",
            &format!("{A}:20:1: replace keep with ()\n{C}:4:1: replace run with ()\n"),
        ),
        (
            "body.md",
            &earlier(&[
                (A, &["- missed: `7:1: replace keep with ()`"]),
                (B, &["- timed out: `9:1: replace main with ()`"]),
                (C, &["- missed: `4:1: replace run with ()`"]),
                (D, &["- missed: `2:1: replace drop with ()`"]),
            ]),
        ),
    ]);
    assert_eq!(
        entries(&body(&dir)),
        [
            format!("{A} - missed: `20:1: replace keep with ()`"),
            format!("{C} - missed: `4:1: replace run with ()`"),
        ]
    );
    let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains(&format!("- out of scope: `{B}:9:1: replace main with ()`")),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("- gone: `{D}:2:1: replace drop with ()`")),
        "{summary}"
    );
}

#[test]
fn without_a_scope_an_entry_in_a_file_the_list_lacks_is_still_removed_as_gone() {
    let dir = fixture(&[
        ("list.txt", &format!("{A}:20:1: replace keep with ()\n")),
        (
            "body.md",
            &earlier(&[(B, &["- timed out: `9:1: replace main with ()`"])]),
        ),
    ]);
    assert_eq!(entries(&body(&dir)), Vec::<String>::new());
    let summary = std::fs::read_to_string(dir.path().join("summary.md")).unwrap();
    assert!(
        summary.contains(&format!("- gone: `{B}:9:1: replace main with ()`")),
        "{summary}"
    );
    assert!(!summary.contains("Out of scope"), "{summary}");
}

#[test]
fn slow_yml_gives_missed_mutants_the_files_cargo_mutants_examines_and_its_list_without_colour() {
    let job = job();
    for (command, file) in [("--list-files", "in/scope.txt"), ("--list", "in/list.txt")] {
        let line = format!(
            "cargo mutants {command} --colors never --exclude 'crates/board-scenario/**' > {file}"
        );
        assert!(
            job.iter().any(|written| written.trim() == line),
            "the missed-mutants job does not run `{line}`"
        );
    }
}

/// The globs of `.cargo/mutants.toml`'s `examine_globs`.
fn examine_globs() -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.cargo/mutants.toml");
    let config: toml::Table = std::fs::read_to_string(path).unwrap().parse().unwrap();
    config["examine_globs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|glob| glob.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn every_examine_glob_names_a_file_or_folder_that_exists() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let globs = examine_globs();
    assert_ne!(globs, Vec::<String>::new());
    for glob in globs {
        let exists = match glob.strip_suffix("/**") {
            Some(folder) => root.join(folder).is_dir(),
            None => !glob.contains('*') && root.join(&glob).is_file(),
        };
        assert!(exists, "{glob} names nothing in the tree");
    }
}
