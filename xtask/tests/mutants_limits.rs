//! The slow lane's two mutants passes, the `mutants-crate` and
//! `mutants-workspace` jobs, run cargo-mutants inside a systemd scope with a
//! memory limit and no swap, so a mutant that allocates without end fails
//! alone and leaves the runner alive. They stop Ubuntu's crash reporter
//! first, because each test that aborts on purpose otherwise starts an
//! `apport` process outside the scope, and a wave of them would use up a
//! runner's memory within minutes. `bin/mutants-memory summary` turns the
//! scope's samples into one memory line per mutant, and `bin/mutants-kills`
//! then reads each mutant's log and that line: a build the kernel killed
//! fails the shard, and a test run killed without an out-of-memory kill is a
//! timeout, not a catch. These tests read slow.yml and drive both scripts
//! with fixture files.
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test support function panics on a broken fixture, as a test does"
)]

use std::path::{Path, PathBuf};
use std::process::Output;

/// The most memory, in GiB, the scope may hold. A runner has 16 GiB, and
/// the runner's own processes need the rest.
const MOST_GIB: u64 = 14;

const PASSES: [&str; 2] = ["mutants-crate", "mutants-workspace"];

/// The lines of the job `name` in slow.yml, comment lines left out.
fn job_lines(name: &str) -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/slow.yml");
    let workflow = std::fs::read_to_string(path).unwrap();
    let mut lines = workflow
        .lines()
        .skip_while(|line| *line != format!("  {name}:"));
    assert!(lines.next().is_some(), "slow.yml has no job {name}");
    lines
        .take_while(|line| line.starts_with("   ") || line.trim().is_empty())
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// The index of the first line of `lines` that holds `text`.
fn position(lines: &[String], name: &str, text: &str) -> usize {
    lines
        .iter()
        .position(|line| line.contains(text))
        .unwrap_or_else(|| panic!("{name} has no line holding {text:?}: {lines:#?}"))
}

#[test]
fn both_passes_stop_the_crash_reporter_and_refuse_a_piped_core_pattern() {
    for name in PASSES {
        let lines = job_lines(name);
        let stop = position(&lines, name, "sudo systemctl stop apport.service");
        // A runner image may have no apport unit, and stopping a unit that
        // is not loaded fails the step.
        assert_eq!(
            lines[stop].trim(),
            "if systemctl cat apport.service > /dev/null 2>&1; then sudo systemctl stop apport.service; fi",
            "{name} stops apport.service even when the image has no such unit"
        );
        let read = position(&lines, name, "/proc/sys/kernel/core_pattern");
        let refuse = position(&lines, name, r#""|"*)"#);
        assert!(
            lines[refuse..]
                .iter()
                .take(3)
                .any(|line| line.contains("exit 1")),
            "{name} does not fail when the core pattern still starts with a pipe"
        );
        let run = position(&lines, name, "sudo systemd-run");
        assert!(
            stop < read && read < refuse && refuse < run,
            "{name}: {lines:#?}"
        );
        let core = position(&lines, name, "ulimit -c 0");
        assert!(
            core < run,
            "{name} sets the core limit after the scope starts"
        );
    }
}

#[test]
fn both_passes_run_cargo_mutants_in_a_scope_with_a_memory_limit_and_no_swap() {
    for name in PASSES {
        let lines = job_lines(name);
        let run = &lines[position(&lines, name, "sudo systemd-run")];
        assert!(run.contains("--scope"), "{run}");
        assert!(run.contains("-p MemorySwapMax=0 "), "{run}");
        // A scope's default OOMPolicy is stop, which ends cargo-mutants and
        // every later mutant at the first out-of-memory kill.
        assert!(
            run.contains("-p OOMPolicy=continue "),
            "{name}'s scope stops at the first out-of-memory kill: {run}"
        );
        let (_, rest) = run
            .split_once("-p MemoryMax=")
            .unwrap_or_else(|| panic!("{name} sets no MemoryMax: {run}"));
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        assert!(
            rest[digits.len()..].starts_with("G "),
            "{name}'s MemoryMax is not in GiB: {run}"
        );
        let gib: u64 = digits.parse().unwrap();
        assert!(
            (4..=MOST_GIB).contains(&gib),
            "{name}'s MemoryMax of {gib} GiB"
        );
        let (_, command) = run.split_once(" -- ").unwrap();
        assert!(command.contains(" cargo mutants "), "{run}");
        assert!(command.contains(" --caught --unviable"), "{run}");
    }
}

#[test]
fn both_passes_list_their_mutants_log_memory_and_check_kills_before_the_upload() {
    for name in PASSES {
        let lines = job_lines(name);
        let list = position(&lines, name, "cargo mutants --list ");
        let sample = position(&lines, name, "bin/mutants-memory sample ");
        let run = position(&lines, name, "sudo systemd-run");
        let finish = position(&lines, name, "bin/mutants-memory finish ");
        // The artifact holds mutants.out/ alone, so the memory log goes in it,
        // and a shard with no mutants may have no mutants.out/ to copy into.
        let copy = position(
            &lines,
            name,
            "mkdir -p mutants.out && cp -R memory mutants.out/",
        );
        let kills = position(
            &lines,
            name,
            "bin/mutants-kills mutants.out memory/per-mutant.txt",
        );
        let upload = position(&lines, name, "actions/upload-artifact@");
        assert!(
            list < run
                && sample < run
                && run < finish
                && finish < copy
                && copy < kills
                && kills < upload,
            "{name}: {lines:#?}"
        );
        // A failed memory summary still leaves the samples that explain it
        // in the artifact: the step copies them first and fails after.
        assert!(
            lines[finish].ends_with("|| memory=$?"),
            "{name} stops before the memory log is copied: {}",
            lines[finish]
        );
        let fails = position(&lines, name, r#"[ "$memory" = 0 ]"#);
        assert!(kills < fails && fails < upload, "{name}: {lines:#?}");
    }
}

const CAUGHT: &str = "crates/a/src/lib.rs:1:1: replace f -> bool with true";
const OTHER: &str = "crates/a/src/lib.rs:9:5: replace g -> u8 with 0";

/// The log name cargo-mutants gives the mutant at `line` of
/// crates/a/src/lib.rs.
fn log_name(line: u32) -> String {
    format!("crates__a__src__lib.rs_line_{line}_col_1.log")
}

/// A cargo-mutants log of `mutant`: its diff, then the build's output and,
/// when `test` is given, the test run's output.
fn log(mutant: &str, build: &str, test: Option<&str>) -> String {
    let mut written = format!(
        "\n*** {mutant}\n\n*** mutation diff:\n--- a/lib.rs\n+++ b/lib.rs\n-    kill(pid, SIGKILL); // signal: 9\n+    ()\n\n*** /bin/cargo nextest run --no-run --package=a\n{build}\n"
    );
    if let Some(test) = test {
        written.push_str("*** result: Success\n\n*** /bin/cargo nextest run --package=a\n");
        written.push_str(test);
        written.push_str("\n*** result: Failure(100)\n");
    } else {
        written.push_str("*** result: Failure(101)\n");
    }
    written
}

/// A nextest status line, coloured as nextest prints it.
fn status(word: &str, test: &str) -> String {
    format!("     \u{1b}[1;31m{word}\u{1b}[0m [   0.512s] (  3/557) a {test}")
}

/// A memory log line for the mutant at `line`, with the out-of-memory
/// kills of its build and its tests.
fn memory(line: u32, build: u32, test: u32) -> String {
    format!(
        "2026-12-31T14:26:38Z mutant={} build_peak_mib=3106 test_peak_mib=2452 build_oom_kill={build} test_oom_kill={test}\n",
        log_name(line)
    )
}

/// A mutants.out directory holding `caught` and `unviable` and the logs
/// `logs`, each the line of its mutant and its text, and a memory log.
fn fixture(
    caught: &[&str],
    unviable: &[&str],
    logs: &[(u32, String)],
    memory: &str,
) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("mutants.out");
    std::fs::create_dir_all(out.join("log")).unwrap();
    let lines = |mutants: &[&str]| mutants.iter().fold(String::new(), |all, m| all + m + "\n");
    std::fs::write(out.join("caught.txt"), lines(caught)).unwrap();
    std::fs::write(out.join("unviable.txt"), lines(unviable)).unwrap();
    std::fs::write(out.join("timeout.txt"), "").unwrap();
    for (line, text) in logs {
        std::fs::write(out.join("log").join(log_name(*line)), text).unwrap();
    }
    std::fs::write(out.join("log").join("baseline.log"), "\n*** baseline\n").unwrap();
    std::fs::write(dir.path().join("per-mutant.txt"), memory).unwrap();
    dir
}

/// Runs `bin/mutants-kills` on the fixture `dir`, as slow.yml does.
fn kills(dir: &Path) -> Output {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin/mutants-kills");
    std::process::Command::new(script)
        .arg(dir.join("mutants.out"))
        .arg(dir.join("per-mutant.txt"))
        .output()
        .unwrap()
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join("mutants.out").join(file)).unwrap()
}

fn printed(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

const RUSTC_KILLED: &str = "error: could not compile `a` (lib)\n\nCaused by:\n  process didn't exit successfully: `rustc --crate-name a` (signal: 9, SIGKILL: kill)";
const NOT_VIABLE: &str = "error[E0277]: the trait bound `Lock: Default` is not satisfied";

#[test]
fn a_build_whose_rustc_the_kernel_killed_fails_the_shard_and_is_never_unviable() {
    let dir = fixture(
        &[],
        &[CAUGHT, OTHER],
        &[
            (1, log(CAUGHT, RUSTC_KILLED, None)),
            (9, log(OTHER, NOT_VIABLE, None)),
        ],
        &(memory(1, 0, 0) + &memory(9, 0, 0)),
    );
    let output = kills(dir.path());
    assert!(!output.status.success(), "{output:?}");
    assert!(printed(&output).contains(CAUGHT), "{output:?}");
    assert_eq!(read(dir.path(), "unviable.txt"), format!("{OTHER}\n"));
}

#[test]
fn a_build_that_saw_an_out_of_memory_kill_fails_the_shard_and_is_never_unviable() {
    let dir = fixture(
        &[],
        &[CAUGHT],
        &[(1, log(CAUGHT, "error: could not compile `a` (lib)", None))],
        &memory(1, 1, 0),
    );
    let output = kills(dir.path());
    assert!(!output.status.success(), "{output:?}");
    assert!(printed(&output).contains(CAUGHT), "{output:?}");
    assert_eq!(read(dir.path(), "unviable.txt"), "");
}

#[test]
fn an_unviable_mutant_whose_diff_names_a_kill_stays_unviable() {
    let dir = fixture(
        &[],
        &[OTHER],
        &[(9, log(OTHER, NOT_VIABLE, None))],
        &memory(9, 0, 0),
    );
    let output = kills(dir.path());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(read(dir.path(), "unviable.txt"), format!("{OTHER}\n"));
}

#[test]
fn a_first_failure_killed_without_an_out_of_memory_kill_is_a_timeout() {
    let test = status("SIGKILL", "tests::walks");
    let dir = fixture(
        &[CAUGHT, OTHER],
        &[],
        &[
            (1, log(CAUGHT, "", Some(&test))),
            (9, log(OTHER, "", Some(&status("FAIL", "tests::g")))),
        ],
        &(memory(1, 0, 0) + &memory(9, 0, 0)),
    );
    let output = kills(dir.path());
    assert!(output.status.success(), "{output:?}");
    assert!(printed(&output).contains(CAUGHT), "{output:?}");
    assert_eq!(read(dir.path(), "caught.txt"), format!("{OTHER}\n"));
    assert_eq!(read(dir.path(), "timeout.txt"), format!("{CAUGHT}\n"));
}

#[test]
fn a_first_failure_killed_with_an_out_of_memory_kill_stays_caught() {
    let test = status("SIGKILL", "tests::walks");
    let dir = fixture(
        &[CAUGHT],
        &[],
        &[(1, log(CAUGHT, "", Some(&test)))],
        &memory(1, 0, 1),
    );
    let output = kills(dir.path());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(read(dir.path(), "caught.txt"), format!("{CAUGHT}\n"));
    assert_eq!(read(dir.path(), "timeout.txt"), "");
}

#[test]
fn a_nextest_timeout_is_never_a_catch() {
    let test = status("TIMEOUT", "tests::walks");
    let dir = fixture(
        &[CAUGHT],
        &[],
        &[(1, log(CAUGHT, "", Some(&test)))],
        &memory(1, 0, 1),
    );
    let output = kills(dir.path());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(read(dir.path(), "caught.txt"), "");
    assert_eq!(read(dir.path(), "timeout.txt"), format!("{CAUGHT}\n"));
}

#[test]
fn a_failure_followed_by_collateral_kills_stays_caught() {
    let test = [
        status("PASS", "tests::first"),
        status("FAIL", "tests::walks"),
        "  Cancelling due to test failure: immediately terminating 2 tests still running"
            .to_owned(),
        status("SIGKILL", "tests::slow"),
        status("SIGTERM", "tests::other"),
        status("FAIL", "tests::walks"),
    ]
    .join("\n");
    let dir = fixture(
        &[CAUGHT],
        &[],
        &[(1, log(CAUGHT, "", Some(&test)))],
        &memory(1, 0, 0),
    );
    let output = kills(dir.path());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(read(dir.path(), "caught.txt"), format!("{CAUGHT}\n"));
    assert_eq!(read(dir.path(), "timeout.txt"), "");
}

/// Runs `bin/mutants-memory summary` on the samples `samples`. It fails the
/// test when the script runs for 30 s, because a script without the mode
/// waits for a systemd scope.
fn run_summary(samples: &str) -> Output {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("samples.log"), samples).unwrap();
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin/mutants-memory");
    let mut child = std::process::Command::new(script)
        .args(["summary", "samples.log"])
        .current_dir(dir.path())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(30) {
            child.kill().unwrap();
            panic!("bin/mutants-memory summary ran for 30 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    child.wait_with_output().unwrap()
}

/// The lines `bin/mutants-memory summary` prints for `samples`, with each
/// line's time left out.
fn summary(samples: &str) -> Vec<String> {
    let output = run_summary(samples);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            line.split_once(' ')
                .map_or(line, |(_, rest)| rest)
                .to_owned()
        })
        .collect()
}

#[test]
fn an_out_of_memory_kill_seen_as_the_next_log_opens_is_charged_to_the_mutant_that_ran() {
    let samples = "\
2026-12-31T14:00:01Z mutant=setup mem_mib=200 build=0 oom_kill=0 avail_mib=14000 apport=0
2026-12-31T14:00:02Z mutant=a.log mem_mib=3000 build=1 oom_kill=0 avail_mib=13000 apport=0
2026-12-31T14:00:03Z mutant=a.log mem_mib=9000 build=0 oom_kill=0 avail_mib=6000 apport=0
2026-12-31T14:00:04Z mutant=b.log mem_mib=2000 build=1 oom_kill=1 avail_mib=12000 apport=0
2026-12-31T14:00:05Z mutant=b.log mem_mib=3100 build=1 oom_kill=1 avail_mib=11000 apport=0
";
    assert_eq!(
        summary(samples),
        [
            "mutant=setup build_peak_mib=0 test_peak_mib=200 build_oom_kill=0 test_oom_kill=0 lowest_avail_mib=14000",
            "mutant=a.log build_peak_mib=3000 test_peak_mib=9000 build_oom_kill=0 test_oom_kill=1 lowest_avail_mib=6000",
            "mutant=b.log build_peak_mib=3100 test_peak_mib=0 build_oom_kill=0 test_oom_kill=0 lowest_avail_mib=11000",
            "lowest_avail_mib=6000",
        ]
    );
}

#[test]
fn a_line_that_is_not_a_sample_fails_the_summary_and_is_printed() {
    let good = "2026-12-31T14:00:04Z mutant=b.log mem_mib=2000 build=1 oom_kill=1 avail_mib=12000 apport=0\n";
    for stray in [
        "bin/mutants-memory: line 99: /sys/fs/cgroup/system.slice/x.scope/cgroup.procs: No such file or directory",
        "2026-12-31T14:00:05Z mutant=b.log mem_mib=3200 build=1 oom_kill= avail_mib=11000 apport=0",
    ] {
        let output = run_summary(&format!("{good}{stray}\n{good}"));
        assert!(!output.status.success(), "{stray}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(stray),
            "{stray}: {output:?}"
        );
    }
}
