//! The slow lane's second mutants pass, the `mutants-workspace` job, runs
//! the whole workspace's tests for each mutant the first pass missed or
//! timed out. A run of the whole workspace with no failing test takes about
//! 800 to 900 s on the runners, so cargo-mutants' floor for each mutant must
//! leave room above that, or a mutant no test catches is reported as timed
//! out in place of missed. The `mutants-misses` job gives each shard a fixed
//! number of mutants, and a shard whose mutants all run to the floor must
//! still finish inside the job's timeout. These tests read slow.yml and check
//! both.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test support function panics on a broken workflow, as a test does"
)]

use std::path::PathBuf;

/// The seconds a run of the whole workspace's tests takes on the runners
/// when no test fails, at the top of what the slow lane measured.
const WHOLE_WORKSPACE_RUN: u64 = 900;

/// The seconds a shard spends outside its mutants: the build and
/// cargo-mutants' baseline run of the unmutated tree.
const SHARD_SETUP: u64 = 30 * 60;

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

/// The number that follows `before` on the first line of `lines` that holds
/// `before`.
fn number_after(lines: &[String], before: &str) -> u64 {
    let line = lines
        .iter()
        .find(|line| line.contains(before))
        .unwrap_or_else(|| panic!("no line holds {before:?}: {lines:#?}"));
    let (_, rest) = line.split_once(before).unwrap();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("no number after {before:?} in {line}"))
}

/// The seconds cargo-mutants gives each mutant at least in the second pass.
fn floor() -> u64 {
    number_after(&job_lines("mutants-workspace"), "--minimum-test-timeout ")
}

#[test]
fn the_second_pass_gives_each_mutant_twice_a_whole_workspace_run() {
    let floor = floor();
    assert!(
        floor >= 2 * WHOLE_WORKSPACE_RUN,
        "a floor of {floor} s stops a mutant no test catches before the whole workspace's tests finish"
    );
}

#[test]
fn a_shard_whose_mutants_all_run_to_the_floor_finishes_inside_its_timeout() {
    let misses = job_lines("mutants-misses");
    let shards = misses
        .iter()
        .find(|line| line.contains("total=$(("))
        .unwrap_or_else(|| panic!("mutants-misses sets no total: {misses:#?}"));
    let per_shard = number_after(std::slice::from_ref(shards), ") / ");
    // The line caps the count, so it writes the division twice; each copy
    // must round up by the same number of mutants.
    assert_eq!(shards.matches(" / ").count(), 2, "{shards}");
    let divisions: Vec<&str> = shards.split("(count + ").skip(1).collect();
    assert_eq!(
        divisions.len(),
        2,
        "the total does not round the count up twice: {shards}"
    );
    for division in divisions {
        assert!(
            division.starts_with(&format!("{}) / {per_shard}", per_shard - 1)),
            "the shard count does not round up by {per_shard}: {shards}"
        );
    }
    let timeout = number_after(&job_lines("mutants-workspace"), "timeout-minutes: ") * 60;
    let needed = per_shard * floor() + SHARD_SETUP;
    assert!(
        needed <= timeout,
        "{per_shard} mutants at {} s and {SHARD_SETUP} s of setup need {needed} s, over the job's {timeout} s",
        floor()
    );
}
