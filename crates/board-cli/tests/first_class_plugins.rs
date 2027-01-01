//! End-to-end CLI tests for first-class user-global and board-local Starlark
//! folder plugins, minimal manifests, 3-layer precedence, security boundaries,
//! and a real complex plugin (`projects`) running purely as a user-global plugin.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::ffi::OsString;
use std::path::Path;

use board_cli::{RunContext, Traced, report::Output, run_traced};
use board_ops::{BuiltIn, PLUGINS_DIR_VARIABLE};
use board_plugin::Environment;
use board_scenario::Scenario;
use serde_json::{Value, json};

fn write_file(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn run_cli(start: &Path, built_in: BuiltIn, env: Environment, args: &[&str]) -> Output {
    let context = RunContext {
        start: start.to_path_buf(),
        home: None,
        cache: None,
        plugins: None,
        boards: None,
        environment: Environment {
            path: Some("/usr/bin:/bin".into()),
            ..env
        },
        terminal: true,
        shows_person: false,
        built_in,
    };
    let command_line = std::iter::once("board")
        .chain(args.iter().copied())
        .map(OsString::from);
    let mut stdin: &[u8] = b"";
    run_traced(command_line, &context, &mut stdin, &mut Traced::default())
}

fn json_out(output: &Output) -> Value {
    assert_eq!(
        output.code,
        0,
        "expected exit 0, got {}; stdout={}\nstderr={}",
        output.code,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn env_plugins_dir(dir: &Path) -> Environment {
    Environment {
        inherited: [(
            OsString::from(PLUGINS_DIR_VARIABLE),
            dir.as_os_str().to_owned(),
        )]
        .into_iter()
        .collect(),
        ..Environment::default()
    }
}

#[test]
fn minimal_five_line_board_local_plugin_runs_via_alias_call_and_help() {
    let scenario = Scenario::board();
    let dir = scenario.workdir().join("plugins/my-view");
    write_file(
        &dir.join("plugin.json"),
        r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "my-view",
  "capabilities": [{"name": "summary"}]
}"#,
    );
    write_file(
        &dir.join("helper.star"),
        "def label():\n    return \"hi\"\n",
    );
    write_file(
        &dir.join("main.star"),
        "load(\"helper.star\", \"label\")\ndef summary(input):\n    return {\"tag\": label()}\n",
    );

    // Direct alias: `board my-view summary --json` (no .board/board.json edit needed).
    let alias_out = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        Environment::default(),
        &["my-view", "summary", "--json"],
    ));
    assert_eq!(alias_out["data"]["output"], json!({"tag": "hi"}));

    // Explicit call: `board call my-view.summary --json`.
    let call_out = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        Environment::default(),
        &["call", "my-view.summary", "--json"],
    ));
    assert_eq!(call_out["data"]["output"], json!({"tag": "hi"}));

    // Help: `board my-view -h` and `board -h` include `my-view`.
    let help = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        Environment::default(),
        &["my-view", "-h"],
    );
    assert_eq!(help.code, 0);
    assert!(String::from_utf8_lossy(&help.stdout).contains("summary"));

    let root_help = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        Environment::default(),
        &["-h"],
    );
    assert_eq!(root_help.code, 0);
    assert!(String::from_utf8_lossy(&root_help.stdout).contains("my-view"));

    // `board check` exits 0 with 0 degraded entries on a board with a board-local plugin!
    let checked = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        Environment::default(),
        &["check", "--json"],
    ));
    assert_eq!(checked["data"], json!([]));

    // A lone `plugin.json` without `main.star` remains degraded in `board check`.
    write_file(
        &scenario.workdir().join("plugins/lone/plugin.json"),
        r#"{"$type": "board/plugin-manifest/v1", "name": "lone", "capabilities": [{"name": "x"}]}"#,
    );
    let check_lone = run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        Environment::default(),
        &["check", "--json"],
    );
    assert_eq!(check_lone.code, 1);
    let lone_json: Value = serde_json::from_slice(&check_lone.stdout).unwrap();
    assert_eq!(lone_json["data"][0]["path"], "plugins/lone/plugin.json");
    assert_eq!(lone_json["data"][0]["code"], "board::plugin::bad_manifest");
}

#[test]
fn user_global_plugin_via_xdg_and_board_plugins_dir_with_flags_programs_and_override() {
    let scenario = Scenario::board();
    scenario.identified();
    let xdg = tempfile::tempdir().unwrap();
    let dir = xdg.path().join("board/plugins/lint");
    write_file(
        &dir.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "lint",
            "description": "User-global override of lint.",
            "capabilities": [{
                "name": "ping",
                "description": "Ping with a flag.",
                "inputSchema": {
                    "type": "object",
                    "properties": {"who": {"type": "string"}}
                }
            }],
            "programs": {
                "echo": {"program": "echo", "args": ["ok-prog"]}
            }
        })
        .to_string(),
    );
    write_file(
        &dir.join("main.star"),
        "def ping(input):\n    out, _ = board.run(programs.echo)\n    return {\"who\": input.get(\"who\", \"anon\"), \"prog\": out[\"stdout\"].strip()}\n",
    );

    let xdg_env = Environment {
        config: Some(xdg.path().as_os_str().to_owned()),
        ..Environment::default()
    };

    // Enable user-global `lint` (overriding built-in `lint`).
    let enable = run_cli(
        scenario.workdir(),
        board_plugins::BUILT_IN,
        xdg_env.clone(),
        &["plugin", "enable", "lint", "--json"],
    );
    assert_eq!(
        enable.code,
        0,
        "{}",
        String::from_utf8_lossy(&enable.stderr)
    );

    // Call via alias with grafted CLI flag `--who alice`!
    let called = json_out(&run_cli(
        scenario.workdir(),
        board_plugins::BUILT_IN,
        xdg_env.clone(),
        &["lint", "ping", "--who", "alice", "--json"],
    ));
    assert_eq!(
        called["data"]["output"],
        json!({"who": "alice", "prog": "ok-prog"})
    );

    // BOARD_PLUGINS_DIR="" disables user-global plugins even when XDG_CONFIG_HOME is set.
    let disabled_env = Environment {
        config: Some(xdg.path().as_os_str().to_owned()),
        inherited: [(OsString::from(PLUGINS_DIR_VARIABLE), OsString::from(""))]
            .into_iter()
            .collect(),
        ..Environment::default()
    };
    let refused = run_cli(
        scenario.workdir(),
        board_plugins::BUILT_IN,
        disabled_env,
        &["lint", "ping", "--json"],
    );
    assert_ne!(refused.code, 0);

    // Board-local override beats BOTH user-global and built-in, and refuses `programs`.
    let bl = scenario.workdir().join("plugins/lint");
    write_file(
        &bl.join("plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "lint",
            "capabilities": [{"name": "ping"}],
            "programs": {"echo": {"program": "echo", "args": ["bad"]}}
        })
        .to_string(),
    );
    write_file(&bl.join("main.star"), "def ping(input):\n    return {}\n");
    let refused = run_cli(
        scenario.workdir(),
        board_plugins::BUILT_IN,
        xdg_env,
        &["lint", "ping", "--json"],
    );
    assert_ne!(refused.code, 0);
    let failure: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(failure["code"], "board::plugin::bad_manifest");
}

#[test]
fn real_projects_plugin_runs_end_to_end_as_user_global_plugin() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src_projects = repo_root.join("plugins/projects");
    let user_dir = tempfile::tempdir().unwrap();
    copy_dir_all(&src_projects, &user_dir.path().join("projects"));

    let scenario = Scenario::board();
    scenario.identified();
    let env = env_plugins_dir(user_dir.path());

    // List plugins with ZERO built-ins: `projects` appears from user-global dir.
    let listed = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        env.clone(),
        &["plugin", "list", "--json"],
    ));
    let names: Vec<&str> = listed["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert!(names.contains(&"projects"), "listed: {names:?}");

    // Enable `projects`: writes `projects/project/v1.schema.json` to `.board/types/`.
    json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        env.clone(),
        &["plugin", "enable", "projects", "--json"],
    ));
    assert!(
        scenario
            .workdir()
            .join(".board/types/projects/project/v1.schema.json")
            .is_file()
    );

    // Create a project via `board projects new` (with grafted flags + sibling .star modules).
    let created = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        env.clone(),
        &[
            "projects",
            "new",
            "--name",
            "demo",
            "--title",
            "Demo project",
            "--json",
        ],
    ));
    assert_eq!(created["data"]["output"]["path"], "/projects/demo.md");

    // List projects via `board projects list`.
    let projects = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        env.clone(),
        &["projects", "list", "--json"],
    ));
    let rows = projects["data"]["output"]["projects"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], "demo");

    // `board check` runs `projects`'s check capability cleanly!
    let checked = json_out(&run_cli(
        scenario.workdir(),
        BuiltIn::default(),
        env,
        &["check", "--json"],
    ));
    assert_eq!(checked["data"], json!([]));
}

#[test]
fn board_locate_exposes_mounted_commit_and_null_in_worktree() {
    let mounted = Scenario::board();
    mounted.write_and_commit("README.md", "# Mounted\n", "add readme");
    let commit = String::from_utf8(
        std::process::Command::new("git")
            .args([
                "-C",
                &mounted.workdir().to_string_lossy(),
                "rev-parse",
                "HEAD",
            ])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let commit = commit.trim().to_owned();

    let root = Scenario::board();
    root.identified();
    root.write_and_commit(
        "repos/mounted.json",
        &json!({
            "$type": "board/mount/v1",
            "repo": mounted.workdir().to_string_lossy(),
            "commit": commit,
        })
        .to_string(),
        "mount repo",
    );
    root.write_and_commit("notes/local.md", "# Local\n", "add local");

    let user_dir = tempfile::tempdir().unwrap();
    write_file(
        &user_dir.path().join("probe/plugin.json"),
        &json!({
            "$type": "board/plugin-manifest/v1",
            "name": "probe",
            "capabilities": [{"name": "run"}]
        })
        .to_string(),
    );
    write_file(
        &user_dir.path().join("probe/main.star"),
        concat!(
            "def run(_):\n",
            "    local_loc, _ = board.locate('/notes/local.md')\n",
            "    mount_loc, _ = board.locate('/repos/mounted/README.md')\n",
            "    missing_loc, _ = board.locate('/repos/mounted/_', missing = True)\n",
            "    return {\n",
            "        'local_commit': local_loc['commit'],\n",
            "        'mount_commit': mount_loc['commit'],\n",
            "        'missing_commit': missing_loc['commit'],\n",
            "    }\n",
        ),
    );

    let env = env_plugins_dir(user_dir.path());
    json_out(&run_cli(
        root.workdir(),
        BuiltIn::default(),
        env.clone(),
        &["plugin", "enable", "probe", "--json"],
    ));
    let out = json_out(&run_cli(
        root.workdir(),
        BuiltIn::default(),
        env,
        &["probe", "run", "--json"],
    ));
    assert_eq!(out["data"]["output"]["local_commit"], Value::Null);
    assert_eq!(out["data"]["output"]["mount_commit"], json!(commit));
    assert_eq!(out["data"]["output"]["missing_commit"], json!(commit));
}
