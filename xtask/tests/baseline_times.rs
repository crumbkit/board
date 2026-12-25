//! The slow lane's `mutants-baseline` job runs the mutated packages' tests
//! once under nextest's `mutants` settings, before the mutants jobs start.
//! `bin/baseline-times` reads nextest's output from that run: `check` lists
//! the tests over a time and fails when one is over a longer one, and
//! `timeout` prints each mutant's time limit. These tests drive it with
//! fixture logs, and check that slow.yml's mutants jobs wait for that job and
//! use its limit in place of a baseline of their own.
#![expect(
    clippy::unwrap_used,
    reason = "a test support function panics on a broken fixture, as a test does"
)]

use std::path::PathBuf;
use std::process::Output;

/// A test that nextest stopped at the `mutants` settings' limit.
const STOPPED: &str = "     TIMEOUT [  60.003s] board-cli::bin/board tests::recoveries::a_walk";
/// A test that passed, but over the time at which the job fails.
const LATE: &str = "        PASS [  46.000s] board-cli::bin/board tests::recoveries::twins";
/// A test over the time at which the job lists it, and under the one at
/// which it fails.
const SLOW: &str = "        PASS [  31.500s] board-ops put::tests::a_held_lock";
/// A quick test.
const QUICK: &str = "        PASS [   0.004s] board-ops put::tests::a_quick_put";

/// Writes `text` as a log into a new directory.
#[expect(
    clippy::disallowed_methods,
    reason = "the one test-support function that writes this file's fixtures"
)]
fn log(lines: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut text = lines.join("\n");
    text.push('\n');
    std::fs::write(dir.path().join("nextest.log"), text).unwrap();
    dir
}

/// Runs `bin/baseline-times <args> <the log in dir>`, as slow.yml does.
#[expect(
    clippy::disallowed_methods,
    reason = "the test runs the script as slow.yml does, as a child process"
)]
fn run(args: &[&str], dir: &tempfile::TempDir) -> Output {
    std::process::Command::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin/baseline-times"),
    )
    .args(args)
    .arg(dir.path().join("nextest.log"))
    .output()
    .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn check_lists_a_stopped_test_and_one_over_45_s_and_fails() {
    let dir = log(&[
        "   Compiling board-cli v0.4.2",
        QUICK,
        "        SLOW [> 30.000s] board-cli::bin/board tests::recoveries::twins",
        LATE,
        STOPPED,
        "     Summary [ 120.000s] 3 tests run: 2 passed, 1 timed out, 0 skipped",
        // nextest names each failed test again after its summary.
        STOPPED,
    ]);
    let output = run(&["check", "45", "30"], &dir);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        text.contains("- 60.0 s, TIMEOUT: `board-cli::bin/board tests::recoveries::a_walk`\n- 46.0 s, PASS: `board-cli::bin/board tests::recoveries::twins`\n"),
        "{text}"
    );
    assert!(text.contains("2 tests took over 45 s"), "{text}");
    assert!(!text.contains("a_quick_put"), "{text}");
}

#[test]
fn check_lists_a_test_over_30_s_and_passes_while_none_is_over_45_s() {
    let dir = log(&[
        QUICK,
        SLOW,
        "     Summary [  31.600s] 2 tests run: 2 passed, 0 skipped",
    ]);
    let output = run(&["check", "45", "30"], &dir);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        text.contains("- 31.5 s, PASS: `board-ops put::tests::a_held_lock`\n"),
        "{text}"
    );
    assert!(!text.contains("a_quick_put"), "{text}");
}

#[test]
fn check_passes_a_clean_log_and_says_no_test_was_over_30_s() {
    let dir = log(&[
        QUICK,
        "     Summary [   0.010s] 1 test run: 1 passed, 0 skipped",
    ]);
    let output = run(&["check", "45", "30"], &dir);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        stdout(&output).contains("No test took over 30 s."),
        "{output:?}"
    );
}

#[test]
fn check_reads_lines_in_colour_and_lines_with_a_test_counter() {
    let dir = log(&[
        "\u{1b}[32;1m        PASS\u{1b}[0m [  46.000s] \u{1b}[35;1mboard-cli::bin/board\u{1b}[0m \u{1b}[36mtests::a\u{1b}[0m",
        "     TIMEOUT [  60.001s] (  2/9) board-cli::bin/board tests::b",
        "     Summary [ 106.000s] 2 tests run: 1 passed, 1 timed out, 0 skipped",
    ]);
    let output = run(&["check", "45", "30"], &dir);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        text.contains("- 60.0 s, TIMEOUT: `board-cli::bin/board tests::b`\n- 46.0 s, PASS: `board-cli::bin/board tests::a`\n"),
        "{text}"
    );
}

#[test]
fn check_refuses_a_log_without_nextests_summary() {
    let dir = log(&["   Compiling board-cli v0.4.2", "error: could not compile"]);
    let output = run(&["check", "45", "30"], &dir);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no Summary line"),
        "{output:?}"
    );
}

#[test]
fn timeout_is_five_times_the_test_time_rounded_up_and_at_least_180_s() {
    for (summary, limit) in [
        (
            "     Summary [ 101.200s] 9 tests run: 9 passed, 0 skipped",
            "510\n",
        ),
        (
            "     Summary [  20.000s] 9 tests run: 9 passed, 0 skipped",
            "180\n",
        ),
    ] {
        let dir = log(&[QUICK, summary]);
        let output = run(&["timeout"], &dir);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(stdout(&output), limit, "{summary}");
    }
}

/// The lines of the job `name` in slow.yml, comment lines left out.
fn job(name: &str) -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/slow.yml");
    let workflow = std::fs::read_to_string(path).unwrap();
    let mut lines = workflow
        .lines()
        .skip_while(|line| *line != format!("  {name}:"));
    assert!(lines.next().is_some(), "slow.yml has no job {name}");
    // The job ends at the next line indented by exactly two spaces.
    lines
        .take_while(|line| line.starts_with("   ") || line.trim().is_empty())
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(str::to_owned)
        .collect()
}

#[test]
fn mutants_crate_waits_for_the_baseline_job_and_skips_its_own_baseline() {
    let crate_job = job("mutants-crate");
    assert!(
        crate_job
            .iter()
            .any(|line| line.trim() == "needs: [base, mutants-baseline]"),
        "{crate_job:#?}"
    );
    let run = crate_job
        .iter()
        .find(|line| line.contains("cargo mutants --in-diff"))
        .unwrap();
    assert!(run.contains("--baseline=skip"), "{run}");
    assert!(run.contains("--timeout \"$TIMEOUT\""), "{run}");
    assert!(
        crate_job
            .iter()
            .any(|line| line.trim() == "TIMEOUT: ${{ needs.mutants-baseline.outputs.timeout }}"),
        "{crate_job:#?}"
    );
    let baseline = job("mutants-baseline").join("\n");
    for needed in [
        "NEXTEST_PROFILE: mutants",
        "bin/baseline-times check 45 30",
        "bin/baseline-times timeout",
    ] {
        assert!(baseline.contains(needed), "{needed}: {baseline}");
    }
    assert!(
        job("report")
            .iter()
            .any(|line| line.contains("needs:") && line.contains("mutants-baseline")),
        "the report job does not report the baseline job"
    );
}
