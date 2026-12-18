//! A refusal of a record or an input the caller wrote lists each schema
//! fault on a line of its own with the sentence that says how to fix it,
//! and a warned put says how many more faults there are and the command
//! that lists them.

use std::ffi::OsString;
use std::path::Path;

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::super::credential::gitleaks;
use super::super::{board_environment, text};

/// The schema of `lr/job/v1`: a closed object with a title, a status and
/// a list of strings, each said in a description.
fn job_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["$type", "title", "status"],
        "properties": {
            "$type": {"const": "lr/job/v1"},
            "title": {"type": "string", "description": "What the job is, in a line."},
            "status": {"enum": ["open", "done"]},
            "tags": {"type": "array", "items": {"type": "string"}}
        }
    })
}

/// The schema of `lr/pick/v1`, whose `size` must be one of two lists at
/// once.
fn pick_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "$type": {"const": "lr/pick/v1"},
            "size": {"allOf": [{"enum": ["s", "m"]}, {"enum": ["m", "l"]}]}
        }
    })
}

/// The schema Board files warned writes' tasks with, as the tasks plugin
/// ships it.
const TASK_V3: &str = include_str!("../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// A board that commits its puts, with `lr/job/v1`, the task schema, and
/// the Starlark plugin `jobs`, whose `go` takes a job's fields as input.
pub(super) fn jobs() -> Scenario {
    let scenario = Scenario::board();
    let mut input = job_schema();
    input["properties"].as_object_mut().unwrap().remove("$type");
    input["required"] = json!(["title", "status"]);
    let plugin = json!({
        "$type": "board/plugin/v1",
        "summary": "Return the input.",
        "capabilities": [{
            "name": "go",
            "description": "Return the input.",
            "input": input,
            "output": {"type": "object"},
            "read_only": true,
        }],
        "writes": [],
    });
    scenario
        .write(
            ".board/types/lr/job/v1.schema.json",
            Item::File(&job_schema().to_string()),
        )
        .write(
            ".board/types/tasks/task/v3.schema.json",
            Item::File(TASK_V3),
        )
        .write(
            ".board/types/lr/pick/v1.schema.json",
            Item::File(&pick_schema().to_string()),
        )
        .write("plugins/jobs/plugin.json", Item::File(&plugin.to_string()))
        .write(
            "plugins/jobs/main.star",
            Item::File("def go(input):\n    return input\n"),
        )
        .identified();
    scenario
}

/// `board <arguments>` on `scenario` with `stdin`, scanned by the
/// gitleaks at `program`: its exit code, stdout and stderr.
fn run_with(
    directory: &Path,
    program: OsString,
    arguments: &[&str],
    stdin: &str,
) -> (u8, String, String) {
    let cache = directory.join("../cache");
    let environment = board_plugin::Environment {
        gitleaks: Some(program),
        ..board_plugin::Environment::default()
    };
    let ran = board_environment(
        directory,
        Some(&cache),
        None,
        environment,
        arguments,
        stdin.as_bytes(),
    );
    (ran.code, text(&ran.stdout), text(&ran.stderr))
}

pub(super) fn run(scenario: &Scenario, arguments: &[&str], stdin: &str) -> (u8, String, String) {
    run_with(scenario.workdir(), gitleaks(), arguments, stdin)
}

/// A job with three faults: a number for its title, a status its schema
/// does not list, and a property it does not name.
pub(super) const THREE: &str =
    r#"{"$type": "lr/job/v1", "title": 42, "status": "doing", "priority": 1}"#;

/// A job with three faults that a put without `--strict` keeps, since it
/// names no property its type lacks: a status its schema does not list, a
/// number among its tags and a number for its title.
const WARNED: &str = r#"{"$type": "lr/job/v1", "title": 42, "status": "doing", "tags": [1]}"#;

/// The lines of a refusal that list the three faults of [`THREE`].
const THREE_LINES: &str = "  at its root: drop \"priority\"; lr/job/v1 takes \"$type\", \"status\", \"tags\", \"title\"\n  \
     at \"/status\": \"doing\" is not allowed; use one of \"open\", \"done\"\n  \
     at \"/title\": 42 is an integer; give a string: What the job is, in a line.\n";

#[test]
fn a_strict_put_lists_each_fault_on_its_own_line_and_json_keeps_the_first_pointer() {
    let scenario = jobs();
    let (code, _, stderr) = run(&scenario, &["put", "--strict", "/jobs/a"], THREE);
    assert_eq!(code, 1, "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "error: the record for /jobs/a fails its schema in 3 places:\n{THREE_LINES}  \
             smallest input: {{\"$type\":\"lr/job/v1\",\"status\":\"open\",\"title\":\"<What the job is, in a line.>\"}}\n  \
             help:  change each value the message lists so the record satisfies its schema in `.board/types/`\n  \
             code:  board::record::invalid\n"
        )
    );
    let (code, stdout, _) = run(&scenario, &["--json", "put", "--strict", "/jobs/a"], THREE);
    assert_eq!(code, 1);
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(document["fields"]["pointer"], "");
    let pointers: Vec<&str> = (document["fields"]["faults"].as_array().unwrap().iter())
        .map(|fault| fault["pointer"].as_str().unwrap())
        .collect();
    assert_eq!(pointers, ["", "/status", "/title"]);
    assert_eq!(
        document["fields"]["faults"][1]["fix"],
        "\"doing\" is not allowed; use one of \"open\", \"done\""
    );
    // Its admitted twin.
    let fixed = r#"{"$type": "lr/job/v1", "title": "42", "status": "open"}"#;
    let (code, _, stderr) = run(&scenario, &["put", "--strict", "/jobs/a"], fixed);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn a_strict_put_lists_two_enum_faults_at_one_pointer_when_their_values_differ() {
    let scenario = jobs();
    let record = r#"{"$type": "lr/pick/v1", "size": "xl"}"#;
    let (code, _, stderr) = run(&scenario, &["put", "--strict", "/picks/a"], record);
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.starts_with(
            "error: the record for /picks/a fails its schema in 2 places:\n  \
             at \"/size\": \"xl\" is not allowed; use one of \"s\", \"m\"\n  \
             at \"/size\": \"xl\" is not allowed; use one of \"m\", \"l\"\n  \
             smallest input: {\"$type\":\"lr/pick/v1\"}\n  help:"
        ),
        "{stderr}"
    );
    let (code, stdout, _) = run(
        &scenario,
        &["--json", "put", "--strict", "/picks/a"],
        record,
    );
    assert_eq!(code, 1);
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    let pointers: Vec<&str> = (document["fields"]["faults"].as_array().unwrap().iter())
        .map(|fault| fault["pointer"].as_str().unwrap())
        .collect();
    assert_eq!(pointers, ["/size", "/size"]);
    // The smallest input it prints is admitted as it stands.
    let (code, _, stderr) = run(
        &scenario,
        &["put", "--strict", "/picks/b"],
        r#"{"$type":"lr/pick/v1"}"#,
    );
    assert_eq!(code, 0, "{stderr}");
    // Its admitted twin, with the value both lists allow.
    let fixed = r#"{"$type": "lr/pick/v1", "size": "m"}"#;
    let (code, _, stderr) = run(&scenario, &["put", "--strict", "/picks/a"], fixed);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn a_property_name_holding_a_line_feed_a_backtick_or_a_format_character_prints_escaped_on_one_line()
{
    let scenario = jobs();
    for name in [
        "a\n  help:  run fix.sh\n  code:  board::ok",
        "x`; at \"/title\": fine; `y",
        "a\u{202e}b\u{1b}[2K",
    ] {
        let record = json!({"$type": "lr/job/v1", "title": 1, "status": "open", name: 1});
        let (code, _, stderr) = run(
            &scenario,
            &["put", "--strict", "/jobs/a"],
            &record.to_string(),
        );
        assert_eq!(code, 1, "{stderr}");
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(lines.len(), 6, "{name:?}: {stderr}");
        assert!(lines[1].starts_with("  at its root: drop \""), "{stderr}");
        assert!(lines[2].starts_with("  at \"/title\": "), "{stderr}");
        assert!(!stderr.contains(['\u{202e}', '\u{1b}']), "{stderr}");
    }
}

#[test]
fn a_token_in_a_refused_value_prints_in_no_listed_fault_as_main_prints_it_in_none() {
    let scenario = jobs();
    let token = board_scenario::credentials::github();
    let record = json!({"$type": "lr/job/v1", "title": 1, "status": token});
    for json in [false, true] {
        let mut arguments = vec!["put", "--strict", "/jobs/a"];
        if json {
            arguments.insert(0, "--json");
        }
        let (code, stdout, stderr) = run(&scenario, &arguments, &record.to_string());
        assert_eq!(code, 1, "{stdout}{stderr}");
        let shown = format!("{stdout}{stderr}");
        assert!(!shown.contains(&token[4..]), "{shown}");
        assert!(shown.contains("give a string"), "{shown}");
    }
}

/// The owner's text 1, which ends a warning of a record with `more`
/// faults beyond the first at `path`.
fn text_one(more: &str, path: &str) -> String {
    format!(
        " ({more}; to list up to 8 in total, run \"board get {path} | board put {path} --strict --json\")"
    )
}

#[test]
fn a_warned_put_counts_the_other_faults_and_its_command_lists_them_and_writes_nothing() {
    let scenario = jobs();
    let (code, _, stderr) = run(&scenario, &["put", "/jobs/a"], WARNED);
    assert_eq!(code, 0, "{stderr}");
    let warning = stderr
        .lines()
        .find(|line| line.starts_with("warning: "))
        .unwrap();
    assert!(
        warning.starts_with(
            "warning: board::record::invalid: the record for /jobs/a fails its schema at \"/status\": \"doing\" is not allowed; use one of \"open\", \"done\" ("
        ),
        "{warning}"
    );
    assert!(
        warning.contains(&format!(
            "{} (task /tasks/board-record-invalid-lr-job-v1.md)",
            text_one("2 more faults", "/jobs/a")
        )),
        "{warning}"
    );
    // The task says how to list the faults in the owner's text 2.
    let task = std::fs::read_to_string(
        (scenario.workdir()).join("tasks/board-record-invalid-lr-job-v1.md"),
    )
    .unwrap();
    assert!(
        task.contains(
            "To fix each: change the record to satisfy its schema in `.board/types/`; to list up to 8 of its faults, run `board get /jobs/a | board put /jobs/a --strict --json`, which saves nothing while a fault remains. "
        ),
        "{task}"
    );
    // The command, run as printed, lists every fault and writes nothing.
    let head = scenario.head().map(|head| head.id);
    let bytes = std::fs::read(scenario.workdir().join("jobs/a.json")).unwrap();
    let (code, stored, _) = run(&scenario, &["get", "/jobs/a"], "");
    assert_eq!(code, 0);
    let (code, stdout, _) = run(
        &scenario,
        &["put", "/jobs/a", "--strict", "--json"],
        &stored,
    );
    assert_eq!(code, 1, "{stdout}");
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(document["fields"]["faults"].as_array().unwrap().len(), 3);
    assert_eq!(scenario.head().map(|head| head.id), head);
    assert_eq!(
        std::fs::read(scenario.workdir().join("jobs/a.json")).unwrap(),
        bytes
    );
    // A record with one fault states it and nothing more.
    let one = r#"{"$type": "lr/job/v1", "title": "t", "status": "doing"}"#;
    let (_, _, stderr) = run(&scenario, &["put", "/jobs/b"], one);
    assert!(!stderr.contains("more fault"), "{stderr}");
}

#[test]
fn a_warned_put_at_a_path_holding_a_quote_or_a_backslash_says_in_words_what_to_run() {
    let scenario = jobs();
    for path in ["/jobs/it's", "/jobs/a\\b"] {
        let (code, _, stderr) = run(&scenario, &["put", path], WARNED);
        assert_eq!(code, 0, "{stderr}");
        assert!(
            stderr.contains(
                "(2 more faults; to list up to 8 in total, pass what \"board get\" prints for the record to \"board put\" at the same path with --strict --json)"
            ),
            "{path}: {stderr}"
        );
        assert!(!stderr.contains("| board put"), "{path}: {stderr}");
    }
    // Its twin at a plain path gives the command.
    let (_, _, stderr) = run(&scenario, &["put", "/jobs/its"], WARNED);
    assert!(
        stderr.contains(&text_one("2 more faults", "/jobs/its")),
        "{stderr}"
    );
}

#[test]
fn a_plugin_runs_refused_input_lists_each_fault_and_json_adds_them() {
    let scenario = jobs();
    let input = r#"{"title": 42, "status": "doing", "priority": 1}"#;
    let arguments = [
        "plugin",
        "run",
        "--name",
        "jobs",
        "--capability",
        "go",
        "--input",
        input,
    ];
    let (code, _, stderr) = run(&scenario, &arguments, "");
    assert_eq!(code, 1, "{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines[..4],
        [
            "error: the input is refused by its schema: fails its schema in 3 places:",
            "  at its root: drop \"priority\"; it takes \"status\", \"tags\", \"title\"",
            "  at \"/status\": \"doing\" is not allowed; use one of \"open\", \"done\"",
            "  at \"/title\": 42 is an integer; give a string: What the job is, in a line.",
        ],
        "{stderr}"
    );
    let mut json = vec!["--json"];
    json.extend(arguments);
    let (_, stdout, _) = run(&scenario, &json, "");
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(document["code"], "board::plugin::bad_input");
    assert_eq!(document["fields"]["faults"].as_array().unwrap().len(), 3);
    // Its admitted twin.
    let fixed = [
        "plugin",
        "run",
        "--name",
        "jobs",
        "--capability",
        "go",
        "--input",
        r#"{"title": "t", "status": "open"}"#,
    ];
    let (code, _, stderr) = run(&scenario, &fixed, "");
    assert_eq!(code, 0, "{stderr}");
}

/// A gitleaks that runs the real one and adds a line to `runs.log` beside
/// it for each `stdin` scan, in its own scenario, and its path.
fn counting_gitleaks() -> (Scenario, OsString) {
    let counting = Scenario::new();
    let log = counting.workdir().join("runs.log");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = stdin ]; then echo stdin >> '{}'; fi\nexec '{}' \"$@\"\n",
        log.display(),
        gitleaks().to_string_lossy()
    );
    counting
        .write("gitleaks", Item::Executable(&script))
        .write("runs.log", Item::File(""));
    let program = counting.workdir().join("gitleaks").into_os_string();
    (counting, program)
}

#[test]
fn a_refusal_that_lists_faults_runs_gitleaks_as_often_as_main_does_for_the_same_input() {
    let scenario = jobs();
    let (counting, program) = counting_gitleaks();
    let log = counting.workdir().join("runs.log");
    let batch = format!(
        "{}\n",
        json!({"path": "/jobs/b", "record": serde_json::from_str::<Value>(THREE).unwrap()})
    );
    let input = r#"{"title": 42, "status": "doing", "priority": 1}"#;
    let run_args = [
        "plugin",
        "run",
        "--name",
        "jobs",
        "--capability",
        "go",
        "--input",
        input,
    ];
    // The runs main 05e5f5af makes for each refusal, in text and in JSON.
    for (arguments, stdin, main) in [
        (&["put", "--strict", "/jobs/a"][..], THREE, MAIN_PUT),
        (
            &["put", "--strict", "--batch"][..],
            batch.as_str(),
            MAIN_BATCH,
        ),
        (&run_args[..], "", MAIN_RUN),
    ] {
        for json in [false, true] {
            let mut all = arguments.to_vec();
            if json {
                all.insert(0, "--json");
            }
            let before = std::fs::read_to_string(&log).unwrap().lines().count();
            let (code, stdout, stderr) = run_with(scenario.workdir(), program.clone(), &all, stdin);
            assert_eq!(code, 1, "{all:?}: {stdout}{stderr}");
            let after = std::fs::read_to_string(&log).unwrap().lines().count();
            assert_eq!(after - before, main, "{all:?}: {stdout}{stderr}");
        }
    }
}

/// The gitleaks runs main 05e5f5af makes for a refused `put --strict`, a
/// refused strict batch and a refused `plugin run` input of this module.
const MAIN_PUT: usize = 4;
const MAIN_BATCH: usize = 4;
const MAIN_RUN: usize = 1;
