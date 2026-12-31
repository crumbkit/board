//! The pull-request lane runs the tests in a matrix of shards, and three
//! gate jobs named `test (1/3)` to `test (3/3)` report the whole matrix's
//! result. The repository's ruleset requires those three names, so they stay
//! the same whatever the shard count. A gate that a failed shard skips would
//! count as passed, so each gate runs under `if: always()` and fails unless
//! the shard matrix succeeded. Each shard's `--partition` count equals the
//! matrix's length, so the shards run every test exactly once. Neither job
//! may set `continue-on-error` or put an `if:` on a step, and the shard
//! matrix may not use `include:` or `exclude:`, because each lets a gate pass
//! while a test fails or goes unrun.
//!
//! The gates also need the `file-size` job, and a second step fails each
//! gate on a pull request unless `file-size` succeeded. In every other run
//! the step also passes a skipped `file-size`, which a release run skips. So
//! on a pull request a failed, cancelled or skipped `file-size` fails the
//! required checks.
//!
//! The `git-floor` shards, which run the tests that spawn git against git
//! 2.39, run on main and in a release and are skipped on a pull request.
//! Three gate jobs named `git-floor (1/3)` to `git-floor (3/3)`, which the
//! ruleset also requires, report their result the same way.
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::io::{Seek as _, Write as _};
use std::path::{Path, PathBuf};

/// The job whose names the ruleset requires.
const GATE: &str = "test";

/// The names the ruleset requires, in order.
const REQUIRED: &[&str] = &["test (1/3)", "test (2/3)", "test (3/3)"];

/// The lines of the gate's `file-size` step. It fails on a pull request
/// unless `file-size` succeeded, and in every other run unless it succeeded
/// or was skipped.
const GATE_FILE_SIZE_RESULT: &str = "FILE_SIZE: ${{ needs.file-size.result }}";
const GATE_EVENT: &str = "EVENT: ${{ github.event_name }}";
const GATE_FILE_SIZE_TEST: &str = "run: test \"$FILE_SIZE\" = success || { test \"$EVENT\" != pull_request && test \"$FILE_SIZE\" = skipped; }";

fn ci() -> std::io::Result<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/ci.yml");
    std::fs::read_to_string(Path::new(&path))
}

/// The jobs of `workflow`, each with the lines below its key, comment lines
/// left out. A job starts at a line indented by two spaces under `jobs:`.
///
/// This reads the workflow's lines and does not parse YAML: it handles the
/// block style ci.yml uses, with a job's own keys indented by four spaces
/// and a matrix written as one flow list such as `partition: [1, 2, 3]`. A
/// job written another way reads as lacking what it holds, so the test
/// refuses it rather than admitting it.
fn jobs(workflow: &str) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    let mut in_jobs = false;
    for line in workflow.lines() {
        if line.trim_start().starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            in_jobs = line.trim_end() == "jobs:";
            continue;
        }
        if !in_jobs {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 2 && line.trim_end().ends_with(':') {
            found.push((line.trim().trim_end_matches(':').to_owned(), Vec::new()));
        } else if let Some((_, lines)) = found.last_mut() {
            lines.push(line.to_owned());
        }
    }
    found
}

/// The value of the job's own key `key`, read from a line indented by four
/// spaces.
fn key<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    lines.iter().find_map(|line| {
        let indent = line.len() - line.trim_start().len();
        (indent == 4)
            .then(|| line.trim().strip_prefix(&format!("{key}:")))
            .flatten()
            .map(str::trim)
    })
}

/// The job's matrix: the name of its one variable and the values it lists.
fn matrix(lines: &[String]) -> Option<(String, Vec<String>)> {
    let start = lines.iter().position(|line| line.trim() == "matrix:")?;
    let line = lines.get(start + 1)?.trim();
    let (name, list) = line.split_once(':')?;
    let list = list.trim().strip_prefix('[')?.strip_suffix(']')?;
    let values = list
        .split(',')
        .map(|value| value.trim().to_owned())
        .collect();
    Some((name.trim().to_owned(), values))
}

/// The names the job's runs report: its `name` with the matrix variable
/// replaced by each value.
fn names(lines: &[String]) -> Vec<String> {
    let Some(name) = key(lines, "name") else {
        return Vec::new();
    };
    match matrix(lines) {
        Some((variable, values)) => values
            .iter()
            .map(|value| name.replace(&format!("${{{{ matrix.{variable} }}}}"), value))
            .collect(),
        None => vec![name.to_owned()],
    }
}

/// What lets `job` succeed while a step of it fails or is skipped: a
/// `continue-on-error` on the job or a step, or an `if:` on a step. The job's
/// own `if:`, indented by four spaces, decides whether it runs and is checked
/// elsewhere.
fn escapes(id: &str, lines: &[String]) -> Vec<String> {
    let keys = |line: &String| {
        let text = line.trim_start();
        let indent = line.len() - text.len();
        (indent, text.strip_prefix("- ").unwrap_or(text).to_owned())
    };
    let mut problems = Vec::new();
    if lines
        .iter()
        .map(keys)
        .any(|(_, text)| text.starts_with("continue-on-error:"))
    {
        problems.push(format!(
            "the `{id}` job sets `continue-on-error`, so a failure in it counts as success"
        ));
    }
    if lines
        .iter()
        .map(keys)
        .any(|(indent, text)| indent > 4 && text.starts_with("if:"))
    {
        problems.push(format!(
            "the `{id}` job has a step with `if:`, which can skip the step and let the job succeed without it"
        ));
    }
    problems
}

/// The shard job that the gate `gate` needs beside `file-size`. It adds to
/// `problems` when the gate does not need `file-size`, lacks the step that
/// fails it unless `file-size` succeeded on a pull request, or needs no shard
/// job or more than one, and gives `None` in the last case.
fn gate_shard<'a>(gate: &'a [String], problems: &mut Vec<String>) -> Option<&'a str> {
    let Some(needs) = key(gate, "needs") else {
        problems.push(format!("the `{GATE}` job needs no shard job"));
        return None;
    };
    let needs: Vec<&str> = match needs
        .strip_prefix('[')
        .and_then(|list| list.strip_suffix(']'))
    {
        Some(list) => list.split(',').map(str::trim).collect(),
        None => vec![needs],
    };
    if !needs.contains(&FILE_SIZE_JOB) {
        problems.push(format!(
            "the `{GATE}` job does not need `{FILE_SIZE_JOB}`, so a pull request whose file-size job failed can merge"
        ));
    }
    let has = |text: &str| gate.iter().any(|line| line.trim() == text);
    if !(has(GATE_FILE_SIZE_RESULT) && has(GATE_EVENT) && has(GATE_FILE_SIZE_TEST)) {
        problems.push(format!(
            "the `{GATE}` job does not fail on a pull request unless `needs.{FILE_SIZE_JOB}.result` is `success`"
        ));
    }
    let shards: Vec<&str> = needs
        .into_iter()
        .filter(|job| *job != FILE_SIZE_JOB)
        .collect();
    if let &[shard] = shards.as_slice() {
        return Some(shard);
    }
    problems.push(format!(
        "the `{GATE}` job needs no shard job, or more than one: {shards:?}"
    ));
    None
}

/// What is wrong with `workflow`'s gate and shard jobs, one line each. An
/// empty list admits the workflow.
fn lane_problems(workflow: &str) -> Vec<String> {
    let jobs = jobs(workflow);
    let job = |id: &str| {
        jobs.iter()
            .find(|(name, _)| name == id)
            .map(|(_, lines)| lines)
    };
    let mut problems = Vec::new();
    let Some(gate) = job(GATE) else {
        return vec![format!("there is no `{GATE}` job")];
    };
    if names(gate) != REQUIRED {
        problems.push(format!(
            "the `{GATE}` job reports {:?}, not the required {REQUIRED:?}",
            names(gate)
        ));
    }
    if key(gate, "if") != Some("always()") {
        problems.push(format!(
            "the `{GATE}` job does not run under `if: always()`, so a failed shard skips it and the ruleset counts it as passed"
        ));
    }
    if !gate.iter().any(|line| line.trim() == "fail-fast: false") {
        problems.push(format!(
            "the `{GATE}` matrix does not set `fail-fast: false`, so one failing gate cancels the others"
        ));
    }
    problems.extend(escapes(GATE, gate));
    let Some(shard) = gate_shard(gate, &mut problems) else {
        return problems;
    };
    let result = format!("RESULT: ${{{{ needs.{shard}.result }}}}");
    let fails = gate.iter().any(|line| line.trim() == result)
        && gate
            .iter()
            .any(|line| line.trim() == "run: test \"$RESULT\" = success");
    if !fails {
        problems.push(format!(
            "the `{GATE}` job does not fail unless `needs.{shard}.result` is `success`"
        ));
    }
    let Some(lines) = job(shard) else {
        problems.push(format!(
            "the `{GATE}` job needs `{shard}`, which is not a job"
        ));
        return problems;
    };
    problems.extend(escapes(shard, lines));
    if lines.iter().any(|line| {
        let text = line.trim_start();
        text.starts_with("include:") || text.starts_with("exclude:")
    }) {
        problems.push(format!(
            "the `{shard}` matrix has `include:` or `exclude:`, so its legs are not the partitions it lists"
        ));
    }
    let Some((variable, values)) = matrix(lines) else {
        problems.push(format!("the `{shard}` job has no matrix"));
        return problems;
    };
    let count = values.len();
    let expected: Vec<String> = (1..=count).map(|leg| leg.to_string()).collect();
    if values != expected {
        problems.push(format!(
            "the `{shard}` matrix lists {values:?}, not 1 to {count}"
        ));
    }
    let partition = format!("--partition \"hash:${{PARTITION}}/{count}\"");
    let run = format!("- run: bin/test rust {partition}");
    if !lines.iter().any(|line| line.trim() == run) {
        problems.push(format!(
            "the `{shard}` job does not run `bin/test rust {partition}` with nothing added, so its {count} legs skip or repeat tests, or pass past a failing one"
        ));
    }
    if !lines
        .iter()
        .any(|line| line.trim() == format!("PARTITION: ${{{{ matrix.{variable} }}}}"))
    {
        problems.push(format!(
            "the `{shard}` job does not set PARTITION from `matrix.{variable}`"
        ));
    }
    let shard_names: Vec<String> = (1..=count)
        .map(|leg| format!("test shard ({leg}/{count})"))
        .collect();
    if names(lines) != shard_names {
        problems.push(format!(
            "the `{shard}` job reports {:?}, not {shard_names:?}",
            names(lines)
        ));
    }
    problems
}

/// `workflow` with the first line whose trimmed text is `line` replaced by
/// `with`, or removed when `with` is empty.
fn edited(workflow: &str, line: &str, with: &str) -> String {
    let mut done = false;
    let mut out = String::new();
    for each in workflow.lines() {
        if !done && each.trim() == line {
            done = true;
            if !with.is_empty() {
                let indent = &each[..each.len() - each.trim_start().len()];
                out.push_str(indent);
                out.push_str(with);
                out.push('\n');
            }
            continue;
        }
        out.push_str(each);
        out.push('\n');
    }
    assert!(done, "the workflow has no line `{line}`");
    out
}

/// `workflow` with `added` inserted after the first line whose trimmed text
/// is `line`. `added` carries its own indentation.
fn inserted(workflow: &str, line: &str, added: &str) -> String {
    let mut done = false;
    let mut out = String::new();
    for each in workflow.lines() {
        out.push_str(each);
        out.push('\n');
        if !done && each.trim() == line {
            done = true;
            out.push_str(added);
            out.push('\n');
        }
    }
    assert!(done, "the workflow has no line `{line}`");
    out
}

fn refused(workflow: &str, problem: &str) -> bool {
    lane_problems(workflow)
        .iter()
        .any(|each| each.contains(problem))
}

#[test]
fn ci_yml_as_written_has_three_gates_over_a_shard_matrix_that_covers_every_test_once() {
    assert_eq!(lane_problems(&ci().unwrap()), Vec::<String>::new());
}

#[test]
fn a_gate_without_if_always_is_refused_and_ci_yml_with_it_is_admitted() {
    let workflow = edited(&ci().unwrap(), "if: always()", "");
    assert!(refused(&workflow, "does not run under `if: always()`"));
    assert!(!refused(
        &ci().unwrap(),
        "does not run under `if: always()`"
    ));
}

#[test]
fn a_gate_without_the_result_check_is_refused_and_ci_yml_with_it_is_admitted() {
    let workflow = edited(&ci().unwrap(), "run: test \"$RESULT\" = success", "");
    assert!(refused(&workflow, "does not fail unless"));
    assert!(!refused(&ci().unwrap(), "does not fail unless"));
}

#[test]
fn a_gate_that_needs_no_shard_job_is_refused_and_ci_yml_with_needs_is_admitted() {
    let workflow = edited(&ci().unwrap(), GATE_NEEDS, "");
    assert!(refused(&workflow, "needs no shard job"));
    let workflow = edited(&ci().unwrap(), GATE_NEEDS, "needs: [file-size]");
    assert!(refused(&workflow, "needs no shard job"));
    assert!(!refused(&ci().unwrap(), "needs no shard job"));
}

/// The gate's `needs:` line as ci.yml writes it.
const GATE_NEEDS: &str = "needs: [test-shard, file-size]";

#[test]
fn a_gate_that_does_not_need_file_size_is_refused_and_ci_yml_with_it_is_admitted() {
    let problem = "does not need `file-size`";
    let workflow = edited(&ci().unwrap(), GATE_NEEDS, "needs: test-shard");
    assert!(refused(&workflow, problem));
    assert!(!refused(&workflow, "needs no shard job"));
    assert!(!refused(&ci().unwrap(), problem));
}

const FILE_SIZE_UNCHECKED: &str = "does not fail on a pull request unless `needs.file-size.result`";

#[test]
fn a_gate_without_the_file_size_step_is_refused_and_ci_yml_with_it_is_admitted() {
    let written = ci().unwrap();
    for line in [GATE_FILE_SIZE_RESULT, GATE_EVENT, GATE_FILE_SIZE_TEST] {
        let workflow = edited(&written, line, "");
        assert!(refused(&workflow, FILE_SIZE_UNCHECKED), "{line}");
    }
    assert!(!refused(&written, FILE_SIZE_UNCHECKED));
}

#[test]
fn a_gate_that_passes_a_skipped_file_size_on_a_pull_request_is_refused() {
    let workflow = edited(
        &ci().unwrap(),
        GATE_FILE_SIZE_TEST,
        "run: test \"$FILE_SIZE\" = success || test \"$FILE_SIZE\" = skipped",
    );
    assert!(refused(&workflow, FILE_SIZE_UNCHECKED));
}

/// Whether the gate's `file-size` step passes when the `file-size` job's
/// result is `result` in a run whose event is `event`. It runs the step's
/// command with `bash -e`, as GitHub Actions runs a step that names no
/// `shell:`. A line without the `run: ` prefix gives an empty command,
/// which passes every case and fails the test below.
fn file_size_step_passes(result: &str, event: &str) -> std::io::Result<bool> {
    let script = GATE_FILE_SIZE_TEST
        .strip_prefix("run: ")
        .unwrap_or_default();
    let status = std::process::Command::new("bash")
        .args(["-e", "-c", script])
        .env("FILE_SIZE", result)
        .env("EVENT", event)
        .status()?;
    Ok(status.success())
}

#[test]
fn the_gate_s_file_size_step_passes_on_a_pull_request_only_when_file_size_succeeded() {
    for (result, event, passes) in [
        ("success", "pull_request", true),
        ("failure", "pull_request", false),
        ("cancelled", "pull_request", false),
        ("skipped", "pull_request", false),
        ("", "pull_request", false),
        ("success", "push", true),
        ("skipped", "push", true),
        ("failure", "push", false),
        ("cancelled", "push", false),
        ("success", "workflow_dispatch", true),
        ("skipped", "workflow_dispatch", true),
        ("failure", "workflow_dispatch", false),
        ("cancelled", "workflow_dispatch", false),
    ] {
        assert_eq!(
            file_size_step_passes(result, event).unwrap(),
            passes,
            "file-size {result:?} on {event}"
        );
    }
}

#[test]
fn a_gate_reporting_other_names_than_the_required_three_is_refused_and_ci_yml_is_admitted() {
    let workflow = edited(&ci().unwrap(), "gate: [1, 2, 3]", "gate: [1, 2]");
    assert!(refused(&workflow, "not the required"));
    assert!(!refused(&ci().unwrap(), "not the required"));
}

#[test]
fn a_partition_count_other_than_the_matrix_length_is_refused_and_ci_yml_is_admitted() {
    let workflow = edited(
        &ci().unwrap(),
        "partition: [1, 2, 3, 4, 5, 6]",
        "partition: [1, 2, 3, 4, 5]",
    );
    assert!(refused(&workflow, "skip or repeat tests"));
    assert!(!refused(&ci().unwrap(), "skip or repeat tests"));
}

#[test]
fn a_shard_matrix_that_skips_a_leg_is_refused_and_ci_yml_is_admitted() {
    let workflow = edited(
        &ci().unwrap(),
        "partition: [1, 2, 3, 4, 5, 6]",
        "partition: [1, 2, 3, 4, 5, 7]",
    );
    assert!(refused(&workflow, "not 1 to 6"));
    assert!(!refused(&ci().unwrap(), "not 1 to 6"));
}

#[test]
fn a_gate_matrix_that_cancels_the_other_gates_on_a_failure_is_refused_and_ci_yml_is_admitted() {
    let written = ci().unwrap();
    let workflow = written.replacen(
        "  test:\n    strategy:\n      fail-fast: false\n",
        "  test:\n    strategy:\n",
        1,
    );
    assert_ne!(workflow, written);
    assert!(refused(&workflow, "one failing gate cancels the others"));
    assert!(!refused(&written, "one failing gate cancels the others"));
}

#[test]
fn a_gate_without_the_result_variable_is_refused_and_ci_yml_with_it_is_admitted() {
    let workflow = edited(&ci().unwrap(), "RESULT: ${{ needs.test-shard.result }}", "");
    assert!(refused(&workflow, "does not fail unless"));
    assert!(!refused(&ci().unwrap(), "does not fail unless"));
}

#[test]
fn a_shard_partition_not_set_from_the_matrix_is_refused_and_ci_yml_is_admitted() {
    let workflow = edited(
        &ci().unwrap(),
        "PARTITION: ${{ matrix.partition }}",
        "PARTITION: 1",
    );
    assert!(refused(&workflow, "does not set PARTITION from"));
    assert!(!refused(&ci().unwrap(), "does not set PARTITION from"));
}

#[test]
fn a_shard_job_with_other_names_is_refused_and_ci_yml_is_admitted() {
    let workflow = edited(
        &ci().unwrap(),
        "name: test shard (${{ matrix.partition }}/6)",
        "name: shard (${{ matrix.partition }}/6)",
    );
    assert!(refused(&workflow, "`test-shard` job reports"));
    assert!(!refused(&ci().unwrap(), "`test-shard` job reports"));
}

const CONTINUES: &str = "sets `continue-on-error`";

#[test]
fn a_shard_job_that_continues_on_error_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(
        &ci().unwrap(),
        "name: test shard (${{ matrix.partition }}/6)",
        "    continue-on-error: true",
    );
    assert!(refused(&workflow, &format!("`test-shard` job {CONTINUES}")));
    assert!(!refused(&ci().unwrap(), CONTINUES));
}

#[test]
fn a_shard_step_that_continues_on_error_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(
        &ci().unwrap(),
        "- run: bin/test rust --partition \"hash:${PARTITION}/6\"",
        "        continue-on-error: true",
    );
    assert!(refused(&workflow, &format!("`test-shard` job {CONTINUES}")));
    assert!(!refused(&ci().unwrap(), CONTINUES));
}

#[test]
fn a_gate_job_that_continues_on_error_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(&ci().unwrap(), GATE_NEEDS, "    continue-on-error: true");
    assert!(refused(&workflow, &format!("`test` job {CONTINUES}")));
    assert!(!refused(&ci().unwrap(), CONTINUES));
}

#[test]
fn a_gate_step_that_continues_on_error_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(
        &ci().unwrap(),
        "- name: Every test shard succeeded",
        "        continue-on-error: true",
    );
    assert!(refused(&workflow, &format!("`test` job {CONTINUES}")));
    assert!(!refused(&ci().unwrap(), CONTINUES));
}

const STEP_IF: &str = "has a step with `if:`";

#[test]
fn a_gate_step_with_an_if_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(
        &ci().unwrap(),
        "- name: Every test shard succeeded",
        "        if: false",
    );
    assert!(refused(&workflow, &format!("`test` job {STEP_IF}")));
    assert!(!refused(&ci().unwrap(), STEP_IF));
}

#[test]
fn a_shard_step_with_an_if_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(
        &ci().unwrap(),
        "- run: bin/test rust --partition \"hash:${PARTITION}/6\"",
        "        if: false",
    );
    assert!(refused(&workflow, &format!("`test-shard` job {STEP_IF}")));
    assert!(!refused(&ci().unwrap(), STEP_IF));
}

const INCLUDES: &str = "matrix has `include:` or `exclude:`";

#[test]
fn a_shard_matrix_with_include_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(
        &ci().unwrap(),
        "partition: [1, 2, 3, 4, 5, 6]",
        "        include:\n          - partition: 7",
    );
    assert!(refused(&workflow, INCLUDES));
    assert!(!refused(&ci().unwrap(), INCLUDES));
}

#[test]
fn a_shard_matrix_with_exclude_is_refused_and_ci_yml_is_admitted() {
    let workflow = inserted(
        &ci().unwrap(),
        "partition: [1, 2, 3, 4, 5, 6]",
        "        exclude:\n          - partition: 6",
    );
    assert!(refused(&workflow, INCLUDES));
    assert!(!refused(&ci().unwrap(), INCLUDES));
}

const RUN_LINE: &str = "- run: bin/test rust --partition \"hash:${PARTITION}/6\"";
const RUNS_SHARD: &str = "does not run `bin/test rust --partition";

#[test]
fn a_shard_run_line_that_ignores_a_test_failure_is_refused_and_ci_yml_is_admitted() {
    let workflow = edited(&ci().unwrap(), RUN_LINE, &format!("{RUN_LINE} || true"));
    assert!(refused(&workflow, RUNS_SHARD));
    assert!(!refused(&ci().unwrap(), RUNS_SHARD));
}

#[test]
fn a_shard_run_line_that_filters_out_every_test_is_refused_and_ci_yml_is_admitted() {
    let workflow = edited(&ci().unwrap(), RUN_LINE, &format!("{RUN_LINE} -E 'none()'"));
    assert!(refused(&workflow, RUNS_SHARD));
    assert!(!refused(&ci().unwrap(), RUNS_SHARD));
}

/// The workflow's own `name:`, the first top-level line that sets it.
fn workflow_name(workflow: &str) -> Option<&str> {
    workflow
        .lines()
        .find_map(|line| line.strip_prefix("name:"))
        .map(str::trim)
}

/// The condition under which the `results` job reports: a run of this
/// workflow on main that is not a pull request, whatever the gates' results.
/// `name` is the workflow's own `name:`. A called workflow's
/// `github.workflow` is its caller's name, so the last test skips the job
/// when release.yml calls this workflow; a renamed workflow would otherwise
/// skip it in every run and leave the compliance page with no report, with
/// nothing red to say why.
fn report_condition(name: &str) -> String {
    format!(
        "${{{{ !cancelled() && github.event_name != 'pull_request' && github.event_name != 'merge_group' && github.ref == 'refs/heads/main' && github.workflow == '{name}' }}}}"
    )
}

/// The cases of standards.toml's suite `gates`, or none without the suite.
fn cases() -> std::io::Result<Vec<String>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../standards.toml");
    let standards: toml::Table = std::fs::read_to_string(path)?
        .parse()
        .map_err(std::io::Error::other)?;
    let suites = standards.get("suite").and_then(toml::Value::as_array);
    Ok(suites
        .into_iter()
        .flatten()
        .filter(|suite| suite.get("name").and_then(toml::Value::as_str) == Some("gates"))
        .filter_map(|suite| suite.get("cases")?.as_array())
        .flatten()
        .filter_map(|case| case.as_str().map(str::to_owned))
        .collect())
}

/// What is wrong with the `results` and `compliance` jobs, which report the
/// gates named in `cases` and REPO-12. Every other job is a gate, but for
/// `test` and `git-floor-gate`, which repeat their shards' result,
/// `standards`, which runs on pull requests alone, and `file-size`, whose
/// result is REPO-12's and which `results` needs after the gates.
fn report_problems(workflow: &str, cases: &[String]) -> Vec<String> {
    let jobs = jobs(workflow);
    let job = |id: &str| {
        jobs.iter()
            .find(|(name, _)| name == id)
            .map(|(_, lines)| lines)
    };
    let (Some(results), Some(compliance)) = (job("results"), job("compliance")) else {
        return vec!["there is no `results` or no `compliance` job".to_owned()];
    };
    let Some(name) = workflow_name(workflow) else {
        return vec!["the workflow has no `name:`".to_owned()];
    };
    let mut problems = Vec::new();
    let gates: Vec<&str> = jobs
        .iter()
        .map(|(id, _)| id.as_str())
        .filter(|id| {
            ![
                GATE,
                FLOOR_GATE,
                "standards",
                FILE_SIZE_JOB,
                "results",
                "compliance",
            ]
            .contains(id)
        })
        .collect();
    if gates != cases {
        problems.push(format!(
            "standards.toml's suite `gates` lists {cases:?}, and the gate jobs are {gates:?}"
        ));
    }
    let needs = format!("[{}, {FILE_SIZE_JOB}]", gates.join(", "));
    if key(results, "needs") != Some(&needs) {
        problems.push(format!("the `results` job does not need `{needs}`"));
    }
    let condition = report_condition(name);
    if key(results, "if") != Some(&condition) {
        problems.push(format!("the `results` job's `if:` is not `{condition}`"));
    }
    if key(compliance, "needs") != Some("results")
        || !compliance
            .iter()
            .any(|line| line.trim() == "results-artifact: gate-results")
    {
        problems.push("the `compliance` job does not report with `results`' file".to_owned());
    }
    problems
}

#[test]
fn ci_yml_as_written_reports_every_gate_job_as_a_case_of_the_suite() {
    assert_eq!(
        report_problems(&ci().unwrap(), &cases().unwrap()),
        Vec::<String>::new()
    );
}

/// Whether `workflow` has the one report problem that holds `problem`.
fn report_refused(workflow: &str, problem: &str) -> bool {
    let problems = report_problems(workflow, &cases().unwrap_or_default());
    problems.len() == 1 && problems.iter().any(|each| each.contains(problem))
}

#[test]
fn a_renamed_workflow_is_refused_because_its_report_would_be_skipped() {
    let workflow = edited(&ci().unwrap(), "name: ci", "name: checks");
    assert!(report_refused(&workflow, "github.workflow == 'checks'"));
}

#[test]
fn a_gate_job_that_results_does_not_need_is_refused() {
    let workflow = edited(
        &ci().unwrap(),
        "needs: [lint, test-shard, git-floor, supply-chain, zizmor, file-size]",
        "needs: [lint, test-shard, git-floor, supply-chain, file-size]",
    );
    assert!(report_refused(&workflow, "does not need"));
}

#[test]
fn a_results_job_that_does_not_need_file_size_is_refused() {
    let workflow = edited(
        &ci().unwrap(),
        "needs: [lint, test-shard, git-floor, supply-chain, zizmor, file-size]",
        "needs: [lint, test-shard, git-floor, supply-chain, zizmor]",
    );
    assert!(report_refused(&workflow, "does not need"));
}

#[test]
fn a_gate_job_that_is_no_case_of_the_suite_is_refused() {
    let mut cases = cases().unwrap();
    cases.pop();
    let problems = report_problems(&ci().unwrap(), &cases);
    assert!(
        problems.len() == 1 && problems[0].contains("suite `gates` lists"),
        "{problems:?}"
    );
}

#[test]
fn a_compliance_job_without_the_results_file_is_refused() {
    let workflow = edited(&ci().unwrap(), "results-artifact: gate-results", "");
    assert!(report_refused(&workflow, "does not report with"));
}

/// Runs bin/gate-results with `needs` on its standard input. The file is
/// its input, so a script that stops before reading cannot break a pipe.
fn gate_results(needs: &str) -> std::io::Result<std::process::Output> {
    let mut input = tempfile::tempfile()?;
    input.write_all(needs.as_bytes())?;
    input.rewind()?;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bin/gate-results");
    std::process::Command::new(script).stdin(input).output()
}

#[test]
fn gate_results_gives_each_job_its_own_result() {
    let output = gate_results(
        r#"{"a": {"result": "success", "outputs": {}}, "b": {"result": "failure"},
            "c": {"result": "skipped"}, "d": {"result": "cancelled"}}"#,
    )
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    let written: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        written,
        serde_json::json!({"schema": "trew/results/v1", "rules": [
            {"id": "gates/a", "result": "pass"},
            {"id": "gates/b", "result": "fail",
             "output": "the b job failed; its log in this workflow run says why"},
            {"id": "gates/c", "result": "not_run", "code": "board::gates::skipped",
             "message": "the c job was skipped, so this run did not judge it"},
            {"id": "gates/d", "result": "not_run", "code": "board::gates::cancelled",
             "message": "the d job was cancelled, so this run did not judge it"},
        ]})
    );
}

#[test]
fn gate_results_gives_the_file_size_job_s_result_to_repo_12() {
    let output =
        gate_results(r#"{"lint": {"result": "success"}, "file-size": {"result": "failure"}}"#)
            .unwrap();
    assert!(output.status.success(), "{output:?}");
    let written: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        written,
        serde_json::json!({"schema": "trew/results/v1", "rules": [
            {"id": "gates/lint", "result": "pass"},
            {"id": "repo-standards/REPO-12", "result": "fail",
             "output": "the file-size job failed; its log in this workflow run says why"},
        ]})
    );
    let skipped = gate_results(r#"{"file-size": {"result": "skipped"}}"#).unwrap();
    assert!(skipped.status.success(), "{skipped:?}");
    let written: serde_json::Value = serde_json::from_slice(&skipped.stdout).unwrap();
    assert_eq!(
        written,
        serde_json::json!({"schema": "trew/results/v1", "rules": [
            {"id": "repo-standards/REPO-12", "result": "not_run", "code": "board::gates::skipped",
             "message": "the file-size job was skipped, so this run did not judge it"},
        ]})
    );
}

#[test]
fn gate_results_refuses_an_input_that_does_not_name_each_jobs_result() {
    for (needs, problem) in [
        ("", "not one JSON object of jobs"),
        ("{}", "not one JSON object of jobs"),
        ("[]", "not one JSON object of jobs"),
        (r#"{"a": {}}"#, "the job a has the result null"),
        (
            r#"{"a": {"result": "success"}, "b": {"result": "neutral"}}"#,
            r#"the job b has the result "neutral""#,
        ),
    ] {
        let output = gate_results(needs).unwrap();
        assert!(!output.status.success(), "{needs} is admitted");
        assert_eq!(output.stdout, b"", "{needs}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(problem), "{needs}: {stderr}");
    }
}

/// The `uses:` of trew's reusable compliance workflow at its release v0.9.0,
/// which judges a word limit such as REPO-1, reads the profile of each rule
/// from a `trew/index/v4` or newer index, and lists each adopted
/// standard's commit in its report.
const TREW: &str = "crumbkit/trew/.github/workflows/compliance.yml@16e6aa0a8a2824a3da36bc54a9dad624fff3eac2 # v0.9.0";

/// What is wrong with the `standards` job, which runs `trew report --gate`
/// on each pull request so that an AGENTS.md over REPO-1's limit fails it,
/// and with the `compliance` job's pin, which must name the same release.
fn standards_problems(workflow: &str) -> Vec<String> {
    let jobs = jobs(workflow);
    let job = |id: &str| {
        jobs.iter()
            .find(|(name, _)| name == id)
            .map(|(_, lines)| lines)
    };
    let Some(standards) = job("standards") else {
        return vec!["there is no `standards` job".to_owned()];
    };
    let mut problems = Vec::new();
    if key(standards, "if") != Some("github.event_name == 'pull_request'") {
        problems.push("the `standards` job does not run on pull requests alone".to_owned());
    }
    if key(standards, "uses") != Some(TREW) {
        problems.push(format!("the `standards` job does not call `{TREW}`"));
    }
    if !standards.iter().any(|line| line.trim() == "gate: true") {
        problems.push("the `standards` job does not set `gate: true`".to_owned());
    }
    if job("compliance").and_then(|lines| key(lines, "uses")) != Some(TREW) {
        problems.push(format!(
            "the `compliance` job does not call `{TREW}`, the commit the `standards` job calls"
        ));
    }
    problems
}

#[test]
fn ci_yml_as_written_gates_each_pull_request_with_the_pinned_trew() {
    assert_eq!(standards_problems(&ci().unwrap()), Vec::<String>::new());
}

#[test]
fn a_standards_job_without_the_gate_is_refused_and_ci_yml_with_it_is_admitted() {
    let workflow = edited(&ci().unwrap(), "gate: true", "gate: false");
    assert!(
        standards_problems(&workflow)
            .iter()
            .any(|problem| problem.contains("`gate: true`"))
    );
    assert_eq!(standards_problems(&ci().unwrap()), Vec::<String>::new());
}

/// The start of the `uses:` of crumbkit/standards' reusable file-size
/// workflow, which ends with the commit it runs.
const FILE_SIZE: &str = "crumbkit/standards/.github/workflows/file-size.yml@";

/// The job that runs file-size.yml. Its result on main is REPO-12's result
/// in trew's report, which bin/gate-results writes; it is no case of the
/// suite `gates`.
const FILE_SIZE_JOB: &str = "file-size";

/// The `if:` of the `file-size` job: each pull request, and each run of
/// this workflow on main. `name` is the workflow's own `name:`, so a
/// release run that release.yml starts by hand on main skips the job, as it
/// skips `results`.
fn file_size_condition(name: &str) -> String {
    format!(
        "github.event_name == 'pull_request' || (github.ref == 'refs/heads/main' && github.workflow == '{name}')"
    )
}

/// The `commit` of standards/repo-standards.toml, the crumbkit/standards
/// commit whose bin/file-size the file-size workflow downloads.
fn index_commit() -> std::io::Result<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../standards/repo-standards.toml");
    let index: toml::Table = std::fs::read_to_string(path)?
        .parse()
        .map_err(std::io::Error::other)?;
    index
        .get("commit")
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| std::io::Error::other("the index has no `commit`"))
}

/// What is wrong with the `file-size` job, which runs crumbkit/standards'
/// bin/file-size (REPO-12) on each pull request and each run on main from
/// `commit`, the commit the index names.
fn file_size_problems(workflow: &str, commit: &str) -> Vec<String> {
    let jobs = jobs(workflow);
    let Some((_, job)) = jobs.iter().find(|(name, _)| name == FILE_SIZE_JOB) else {
        return vec!["there is no `file-size` job".to_owned()];
    };
    let Some(name) = workflow_name(workflow) else {
        return vec!["the workflow has no `name:`".to_owned()];
    };
    let mut problems = Vec::new();
    let condition = file_size_condition(name);
    if key(job, "if") != Some(&condition) {
        problems.push(format!("the `file-size` job's `if:` is not `{condition}`"));
    }
    if key(job, "uses") != Some(&format!("{FILE_SIZE}{commit}")) {
        problems.push(format!(
            "the `file-size` job does not call `{FILE_SIZE}{commit}`, the commit standards/repo-standards.toml names"
        ));
    }
    problems
}

#[test]
fn ci_yml_runs_the_file_size_job_on_pull_requests_and_main_at_the_commit_the_index_names() {
    assert_eq!(
        file_size_problems(&ci().unwrap(), &index_commit().unwrap()),
        Vec::<String>::new()
    );
}

#[test]
fn a_file_size_job_pinned_to_another_commit_is_refused_and_ci_yml_is_admitted() {
    let commit = index_commit().unwrap();
    let written = ci().unwrap();
    let workflow = edited(
        &written,
        &format!("uses: {FILE_SIZE}{commit}"),
        &format!("uses: {FILE_SIZE}{}", "0".repeat(40)),
    );
    let problems = file_size_problems(&workflow, &commit);
    assert!(
        problems.len() == 1 && problems[0].contains(&commit),
        "{problems:?}"
    );
    assert_eq!(file_size_problems(&written, &commit), Vec::<String>::new());
}

#[test]
fn a_file_size_job_that_skips_main_or_runs_in_a_release_is_refused_and_ci_yml_is_admitted() {
    let commit = index_commit().unwrap();
    let written = ci().unwrap();
    let condition = format!("if: {}", file_size_condition("ci"));
    for with in [
        "",
        "if: github.event_name == 'pull_request'",
        "if: github.event_name == 'pull_request' || github.ref == 'refs/heads/main'",
    ] {
        let workflow = edited(&written, &condition, with);
        assert!(workflow != written, "ci.yml has no `{condition}`");
        let problems = file_size_problems(&workflow, &commit);
        assert!(
            problems.len() == 1 && problems[0].contains("`file-size` job's `if:`"),
            "{with}: {problems:?}"
        );
    }
    assert_eq!(file_size_problems(&written, &commit), Vec::<String>::new());
}

/// The job that runs the tests that spawn git against git 2.39, and the
/// gate job that reports its result under the names the ruleset requires.
const FLOOR: &str = "git-floor";
const FLOOR_GATE: &str = "git-floor-gate";

/// The names the ruleset requires for git-floor, in order.
const FLOOR_REQUIRED: &[&str] = &["git-floor (1/3)", "git-floor (2/3)", "git-floor (3/3)"];

/// The `if:` of the `git-floor` job. It names the event, so the job runs on
/// a push to main and in release.yml's call on a tag push or by hand, and
/// is skipped on a pull request. A test of the ref would skip a tag's run.
const NOT_ON_PULL_REQUESTS: &str = "github.event_name != 'pull_request'";

/// The gate step's lines: it expects a skipped `git-floor` on a pull request
/// and a successful one in every other run.
const FLOOR_RESULT: &str = "RESULT: ${{ needs.git-floor.result }}";
const FLOOR_EXPECTED: &str =
    "EXPECTED: ${{ github.event_name == 'pull_request' && 'skipped' || 'success' }}";
const FLOOR_TEST: &str = "run: test \"$RESULT\" = \"$EXPECTED\"";

/// What is wrong with `workflow`'s `git-floor` and `git-floor-gate` jobs,
/// one line each. An empty list admits the workflow.
///
/// The ruleset requires `git-floor (1/3)` to `git-floor (3/3)`. A matrix job
/// that its job-level `if:` skips never expands its matrix, so its check
/// would not carry those names and a pull request would wait for them. The
/// shards therefore have other names, and three gates under `if: always()`
/// report the required names: on a pull request they pass when the shards
/// were skipped, and in every other run only when every shard succeeded.
fn floor_problems(workflow: &str) -> Vec<String> {
    let jobs = jobs(workflow);
    let job = |id: &str| {
        jobs.iter()
            .find(|(name, _)| name == id)
            .map(|(_, lines)| lines)
    };
    let mut problems = Vec::new();
    match job(FLOOR) {
        None => problems.push(format!("there is no `{FLOOR}` job")),
        Some(shard) => {
            match key(shard, "if") {
                Some(NOT_ON_PULL_REQUESTS) => {}
                None => problems.push(format!("the `{FLOOR}` job runs on pull requests")),
                Some(other) => problems.push(format!(
                    "the `{FLOOR}` job's `if:` is `{other}`, not `{NOT_ON_PULL_REQUESTS}`, so a release tag's run may skip it"
                )),
            }
            let shard_names: Vec<String> = (1..=3)
                .map(|leg| format!("git-floor shard ({leg}/3)"))
                .collect();
            if names(shard) != shard_names {
                problems.push(format!(
                    "the `{FLOOR}` job reports {:?}, not {shard_names:?}",
                    names(shard)
                ));
            }
            problems.extend(escapes(FLOOR, shard));
        }
    }
    let Some(gate) = job(FLOOR_GATE) else {
        problems.push(format!("there is no `{FLOOR_GATE}` job"));
        return problems;
    };
    if names(gate) != FLOOR_REQUIRED {
        problems.push(format!(
            "the `{FLOOR_GATE}` job reports {:?}, not the required {FLOOR_REQUIRED:?}",
            names(gate)
        ));
    }
    if key(gate, "if") != Some("always()") {
        problems.push(format!(
            "the `{FLOOR_GATE}` job does not run under `if: always()`, so a failed shard skips it and the ruleset counts it as passed"
        ));
    }
    if !gate.iter().any(|line| line.trim() == "fail-fast: false") {
        problems.push(format!(
            "the `{FLOOR_GATE}` matrix does not set `fail-fast: false`, so one failing gate cancels the others"
        ));
    }
    if key(gate, "needs") != Some(FLOOR) {
        problems.push(format!("the `{FLOOR_GATE}` job does not need `{FLOOR}`"));
    }
    problems.extend(escapes(FLOOR_GATE, gate));
    let has = |text: &str| gate.iter().any(|line| line.trim() == text);
    if !(has(FLOOR_RESULT) && has(FLOOR_EXPECTED) && has(FLOOR_TEST)) {
        problems.push(format!(
            "the `{FLOOR_GATE}` job does not fail unless `needs.{FLOOR}.result` is `skipped` on a pull request and `success` in every other run"
        ));
    }
    problems
}

fn floor_refused(workflow: &str, problem: &str) -> bool {
    floor_problems(workflow)
        .iter()
        .any(|each| each.contains(problem))
}

#[test]
fn ci_yml_as_written_skips_git_floor_only_on_pull_requests_behind_three_required_gates() {
    assert_eq!(floor_problems(&ci().unwrap()), Vec::<String>::new());
}

#[test]
fn a_floor_gate_without_if_always_is_refused_and_ci_yml_with_it_is_admitted() {
    let written = ci().unwrap();
    let workflow = written.replacen(
        "    needs: git-floor\n    if: always()\n",
        "    needs: git-floor\n",
        1,
    );
    assert_ne!(workflow, written, "ci.yml has no gate on `git-floor`");
    let problem = "`git-floor-gate` job does not run under `if: always()`";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

#[test]
fn a_floor_gate_that_accepts_a_skipped_shard_outside_pull_requests_is_refused() {
    let written = ci().unwrap();
    let workflow = edited(&written, FLOOR_EXPECTED, "EXPECTED: skipped");
    let problem = "`git-floor-gate` job does not fail unless";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

#[test]
fn a_floor_gate_that_does_not_need_the_shards_is_refused() {
    let written = ci().unwrap();
    let workflow = edited(&written, "needs: git-floor", "needs: lint");
    let problem = "`git-floor-gate` job does not need";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

#[test]
fn a_floor_shard_that_runs_on_pull_requests_is_refused() {
    let written = ci().unwrap();
    let workflow = edited(&written, &format!("if: {NOT_ON_PULL_REQUESTS}"), "");
    let problem = "`git-floor` job runs on pull requests";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

#[test]
fn a_floor_shard_skipped_by_ref_is_refused_because_a_release_tag_would_skip_it() {
    let written = ci().unwrap();
    let workflow = edited(
        &written,
        &format!("if: {NOT_ON_PULL_REQUESTS}"),
        "if: github.ref == 'refs/heads/main'",
    );
    let problem = "a release tag's run may skip it";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

#[test]
fn a_floor_shard_named_like_the_required_checks_is_refused() {
    let written = ci().unwrap();
    let workflow = edited(
        &written,
        "name: git-floor shard (${{ matrix.partition }}/3)",
        "name: git-floor (${{ matrix.partition }}/3)",
    );
    let problem = "`git-floor` job reports";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

#[test]
fn a_floor_gate_reporting_other_names_than_the_required_three_is_refused() {
    let written = ci().unwrap();
    let workflow = written.replacen(
        "      matrix:\n        gate: [1, 2, 3]\n    name: git-floor (",
        "      matrix:\n        gate: [1, 2]\n    name: git-floor (",
        1,
    );
    assert_ne!(workflow, written, "ci.yml has no `git-floor-gate` matrix");
    let problem = "`git-floor-gate` job reports";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

#[test]
fn a_floor_job_that_continues_on_error_is_refused() {
    let written = ci().unwrap();
    for (after, id) in [
        ("name: git-floor shard (${{ matrix.partition }}/3)", FLOOR),
        ("name: git-floor (${{ matrix.gate }}/3)", FLOOR_GATE),
    ] {
        let workflow = inserted(&written, after, "    continue-on-error: true");
        assert!(
            floor_refused(&workflow, &format!("`{id}` job {CONTINUES}")),
            "{id}"
        );
    }
    assert!(!floor_refused(&written, CONTINUES));
}

#[test]
fn a_floor_gate_matrix_that_cancels_the_other_gates_on_a_failure_is_refused() {
    let written = ci().unwrap();
    let workflow = written.replacen(
        "  git-floor-gate:\n    strategy:\n      fail-fast: false\n",
        "  git-floor-gate:\n    strategy:\n",
        1,
    );
    assert_ne!(workflow, written, "ci.yml has no `git-floor-gate` strategy");
    let problem = "`git-floor-gate` matrix does not set `fail-fast: false`";
    assert!(floor_refused(&workflow, problem));
    assert!(!floor_refused(&written, problem));
}

/// The default `slow-timeout` line of `.config/nextest.toml`.
const DEFAULT_LIMIT: &str = r#"slow-timeout = { period = "45s", terminate-after = 2 }"#;

/// The tests that keep a longer limit of their own, each named by a part of
/// its override's filter.
const LONGER: &[&str] = &[
    "binary_id(board-cli::kill)",
    "examples::parts::",
    "credential::warned::",
];

fn nextest() -> std::io::Result<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.config/nextest.toml");
    std::fs::read_to_string(path)
}

/// The seconds a `slow-timeout` table lets a test run before nextest stops
/// it, its period times `terminate-after`, or `None` when the value is not a
/// table with both, or its period is not whole seconds or minutes.
fn allowed(limit: Option<&toml::Value>) -> Option<u64> {
    let limit = limit?.as_table()?;
    let period = limit.get("period")?.as_str()?;
    let seconds = match period.strip_suffix('m') {
        Some(minutes) => minutes.parse::<u64>().ok()? * 60,
        None => period.strip_suffix('s')?.parse().ok()?,
    };
    let after = u64::try_from(limit.get("terminate-after")?.as_integer()?).ok()?;
    Some(seconds * after)
}

/// What is wrong with the limits in `config`, the text of
/// `.config/nextest.toml`. The default profile must stop and fail a hung
/// test, so a shard fails with its log kept; the tests in `LONGER` must keep
/// a longer limit than the default; and the mutants profile must keep its
/// own limit.
fn limit_problems(config: &str) -> Vec<String> {
    let config: toml::Table = match config.parse() {
        Ok(config) => config,
        Err(error) => return vec![format!("the file does not parse: {error}")],
    };
    let profile = |name: &str| {
        config
            .get("profile")
            .and_then(|profiles| profiles.get(name))
            .and_then(toml::Value::as_table)
    };
    let mut problems = Vec::new();
    let default = profile("default");
    let limit = default.and_then(|profile| profile.get("slow-timeout"));
    let Some(seconds) = allowed(limit) else {
        problems.push(
            "the default profile sets no `slow-timeout` table with a period and `terminate-after`"
                .to_owned(),
        );
        return problems;
    };
    let overrides = default
        .and_then(|profile| profile.get("overrides"))
        .and_then(toml::Value::as_array);
    for name in LONGER {
        let found = overrides.into_iter().flatten().find(|each| {
            each.get("filter")
                .and_then(toml::Value::as_str)
                .is_some_and(|filter| filter.contains(name))
        });
        match found.and_then(|each| allowed(each.get("slow-timeout"))) {
            Some(longer) if longer > seconds => {}
            _ => problems.push(format!(
                "the override for `{name}` allows no longer than the default {seconds} s"
            )),
        }
    }
    if allowed(profile("mutants").and_then(|profile| profile.get("slow-timeout"))).is_none() {
        problems.push("the mutants profile sets no `slow-timeout` of its own".to_owned());
    }
    problems
}

fn limit_refused(config: &str, problem: &str) -> bool {
    limit_problems(config)
        .iter()
        .any(|each| each.contains(problem))
}

#[test]
fn nextest_toml_as_written_stops_a_hung_test_and_keeps_the_longer_limits() {
    assert_eq!(limit_problems(&nextest().unwrap()), Vec::<String>::new());
}

#[test]
fn a_default_profile_without_a_limit_or_without_terminate_after_is_refused() {
    let written = nextest().unwrap();
    let problem = "the default profile sets no `slow-timeout` table";
    for with in [
        "",
        r#"slow-timeout = "45s""#,
        r#"slow-timeout = { period = "45s" }"#,
    ] {
        let config = edited(&written, DEFAULT_LIMIT, with);
        assert!(limit_refused(&config, problem), "{with:?}");
    }
    assert!(!limit_refused(&written, problem));
}

#[test]
fn a_default_limit_as_long_as_the_kill_test_s_is_refused() {
    let written = nextest().unwrap();
    let problem = "the override for `binary_id(board-cli::kill)` allows no longer";
    let longer = r#"slow-timeout = { period = "60s", terminate-after = 2 }"#;
    assert!(limit_refused(
        &edited(&written, DEFAULT_LIMIT, longer),
        problem
    ));
    assert!(!limit_refused(&written, problem));
}

#[test]
fn a_mutants_profile_without_its_own_limit_is_refused() {
    let written = nextest().unwrap();
    let problem = "the mutants profile sets no `slow-timeout`";
    let own = r#"slow-timeout = { period = "30s", terminate-after = 2 }"#;
    assert!(limit_refused(&edited(&written, own, ""), problem));
    assert!(!limit_refused(&written, problem));
}

#[test]
fn a_credential_warning_override_no_longer_than_the_default_is_refused() {
    let written = nextest().unwrap();
    let problem = "the override for `credential::warned::` allows no longer";
    let own = r"filter = '(package(board-ops) & test(/^put::tests::credential::warned::/)) | (binary_id(board-cli::bin/board) & test(/^tests::credential::warned::/))'";
    let shorter = r#"slow-timeout = { period = "45s", terminate-after = 2 }"#;
    let config = edited(&written, own, "");
    assert!(limit_refused(&config, problem));
    let config = written.replacen(
        &format!("{own}\nslow-timeout = {{ period = \"60s\", terminate-after = 2 }}"),
        &format!("{own}\n{shorter}"),
        1,
    );
    assert_ne!(config, written);
    assert!(limit_refused(&config, problem));
    assert!(!limit_refused(&written, problem));
}

// Temporary: this test hangs on purpose to show the 90 s limit in CI. A
// revert removes it before review.
#[test]
fn a_test_that_waits_on_a_child_that_never_ends_is_stopped_at_the_limit() {
    let status = std::process::Command::new("sleep").arg("3600").status();
    assert!(status.is_ok());
}
