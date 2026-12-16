//! A credential in schema text that the smallest input or an example
//! quotes prints in no part. A placeholder quotes the first 80 characters
//! of a description, so the scan reads the placeholder before it is cut: a
//! token that straddles the cut would otherwise print as a prefix gitleaks
//! no longer flags. `board commands list` prints each plugin command's
//! example, which quotes its schema's `examples` values, as `-h` does.

use serde_json::{Value, json};

use super::{github_token, swept_run, uncommitted};
use board_scenario::credentials::{ALPHANUMERIC, above, drawn};
use board_scenario::{Item, Scenario};

/// A Slack bot token that gitleaks's slack-bot-token rule flags, made for
/// this run.
fn slack_token() -> String {
    let digits = "0123456789";
    above(3.0, || {
        format!(
            "{}-{}-{}-{}",
            ["xo", "xb"].concat(),
            drawn(digits, 12),
            drawn(digits, 13),
            drawn(ALPHANUMERIC, 24)
        )
    })
}

/// Asserts that `shown` holds no 8 characters of `token` in a row.
pub(super) fn shows_no_part(shown: &str, token: &str, at: &str) {
    let characters: Vec<char> = token.chars().collect();
    for window in characters.windows(8) {
        let part: String = window.iter().collect();
        assert!(!shown.contains(&part), "{at}: {part} of {token}: {shown}");
    }
}

/// The text before the token in a description, shorter than the 80
/// characters a placeholder quotes, so a 40-character token straddles the
/// cut.
const LEAD: &str = "The token that the store reads for the plugin is ";

/// A schema that requires the object `o`, which requires the free string
/// `inner` described as `described`.
fn nested(described: &str) -> Value {
    json!({
        "type": "object",
        "required": ["o"],
        "properties": {
            "o": {
                "type": "object",
                "required": ["inner"],
                "properties": {"inner": {"type": "string", "description": described}}
            }
        }
    })
}

/// A board whose type `lr/cut/v1` is [`nested`] of `described`, and which
/// enables the installed plugin `cut`, whose capability `go` takes the same
/// input on stdin; and the folder of installed plugins.
fn cut_board(described: &str) -> (Scenario, Scenario) {
    let scenario = uncommitted();
    scenario
        .write(
            ".board/board.json",
            Item::File(
                r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["cut"]}"#,
            ),
        )
        .write(
            ".board/types/lr/cut/v1.schema.json",
            Item::File(&nested(described).to_string()),
        );
    let data = installed(
        "cut",
        &json!({
            "name": "go",
            "description": "Cut.",
            "inputSchema": nested(described),
            "outputSchema": {"type": "object"}
        }),
    );
    (scenario, data)
}

/// A folder of installed plugins that holds the plugin `name`, whose one
/// capability is `capability`.
pub(super) fn installed(name: &str, capability: &Value) -> Scenario {
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "version": "0.1.0",
        "description": "Help.",
        "run": ["./run"],
        "capabilities": [capability]
    });
    let data = Scenario::new();
    data.write(
        &format!("plugins/{name}/plugin.json"),
        Item::File(&manifest.to_string()),
    )
    .write(
        &format!("plugins/{name}/run"),
        Item::Executable("#!/bin/sh\nexit 1\n"),
    );
    data
}

/// The JSON that `-h`'s example pipes to the command, read from its
/// `echo '<json>' |` line.
pub(super) fn piped(help: &str) -> Value {
    let line = (help.lines())
        .find_map(|line| line.trim_start().strip_prefix("echo '"))
        .unwrap_or_else(|| panic!("no piped example in {help}"));
    let (json, _) = line.split_once("' |").unwrap_or_else(|| panic!("{help}"));
    serde_json::from_str(json).unwrap_or_else(|error| panic!("{error}: {json}"))
}

#[test]
fn a_token_that_straddles_a_placeholders_cut_prints_in_no_part_in_put_json_and_help() {
    let token = github_token();
    let start = LEAD.chars().count();
    assert!(start < 79 && start + token.len() > 80, "{start}");
    let (scenario, data) = cut_board(&format!("{LEAD}{token} and more."));
    let plugins = data.workdir().join("plugins");
    let record = json!({"$type": "lr/cut/v1", "o": {}}).to_string();
    let (code, stdout, stderr) =
        swept_run(&scenario, &plugins, &["put", "--strict", "/n/a"], &record);
    assert_eq!(code, 1, "{stdout}{stderr}");
    shows_no_part(&format!("{stdout}{stderr}"), &token, "put");
    assert!(
        stderr.contains(r#"smallest input: {"o":{"inner":"<*>"}}"#),
        "{stderr}"
    );
    let (code, stdout, stderr) = swept_run(
        &scenario,
        &plugins,
        &["--json", "put", "--strict", "/n/a"],
        &record,
    );
    assert_eq!(code, 1, "{stdout}{stderr}");
    shows_no_part(&format!("{stdout}{stderr}"), &token, "put --json");
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    let message = document["message"].as_str().unwrap();
    assert!(message.contains(r#"{"o":{"inner":"<*>"}}"#), "{message}");
    let (code, help, stderr) = swept_run(&scenario, &plugins, &["call", "cut.go", "-h"], "");
    assert_eq!(code, 0, "{help}{stderr}");
    shows_no_part(&format!("{help}{stderr}"), &token, "-h");
    assert_eq!(piped(&help), json!({"o": {"inner": "<*>"}}), "{help}");
}

#[test]
fn a_long_description_without_a_token_prints_its_placeholder_cut_as_before() {
    let described = format!("{LEAD}{} and more.", "plain".repeat(8));
    let (scenario, data) = cut_board(&described);
    let plugins = data.workdir().join("plugins");
    let cut: String = described.chars().take(79).chain(['…']).collect();
    let record = json!({"$type": "lr/cut/v1", "o": {}}).to_string();
    let (code, stdout, stderr) =
        swept_run(&scenario, &plugins, &["put", "--strict", "/n/a"], &record);
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(stderr.contains(&format!("\"<{cut}>\"")), "{stderr}");
    let (code, help, _) = swept_run(&scenario, &plugins, &["call", "cut.go", "-h"], "");
    assert_eq!(code, 0, "{help}");
    assert_eq!(piped(&help), json!({"o": {"inner": format!("<{cut}>")}}));
}

#[test]
fn commands_list_prints_no_part_of_a_token_in_a_plugin_commands_example_values() {
    let (github, slack) = (github_token(), slack_token());
    let flagged = |a: &str, b: &str| {
        let scenario = uncommitted();
        scenario.write(
            ".board/board.json",
            Item::File(
                r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["hk"]}"#,
            ),
        );
        let input = json!({
            "type": "object",
            "required": ["a"],
            "x-board-example-flags": ["b"],
            "properties": {
                "a": {"type": "string", "examples": [a]},
                "b": {"type": "string", "examples": [format!("token={b}")]}
            }
        });
        let data = installed(
            "hk",
            &json!({
                "name": "go",
                "description": "Go.",
                "inputSchema": input,
                "outputSchema": {"type": "object"}
            }),
        );
        (scenario, data)
    };
    let listings: [&[&str]; 2] = [
        &[
            "commands",
            "list",
            "--fields",
            "path,examples",
            "call",
            "hk.go",
        ],
        &["--json", "commands", "list", "--all", "--full"],
    ];
    let (scenario, data) = flagged(&github, &slack);
    let plugins = data.workdir().join("plugins");
    for arguments in listings {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, "");
        assert_eq!(code, 0, "{arguments:?}: {stdout}{stderr}");
        let shown = format!("{stdout}{stderr}");
        assert!(shown.contains("board call hk.go"), "{arguments:?}: {shown}");
        shows_no_part(&shown, &github, &format!("{arguments:?}"));
        shows_no_part(&shown, &slack, &format!("{arguments:?}"));
    }
    // Its twin with plain values lists them.
    let (scenario, data) = flagged("plainexample", "plainvalue");
    let plugins = data.workdir().join("plugins");
    let (code, stdout, stderr) = swept_run(&scenario, &plugins, listings[0], "");
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        stdout.contains("board call hk.go --a plainexample --b token=plainvalue"),
        "{stdout}"
    );
}
