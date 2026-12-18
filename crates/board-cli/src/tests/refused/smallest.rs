//! A refusal of a record or an input the caller wrote, to a put or a
//! `board plugin run`, prints, after its fault lines, the smallest input
//! its schema admits; a refusal of a plugin's output prints none.

use board_scenario::Item;
use serde_json::{Value, json};

use super::listed::{THREE, jobs, run};

/// The smallest `lr/job/v1` record, as a refusal prints it.
const SMALLEST_JOB: &str = r#"  smallest input: {"$type":"lr/job/v1","status":"open","title":"<What the job is, in a line.>"}"#;

#[test]
fn a_strict_put_prints_the_smallest_input_after_its_fault_lines() {
    let scenario = jobs();
    let (code, _, stderr) = run(&scenario, &["put", "--strict", "/jobs/a"], THREE);
    assert_eq!(code, 1, "{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 7, "{stderr}");
    assert_eq!(
        lines[0],
        "error: the record for /jobs/a fails its schema in 3 places:"
    );
    assert_eq!(lines[4], SMALLEST_JOB, "{stderr}");
    assert!(lines[5].starts_with("  help:  "), "{stderr}");
    // The printed input, with its placeholder filled in, is admitted.
    let printed: Value = serde_json::from_str(&lines[4]["  smallest input: ".len()..]).unwrap();
    let mut filled = printed;
    filled["title"] = json!("Ship it");
    let (code, _, stderr) = run(
        &scenario,
        &["put", "--strict", "/jobs/a"],
        &filled.to_string(),
    );
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn a_put_refused_after_its_drops_prints_the_dropped_note_on_its_own_line_before_the_smallest_input()
{
    let scenario = jobs();
    let config = json!({"$type": "board/config/v2", "refuse": [{"code": "board::record::invalid", "paths": ["jobs/*"]}]});
    scenario.write(".board/board.json", Item::File(&config.to_string()));
    let record = r#"{"$type": "lr/job/v1", "title": 42, "status": "open", "extra": 1}"#;
    let (code, _, stderr) = run(&scenario, &["put", "/jobs/a"], record);
    assert_eq!(code, 1, "{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines[..3],
        [
            "error: the record for /jobs/a fails its schema at \"/title\": 42 is an integer; give a string: What the job is, in a line.",
            "  before the check, board put dropped /extra, which its type does not name",
            SMALLEST_JOB,
        ],
        "{stderr}"
    );
    // The one-line message of JSON ends with the smallest input, after the note.
    let (_, stdout, _) = run(&scenario, &["--json", "put", "/jobs/a"], record);
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    let message = document["message"].as_str().unwrap();
    assert!(
        message.ends_with(&format!(
            "; before the check, board put dropped /extra, which its type does not name; {}",
            SMALLEST_JOB.trim_start()
        )),
        "{message}"
    );
}

/// The smallest input of the `jobs` plugin's `go` capability, as a
/// refusal of its input prints it.
const SMALLEST_GO: &str =
    r#"  smallest input: {"status":"open","title":"<What the job is, in a line.>"}"#;

#[test]
fn a_plugin_runs_refused_input_prints_the_smallest_input_after_its_fault_lines() {
    let scenario = jobs();
    let input = r#"{"title": 42, "status": "doing", "priority": 1}"#;
    let arguments = |input: &str| {
        [
            "plugin",
            "run",
            "--name",
            "jobs",
            "--capability",
            "go",
            "--input",
        ]
        .into_iter()
        .map(str::to_owned)
        .chain([input.to_owned()])
        .collect::<Vec<String>>()
    };
    let refused = arguments(input);
    let refused: Vec<&str> = refused.iter().map(String::as_str).collect();
    let (code, _, stderr) = run(&scenario, &refused, "");
    assert_eq!(code, 1, "{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines[4], SMALLEST_GO, "{stderr}");
    // The one-line message of JSON ends with the smallest input.
    let mut json = vec!["--json"];
    json.extend(&refused);
    let (_, stdout, _) = run(&scenario, &json, "");
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    let message = document["message"].as_str().unwrap();
    assert!(
        message.ends_with(&format!("; {}", SMALLEST_GO.trim_start())),
        "{message}"
    );
    // The printed input, with its placeholder filled in, is admitted.
    let mut filled: Value = serde_json::from_str(&lines[4]["  smallest input: ".len()..]).unwrap();
    filled["title"] = json!("Ship it");
    let admitted = arguments(&filled.to_string());
    let admitted: Vec<&str> = admitted.iter().map(String::as_str).collect();
    let (code, _, stderr) = run(&scenario, &admitted, "");
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn a_plugin_whose_output_its_own_schema_refuses_prints_no_smallest_input() {
    let scenario = jobs();
    let plugin = json!({
        "$type": "board/plugin/v1",
        "summary": "Return the input.",
        "capabilities": [{
            "name": "go",
            "description": "Return the input.",
            "input": {"type": "object"},
            "output": {"type": "object", "required": ["done"], "properties": {"done": {"type": "boolean"}}},
            "read_only": true,
        }],
        "writes": [],
    });
    scenario
        .write("plugins/echo/plugin.json", Item::File(&plugin.to_string()))
        .write(
            "plugins/echo/main.star",
            Item::File("def go(input):\n    return input\n"),
        )
        .identified();
    let (code, _, stderr) = run(
        &scenario,
        &[
            "plugin",
            "run",
            "--name",
            "echo",
            "--capability",
            "go",
            "--input",
            "{}",
        ],
        "",
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("output"), "{stderr}");
    assert!(!stderr.contains("smallest input"), "{stderr}");
}
