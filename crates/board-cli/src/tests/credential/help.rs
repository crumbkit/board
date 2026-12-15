//! `-h` and `--help` of a plugin command exit 0, so the scan of a failed
//! run's output never reads them. The example line and the stdin example
//! quote schema text, an `examples` value and a `const`, so the help
//! passes them through the credential scan before it prints them.

use serde_json::{Value, json};

use super::{aws_key, swept_run, uncommitted};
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
