//! A command that succeeds prints each warning with every span gitleaks
//! finds a credential in shown as `*`, as Board 0.2.0 shows it in the
//! refusal the same command gave: a plugin call's schema warnings, on
//! stderr and in `--json`'s `warnings`.

use std::ffi::OsString;

use board_scenario::credentials::gitlab_trigger;
use board_scenario::{Item, Scenario};

use super::super::{board_environment, text};
use super::gitleaks;

/// A board whose HEAD enables a plugin named `name`, installed in the
/// plugins directory of the second scenario, which ships `<name>/n/v1`
/// and offers `hi`.
fn enabling(name: &str) -> (Scenario, Scenario) {
    let board = Scenario::board();
    let config = format!(r#"{{"$type": "board/config/v1", "plugins": ["{name}"]}}"#);
    board.write(".board/board.json", Item::File(&config));
    board.commit(&[(".board/board.json", config.as_str())]);
    board.identified();
    let manifest = format!(
        r#"{{"$type": "board/plugin-manifest/v1", "name": "{name}", "version": "0.1.0",
        "description": "", "run": ["sh", "./run"], "types": ["{name}/n/v1"],
        "capabilities": [{{"name": "hi", "description": "",
        "inputSchema": {{"type": "object"}}, "outputSchema": {{"type": "object"}}}}]}}"#
    );
    let data = Scenario::new();
    data.write(&format!("plugins/{name}/plugin.json"), Item::File(&manifest))
        .write(
            &format!("plugins/{name}/types/{name}/n/v1.schema.json"),
            Item::File(r#"{"type": "object"}"#),
        )
        .write(
            &format!("plugins/{name}/run"),
            Item::File(
                "#!/bin/sh\ncat > /dev/null\nprintf '%s' '{\"$type\": \"board/call-result/v1\", \"output\": {}}'\n",
            ),
        );
    (board, data)
}

#[test]
fn a_plugin_calls_schema_warnings_show_a_credential_in_the_plugins_name_as_board_0_2_0_shows_it() {
    let name = gitlab_trigger();
    let (board, data) = enabling(&name);
    let schema = format!(".board/types/{name}/n/v1.schema.json");
    let target = format!("{name}.hi");
    // The board lacks the schema, then holds a different copy.
    for (code, held) in [
        ("board::plugin::schema_missing", None),
        (
            "board::plugin::schema_differs",
            Some(r#"{"type": "array"}"#),
        ),
    ] {
        if let Some(held) = held {
            board.write(&schema, Item::File(held));
        }
        for arguments in [&["call", &target][..], &["--json", "call", &target][..]] {
            let environment = board_plugin::Environment {
                gitleaks: Some(gitleaks()),
                path: Some(OsString::from("/usr/bin:/bin")),
                ..board_plugin::Environment::default()
            };
            let ran = board_environment(
                board.workdir(),
                Some(&board.workdir().join("../cache")),
                Some(&data.workdir().join("plugins")),
                environment,
                arguments,
                b"{}",
            );
            let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
            assert_eq!(ran.code, 0, "{code} {arguments:?}: {stdout}{stderr}");
            // The report names the plugin it called, as a call of a plugin
            // whose schemas the board holds does; its warnings do not.
            let warned = if arguments[0] == "--json" {
                let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
                report["data"]["warnings"].to_string()
            } else {
                stderr.clone()
            };
            assert!(
                !warned.contains(&name) && !stderr.contains(&name),
                "{code} {arguments:?}: {stdout}{stderr}"
            );
            // Board 0.2.0 refused the same call naming the plugin `*`, its
            // type `*n/v1` and the schema `.board/types/*n/v1.schema.json`.
            for shown in [
                code,
                "the *plugin",
                " *n/v1 ",
                " .board/types/*n/v1.schema.json",
            ] {
                assert!(
                    warned.contains(shown),
                    "{code} {arguments:?} {shown}: {stdout}{stderr}"
                );
            }
        }
    }
}

#[test]
fn a_check_s_schema_warning_shows_a_credential_in_the_plugins_name_as_a_star() {
    let name = gitlab_trigger();
    let (board, data) = enabling(&name);
    let at = format!("plugins/{name}/plugin.json");
    let read = std::fs::read(data.workdir().join(&at)).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_slice(&read).unwrap();
    manifest["capabilities"][0]["annotations"] = serde_json::json!({"readOnlyHint": true});
    manifest["check"] = serde_json::json!({"capability": "hi", "codes": {}, "types": []});
    data.write(&at, Item::File(&manifest.to_string())).write(
        &format!("plugins/{name}/run"),
        Item::File(
            "#!/bin/sh\ncat > /dev/null\nprintf '%s' '{\"$type\": \"board/call-result/v1\", \"output\": {\"findings\": []}}'\n",
        ),
    );
    for arguments in [&["check"][..], &["--json", "check"][..]] {
        let environment = board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            path: Some(OsString::from("/usr/bin:/bin")),
            ..board_plugin::Environment::default()
        };
        let ran = board_environment(
            board.workdir(),
            Some(&board.workdir().join("../cache")),
            Some(&data.workdir().join("plugins")),
            environment,
            arguments,
            b"",
        );
        let stderr = text(&ran.stderr);
        assert_eq!(ran.code, 0, "{}{stderr}", text(&ran.stdout));
        assert!(
            stderr.contains("warning: board::plugin::schema_missing: the board has no *")
                && !stderr.contains(&name),
            "{stderr}"
        );
    }
}

#[test]
fn a_needs_missing_warning_of_plugin_list_shows_a_credential_in_the_needed_plugins_name_as_a_star()
{
    let name = gitlab_trigger();
    let board = Scenario::board();
    let config = r#"{"$type": "board/config/v1", "plugins": ["journal"]}"#;
    board.write(".board/board.json", Item::File(config));
    board.commit(&[(".board/board.json", config)]);
    let manifest = format!(
        r#"{{"$type": "board/plugin-manifest/v1", "name": "journal", "version": "0.1.0",
        "description": "", "run": ["./run"], "needs": ["{name}"]}}"#
    );
    let data = Scenario::new();
    data.write("plugins/journal/plugin.json", Item::File(&manifest));
    for arguments in [&["plugin", "list"][..], &["--json", "plugin", "list"][..]] {
        let environment = board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            ..board_plugin::Environment::default()
        };
        let ran = board_environment(
            board.workdir(),
            Some(&board.workdir().join("../cache")),
            Some(&data.workdir().join("plugins")),
            environment,
            arguments,
            b"",
        );
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, 0, "{arguments:?}: {stdout}{stderr}");
        assert!(
            stderr.contains("warning: board::plugin::needs_missing: journal needs *"),
            "{arguments:?}: {stdout}{stderr}"
        );
        assert!(
            !stdout.contains(&name) && !stderr.contains(&name),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}
