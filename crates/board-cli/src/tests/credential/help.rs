//! `-h` and `--help` of a plugin command exit 0, so the scan of a failed
//! run's output never reads them. The example line and the stdin example
//! quote schema text, an `examples` value and a `const`, so the help
//! passes them through the credential scan before it prints them.

use serde_json::{Value, json};

use super::{aws_key, random, swept_run, uncommitted};
use board_scenario::{Item, Scenario};

/// A board that enables the installed plugin `helped`, whose capability
/// `flagged` requires one flag whose first `examples` value is `example`,
/// and whose capability `piped` requires an object, which goes on stdin,
/// and a `const` of `fixed`; and the folder of installed plugins.
fn helped_board(example: &str, fixed: &str) -> (Scenario, Scenario) {
    let scenario = uncommitted();
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["helped"]}"#,
        ),
    );
    let flagged = json!({
        "type": "object",
        "required": ["key"],
        "properties": {"key": {"type": "string", "examples": [example]}}
    });
    let piped = json!({
        "type": "object",
        "required": ["o", "k"],
        "properties": {"o": {"type": "object"}, "k": {"const": fixed}}
    });
    let capability = |name: &str, input: &Value| {
        json!({
            "name": name,
            "description": "Help.",
            "inputSchema": input,
            "outputSchema": {"type": "object"}
        })
    };
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "helped",
        "version": "0.1.0",
        "description": "Help.",
        "run": ["./run"],
        "capabilities": [capability("flagged", &flagged), capability("piped", &piped)]
    });
    let data = Scenario::new();
    data.write(
        "plugins/helped/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write(
        "plugins/helped/run",
        Item::Executable("#!/bin/sh\nexit 1\n"),
    );
    (scenario, data)
}

#[test]
fn help_of_a_plugin_command_shows_no_key_from_an_example_or_a_const_and_its_twin_shows_the_values()
{
    let (example, fixed) = (aws_key(), aws_key());
    let (scenario, data) = helped_board(&example, &fixed);
    let plugins = data.workdir().join("plugins");
    let help = |arguments: &[&str]| {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, "");
        assert_eq!(code, 0, "{arguments:?}: {stdout}{stderr}");
        stdout
    };
    for flag in ["-h", "--help"] {
        let flagged = help(&["call", "helped.flagged", flag]);
        assert!(
            flagged.contains("board call helped.flagged --key"),
            "{flagged}"
        );
        assert!(!flagged.contains(&example[4..]), "{flag}: {flagged}");
    }
    let piped = help(&["call", "helped.piped", "-h"]);
    assert!(piped.contains("| board call helped.piped"), "{piped}");
    assert!(!piped.contains(&fixed[4..]), "{piped}");
    // Its twin with plain values shows them.
    let (scenario, data) = helped_board("plainexample", "plainfixed");
    let plugins = data.workdir().join("plugins");
    let (_, flagged, _) = swept_run(&scenario, &plugins, &["call", "helped.flagged", "-h"], "");
    assert!(flagged.contains("--key plainexample"), "{flagged}");
    let (_, piped, _) = swept_run(&scenario, &plugins, &["call", "helped.piped", "-h"], "");
    assert!(piped.contains(r#""k":"plainfixed""#), "{piped}");
}

#[test]
fn a_piped_help_example_whose_const_holds_a_key_is_still_json_with_the_key_as_a_star() {
    let fixed = aws_key();
    let (scenario, data) = helped_board("plainexample", &fixed);
    let plugins = data.workdir().join("plugins");
    let (code, help, stderr) = swept_run(&scenario, &plugins, &["call", "helped.piped", "-h"], "");
    assert_eq!(code, 0, "{help}{stderr}");
    assert!(!help.contains(&fixed[4..]), "{help}");
    let line = (help.lines())
        .find_map(|line| line.trim_start().strip_prefix("echo '"))
        .unwrap_or_else(|| panic!("no piped example in {help}"));
    let (piped, _) = line.split_once("' |").unwrap_or_else(|| panic!("{help}"));
    let piped: Value =
        serde_json::from_str(piped).unwrap_or_else(|error| panic!("{error}: {help}"));
    assert_eq!(piped, json!({"o": {}, "k": "*"}), "{help}");
}

/// Every spelling of help that clap reads, the ones Board names and those
/// it does not, such as `-hh` and `-h=x`.
const HELP_SPELLINGS: [&str; 7] = ["-h", "--help", "-hh", "-h=x", "-hhh", "-h=", "-hhelp"];

#[test]
fn every_spelling_of_help_shows_no_key_from_an_example_and_its_twin_shows_the_value() {
    let tail = random(
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
        24,
    );
    let example = format!("{}_live_{tail}", ["s", "k"].concat());
    let (scenario, data) = helped_board(&example, "plainfixed");
    let plugins = data.workdir().join("plugins");
    for flag in HELP_SPELLINGS {
        let arguments = ["call", "helped.flagged", flag];
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, &arguments, "");
        assert_eq!(code, 0, "{flag}: {stdout}{stderr}");
        assert!(
            stdout.contains("board call helped.flagged --key"),
            "{flag}: {stdout}"
        );
        assert!(!stdout.contains(&tail), "{flag}: {stdout}");
        assert!(!stderr.contains(&tail), "{flag}: {stderr}");
    }
    let (scenario, data) = helped_board("plainexample", "plainfixed");
    let plugins = data.workdir().join("plugins");
    for flag in HELP_SPELLINGS {
        let arguments = ["call", "helped.flagged", flag];
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, &arguments, "");
        assert_eq!(code, 0, "{flag}: {stdout}{stderr}");
        assert!(stdout.contains("--key plainexample"), "{flag}: {stdout}");
    }
}
