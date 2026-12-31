//! A command that succeeds prints each warning with every span gitleaks
//! finds a credential in shown as `*`, as Board 0.2.0 shows it in the
//! refusal the same command gave: a plugin call's schema warnings, on
//! stderr and in `--json`'s `warnings`.

use std::ffi::OsString;
use std::path::Path;

use board_model::BINARY_NAME;
use board_scenario::credentials::gitlab_trigger;
use board_scenario::{Item, Scenario};

use super::super::{Ran, built_in_plugins, context_in, run, stub_plugin, text};
use super::gitleaks;

fn run_built_in(
    directory: &Path,
    built_in: board_ops::BuiltIn,
    environment: board_plugin::Environment,
    arguments: &[&str],
    stdin: &[u8],
) -> board_cli::report::Output {
    let context = board_cli::RunContext {
        cache: Some(directory.join("../cache")),
        built_in,
        environment,
        ..context_in(directory)
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &stdin[..], &mut Ran::default())
}

/// A board whose HEAD enables a built-in plugin named `name` that ships
/// `<name>/n/v1` and offers `hi`.
fn enabling(name: &str, check: bool) -> (Scenario, board_ops::BuiltIn) {
    let board = Scenario::board();
    let config = format!(r#"{{"$type": "board/config/v1", "plugins": ["{name}"]}}"#);
    board.write(".board/board.json", Item::File(&config));
    board.commit(&[(".board/board.json", config.as_str())]);
    board.identified();
    let mut manifest: serde_json::Value = serde_json::json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "version": "0.1.0",
        "description": "",
        "types": [format!("{name}/n/v1")],
        "capabilities": [{
            "name": "hi",
            "description": "",
            "inputSchema": {"type": "object"},
            "outputSchema": {"type": "object"},
        }],
    });
    if check {
        manifest["capabilities"][0]["annotations"] = serde_json::json!({"readOnlyHint": true});
        manifest["check"] = serde_json::json!({"capability": "hi", "codes": {}, "types": []});
    }
    let ty = format!("{name}/n/v1");
    let output = if check {
        serde_json::json!({"findings": []})
    } else {
        serde_json::json!({})
    };
    let plugin = stub_plugin(
        &manifest.to_string(),
        &[(ty.as_str(), r#"{"type": "object"}"#)],
        move |_, _, _| Ok(output.clone()),
    );
    (board, built_in_plugins(vec![plugin]))
}

#[test]
fn a_plugin_calls_schema_warnings_show_a_credential_in_the_plugins_name_as_board_0_2_0_shows_it() {
    let name = gitlab_trigger();
    let (board, built_in) = enabling(&name, false);
    let schema = format!(".board/types/{name}/n/v1.schema.json");
    let target = format!("{name}.hi");
    // A schema stamped by a newer release is kept on call and warns.
    board.write(
        &schema,
        Item::File(r#"{"type": "array", "x-board-release": "99.0.0"}"#),
    );
    let code = "board::plugin::schema_newer";
    for arguments in [&["call", &target][..], &["--json", "call", &target][..]] {
        let environment = board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            path: Some(OsString::from("/usr/bin:/bin")),
            ..board_plugin::Environment::default()
        };
        let ran = run_built_in(board.workdir(), built_in, environment, arguments, b"{}");
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, 0, "{code} {arguments:?}: {stdout}{stderr}");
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

#[test]
fn a_check_s_schema_warning_shows_a_credential_in_the_plugins_name_as_a_star() {
    let name = gitlab_trigger();
    let (board, built_in) = enabling(&name, true);
    for arguments in [&["check"][..], &["--json", "check"][..]] {
        let environment = board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            path: Some(OsString::from("/usr/bin:/bin")),
            ..board_plugin::Environment::default()
        };
        let ran = run_built_in(board.workdir(), built_in, environment, arguments, b"");
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, 1, "{stdout}{stderr}");
        assert!(
            stdout.contains("board::plugin::schema_missing")
                && stdout.contains(".board/types/*n/v1.schema.json")
                && !stdout.contains(&name)
                && !stderr.contains(&name),
            "{stdout}{stderr}"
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
        "description": "", "needs": ["{name}"]}}"#
    );
    let built_in = built_in_plugins(vec![stub_plugin(&manifest, &[], |_, _, _| {
        Ok(serde_json::json!({}))
    })]);
    for arguments in [&["plugin", "list"][..], &["--json", "plugin", "list"][..]] {
        let environment = board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            ..board_plugin::Environment::default()
        };
        let ran = run_built_in(board.workdir(), built_in, environment, arguments, b"");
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
