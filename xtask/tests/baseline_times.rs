//! The slow lane's `mutants-baseline` job runs the whole workspace's tests
//! once under nextest's `mutants` settings, before the mutants jobs start.
//! `bin/baseline-times run` runs those tests, and reads nextest's output:
//! `check` lists the tests over a time and fails when one is over a longer
//! one, and `timeout` prints each mutant's time limit. These tests drive it
//! with fixture logs and a stand-in cargo, and check that slow.yml's mutants
//! jobs wait for that job and use its limit in place of a baseline of their
//! own.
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
fn job_lines(name: &str) -> Vec<String> {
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
    let crate_job = job_lines("mutants-crate");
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
    let baseline = job_lines("mutants-baseline").join("\n");
    for needed in ["NEXTEST_PROFILE: mutants", "bin/baseline-times run"] {
        assert!(baseline.contains(needed), "{needed}: {baseline}");
    }
    assert!(
        job_lines("report")
            .iter()
            .any(|line| line.contains("needs:") && line.contains("mutants-baseline")),
        "the report job does not report the baseline job"
    );
}

/// A run of `bin/baseline-times run`, as the `mutants-baseline` job's step
/// makes it, with a stand-in `cargo` first on PATH.
struct Job {
    dir: tempfile::TempDir,
    output: Output,
}

impl Job {
    /// Runs `bin/baseline-times run <mutated>` in a new directory. The
    /// workspace holds board-cli and board-ops. The stand-in `cargo` prints
    /// the workspace's packages for `cargo metadata`, and for `cargo nextest
    /// run` prints the log `logs` names for the run's first `--package` and
    /// exits 0. It writes each call's arguments to calls.txt.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test writes its stand-in cargo and fixture logs, and runs the script as slow.yml does"
    )]
    fn run(mutated: &[&str], logs: &[(&str, &[&str])]) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let cargo = bin.join("cargo");
        std::fs::write(
            &cargo,
            "#!/bin/sh\n\
             echo \"$*\" >> calls.txt\n\
             case \"$1\" in\n\
             metadata) echo '{\"packages\":[{\"name\":\"board-cli\"},{\"name\":\"board-ops\"}]}' ;;\n\
             nextest) for a in \"$@\"; do case \"$a\" in --package=*) cat \"logs/${a#--package=}.log\"; exit 0 ;; esac; done; exit 9 ;;\n\
             *) exit 9 ;;\n\
             esac\n",
        )
        .unwrap();
        std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir(dir.path().join("logs")).unwrap();
        for (package, lines) in logs {
            let mut text = lines.join("\n");
            text.push('\n');
            std::fs::write(dir.path().join(format!("logs/{package}.log")), text).unwrap();
        }
        std::fs::write(dir.path().join("summary.md"), "").unwrap();
        std::fs::write(dir.path().join("output.txt"), "").unwrap();
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let output = std::process::Command::new(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin/baseline-times"),
        )
        .arg("run")
        .args(mutated)
        .current_dir(dir.path())
        .env("PATH", path)
        .env("GITHUB_STEP_SUMMARY", dir.path().join("summary.md"))
        .env("GITHUB_OUTPUT", dir.path().join("output.txt"))
        .output()
        .unwrap();
        Self { dir, output }
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
    }
}

#[test]
fn a_slow_test_in_a_package_without_a_mutant_fails_the_baseline_job_before_any_mutant_runs() {
    let job = Job::run(
        &["board-ops"],
        &[
            (
                "board-ops",
                &[
                    QUICK,
                    "     Summary [   0.010s] 1 test run: 1 passed, 0 skipped",
                ],
            ),
            (
                "board-cli",
                &[
                    LATE,
                    "     Summary [  46.100s] 1 test run: 1 passed, 0 skipped",
                ],
            ),
        ],
    );
    let summary = job.file("summary.md");
    assert_eq!(job.output.status.code(), Some(1), "{:?}", job.output);
    assert!(
        summary.contains("- 46.0 s, PASS: `board-cli::bin/board tests::recoveries::twins`"),
        "{summary}"
    );
    assert!(job.file("calls.txt").contains("--package=board-cli"));
    assert!(
        !job.file("output.txt").contains("timeout="),
        "{:?}",
        job.output
    );
    // No mutant pass starts after a failed baseline, so the slow test can
    // never fail a mutant and count it as caught: the first pass needs the
    // baseline job, and the second pass needs the first.
    for (name, needs) in [
        ("mutants-crate", "needs: [base, mutants-baseline]"),
        ("mutants-misses", "needs: [base, mutants-crate]"),
        ("mutants-workspace", "needs: [base, mutants-misses]"),
    ] {
        assert!(
            job_lines(name).iter().any(|line| line.trim() == needs),
            "{name} does not say {needs}"
        );
    }
}

#[test]
fn the_baseline_job_runs_nextest_without_stopping_and_passes_its_timeout_to_the_parts() {
    let job = Job::run(
        &["board-ops"],
        &[
            (
                "board-ops",
                &[
                    QUICK,
                    "     Summary [  40.000s] 1 test run: 1 passed, 0 skipped",
                ],
            ),
            (
                "board-cli",
                &[
                    SLOW,
                    "     Summary [  31.600s] 1 test run: 1 passed, 0 skipped",
                ],
            ),
        ],
    );
    assert_eq!(job.output.status.code(), Some(0), "{:?}", job.output);
    let calls = job.file("calls.txt");
    let runs: Vec<&str> = calls
        .lines()
        .filter(|line| line.starts_with("nextest run"))
        .collect();
    assert_eq!(runs.len(), 2, "{calls}");
    for run in runs {
        assert!(run.contains("--no-fail-fast"), "{run}");
    }
    // The timeout comes from the mutated packages' run: five times 40 s.
    assert_eq!(job.file("output.txt"), "timeout=200\n");
    let baseline = job_lines("mutants-baseline");
    for needed in [
        "timeout: ${{ steps.list.outputs.timeout || steps.times.outputs.timeout }}",
        "- id: list",
        "- id: times",
        "echo \"timeout=180\" >> \"$GITHUB_OUTPUT\"",
        "run: bin/baseline-times run $PACKAGES",
        "PACKAGES: ${{ steps.list.outputs.packages }}",
    ] {
        assert!(
            baseline.iter().any(|line| line.trim() == needed),
            "{needed}: {baseline:#?}"
        );
    }
}

#[test]
fn a_run_without_nextests_summary_puts_the_reason_in_the_step_summary() {
    let job = Job::run(
        &["board-ops"],
        &[
            (
                "board-ops",
                &[
                    QUICK,
                    "     Summary [   0.010s] 1 test run: 1 passed, 0 skipped",
                ],
            ),
            (
                "board-cli",
                &["   Compiling board-cli v0.4.2", "error: could not compile"],
            ),
        ],
    );
    assert_eq!(job.output.status.code(), Some(1), "{:?}", job.output);
    assert!(
        job.file("summary.md")
            .contains("rest.log has no Summary line"),
        "{}",
        job.file("summary.md")
    );
    assert!(
        String::from_utf8_lossy(&job.output.stderr).contains("no Summary line"),
        "{:?}",
        job.output
    );
}

#[test]
fn the_baseline_job_sets_up_gitleaks_and_ripgrep_only_when_it_has_a_test_to_run() {
    // The job's steps, each as the lines from its `- ` to the next.
    let mut steps: Vec<String> = Vec::new();
    for line in job_lines("mutants-baseline") {
        if line.starts_with("      - ") {
            steps.push(String::new());
        }
        if let Some(step) = steps.last_mut() {
            step.push_str(&line);
            step.push('\n');
        }
    }
    let list = steps
        .iter()
        .position(|step| step.contains("id: list"))
        .unwrap();
    let mut setups = 0;
    for (index, step) in steps.iter().enumerate() {
        if [
            "setup-go",
            "actions/cache",
            "install-gitleaks",
            "install-rg",
        ]
        .iter()
        .any(|tool| step.contains(tool))
        {
            setups += 1;
            assert!(index > list, "set up before the list: {step}");
            assert!(
                step.contains("if: steps.list.outputs.packages != ''"),
                "set up on a night with nothing to test: {step}"
            );
        }
    }
    assert_eq!(setups, 4, "{steps:#?}");
}
