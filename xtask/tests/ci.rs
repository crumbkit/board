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

use std::path::{Path, PathBuf};

/// The job whose names the ruleset requires.
const GATE: &str = "test";

/// The names the ruleset requires, in order.
const REQUIRED: &[&str] = &["test (1/3)", "test (2/3)", "test (3/3)"];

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
    let Some(shard) = key(gate, "needs") else {
        problems.push(format!("the `{GATE}` job needs no shard job"));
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
    let workflow = edited(&ci().unwrap(), "needs: test-shard", "");
    assert!(refused(&workflow, "needs no shard job"));
    assert!(!refused(&ci().unwrap(), "needs no shard job"));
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
    let workflow = inserted(
        &ci().unwrap(),
        "needs: test-shard",
        "    continue-on-error: true",
    );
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

/// What is wrong with the `compliance` job's condition, which skips the job
/// when release.yml calls this workflow by testing `github.workflow`. A
/// called workflow's `github.workflow` is its caller's name, so the test
/// must name this workflow's own `name:`; a renamed workflow would
/// otherwise skip the job in every run and leave the compliance page with
/// no report, with nothing red to say why.
fn compliance_problems(workflow: &str) -> Vec<String> {
    let jobs = jobs(workflow);
    let Some((_, lines)) = jobs.iter().find(|(name, _)| name == "compliance") else {
        return vec!["there is no `compliance` job".to_owned()];
    };
    let Some(name) = workflow_name(workflow) else {
        return vec!["the workflow has no `name:`".to_owned()];
    };
    let condition = key(lines, "if").unwrap_or_default();
    let expected = format!("github.workflow == '{name}'");
    if condition.contains(&expected) {
        Vec::new()
    } else {
        vec![format!(
            "the `compliance` job's `if:` does not test `{expected}`, the workflow's own name"
        )]
    }
}

#[test]
fn ci_yml_as_written_has_a_compliance_job_whose_condition_names_the_workflow() {
    assert_eq!(compliance_problems(&ci().unwrap()), Vec::<String>::new());
}

#[test]
fn a_renamed_workflow_is_refused_and_ci_yml_with_its_own_name_is_admitted() {
    let workflow = edited(&ci().unwrap(), "name: ci", "name: checks");
    assert!(
        compliance_problems(&workflow)
            .iter()
            .any(|problem| problem.contains("github.workflow == 'checks'"))
    );
    assert_eq!(compliance_problems(&ci().unwrap()), Vec::<String>::new());
}

/// The `uses:` of trew's reusable compliance workflow at its release v0.5.0,
/// which judges a word limit such as REPO-1 and reads the profile of each
/// rule from a `trew/index/v3` index.
const TREW_V0_5_0: &str = "crumbkit/trew/.github/workflows/compliance.yml@725528da81a527b19b0bca7a61ceaf28d1b570da # v0.5.0";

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
    if key(standards, "uses") != Some(TREW_V0_5_0) {
        problems.push(format!("the `standards` job does not call `{TREW_V0_5_0}`"));
    }
    if !standards.iter().any(|line| line.trim() == "gate: true") {
        problems.push("the `standards` job does not set `gate: true`".to_owned());
    }
    if job("compliance").and_then(|lines| key(lines, "uses")) != Some(TREW_V0_5_0) {
        problems.push(format!(
            "the `compliance` job does not call `{TREW_V0_5_0}`, the commit the `standards` job calls"
        ));
    }
    problems
}

#[test]
fn ci_yml_as_written_gates_each_pull_request_with_trew_v0_4_0() {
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
