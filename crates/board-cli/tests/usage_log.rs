//! Each run of the real `board` appends one line to its usage log
//! (docs/architecture/usage-log.md). Every run here has a scratch HOME and
//! `XDG_STATE_HOME`, so no test writes the developer's own log.
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "only the real board process writes its usage log, at exit or on a signal"
)]

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

/// A value no line may hold, typed into paths, flag values, `-C`, query
/// text and stdin.
const PLANTED: &str = "s3cr3t-PLANTED";

/// A board enabling the process plugin `chores`, whose `due` and `wait`
/// capabilities take a string flag `before`, and a data directory that
/// holds the plugin, a scratch home and a scratch state directory.
struct Fixture {
    board: Scenario,
    data: Scenario,
}

impl Fixture {
    fn new() -> Self {
        let board = Scenario::new();
        board.write(
            ".board/board.json",
            Item::File(&json!({"$type": "board/config/v1", "plugins": ["chores"]}).to_string()),
        );
        let data = Scenario::new();
        let capability = |name: &str| {
            json!({
                "name": name,
                "description": "",
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {"before": {"type": "string"}}
                },
                "outputSchema": {"type": "object"}
            })
        };
        let manifest = json!({
            "$type": "board/plugin-manifest/v1",
            "name": "chores",
            "version": "1.0.0",
            "description": "",
            "run": ["sh", "./run"],
            "capabilities": [capability("due"), capability("wait")]
        });
        // `wait` writes its pid and sleeps until it is stopped.
        let script = r#"#!/bin/sh
request=$(cat)
case $request in
  *'"capability": "wait"'*) sh -c 'echo $$ > program.pid; exec sleep 60' ;;
esac
printf '%s' '{"$type": "board/call-result/v1", "output": {}}'
"#;
        data.write(
            "board/plugins/chores/plugin.json",
            Item::File(&manifest.to_string()),
        )
        .write("board/plugins/chores/run", Item::File(script))
        .write("home/.keep", Item::File(""));
        Self { board, data }
    }

    fn state(&self) -> PathBuf {
        self.data.workdir().join("state")
    }

    /// `board` with `arguments`, run in the board with an environment that
    /// holds only scratch directories, `extra` and PATH.
    fn command(&self, arguments: &[&str], extra: &[(&str, &Path)]) -> Command {
        let binary = Path::new(env!("CARGO_BIN_EXE_board"));
        let path = format!("{}:/usr/bin:/bin", binary.parent().unwrap().display());
        let mut command = Command::new(binary);
        command
            .args(arguments)
            .current_dir(self.board.workdir())
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.data.workdir().join("home"))
            .env("XDG_DATA_HOME", self.data.workdir())
            .env("XDG_CACHE_HOME", self.data.workdir().join("cache"))
            .env("XDG_CONFIG_HOME", self.data.workdir().join("config"))
            .env("XDG_STATE_HOME", self.state())
            .env("GIT_CONFIG_NOSYSTEM", "1");
        for (name, value) in extra {
            command.env(name, value);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Runs `board` with `arguments`, `extra` variables and `input` on stdin.
    fn run(&self, arguments: &[&str], extra: &[(&str, &Path)], input: &str) -> Output {
        let mut child = self.command(arguments, extra).spawn().unwrap();
        // A closed pipe only means board exited before it read stdin.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    /// The lines of the usage log, none when there is no log.
    fn lines(&self) -> Vec<Value> {
        lines(&self.state())
    }
}

/// The lines of the usage log under the state directory `state`.
fn lines(state: &Path) -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(state.join("board/usage.jsonl")) else {
        return Vec::new();
    };
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The one line of the log, failing with the output when there is not one.
fn only(fixture: &Fixture, output: &Output) -> Value {
    let lines = fixture.lines();
    assert_eq!(
        lines.len(),
        1,
        "{lines:?}; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    lines.into_iter().next().unwrap()
}

#[test]
fn a_run_writes_one_line_with_its_command_ms_caller_and_exit() {
    let fixture = Fixture::new();
    let agent = Path::new("claude-code");
    let output = fixture.run(&["ls", "/"], &[("AGENT", agent)], "");
    assert!(output.status.success(), "{output:?}");
    let line = only(&fixture, &output);
    assert_eq!(line["schema"], "board/usage/v1");
    assert_eq!(line["tool"], "board");
    assert_eq!(line["command"], "ls");
    assert!(line["ms"].is_u64(), "{line}");
    assert_eq!(line["caller"], "claude-code");
    assert_eq!(line["exit"], 0);
    assert!(line["run"].is_string(), "{line}");
}

#[test]
fn board_call_records_the_capability_below_call() {
    let fixture = Fixture::new();
    let output = fixture.run(&["call", "chores.due", "--before", "x"], &[], "");
    assert!(output.status.success(), "{output:?}");
    let line = only(&fixture, &output);
    assert_eq!(line["command"], "call chores.due");
    assert_eq!(line["flags"], json!(["--before"]));
    assert_eq!(line.get("alias"), None, "{line}");
    assert_eq!(line["exit"], 0);
}

#[test]
fn the_short_form_records_the_same_command_marked_alias() {
    let fixture = Fixture::new();
    let output = fixture.run(&["chores", "due", "--before", "x"], &[], "");
    assert!(output.status.success(), "{output:?}");
    let line = only(&fixture, &output);
    assert_eq!(line["command"], "call chores.due");
    assert_eq!(line["alias"], true);
    assert_eq!(line["exit"], 0);
}

#[test]
fn a_failed_run_records_exit_1_and_its_code() {
    let fixture = Fixture::new();
    let output = fixture.run(&["get", "/missing.json", "--json"], &[], "");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    let line = only(&fixture, &output);
    assert_eq!(line["command"], "get");
    assert_eq!(line["exit"], 1);
    assert_eq!(line["code"], printed["failures"][0]["code"], "{line}");
}

#[test]
fn a_refused_command_line_records_exit_2_and_board_cli_usage() {
    let fixture = Fixture::new();
    let output = fixture.run(&["ls", "--no-such-flag"], &[], "");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let line = only(&fixture, &output);
    assert_eq!(line["exit"], 2);
    assert_eq!(line["code"], "board::cli::usage", "{line}");
}

#[test]
fn no_line_holds_a_value_the_caller_typed() {
    let fixture = Fixture::new();
    let elsewhere = fixture.data.workdir().join(PLANTED);
    std::fs::create_dir_all(elsewhere.join(".board")).unwrap();
    std::fs::write(
        elsewhere.join(".board/board.json"),
        r#"{"$type": "board/config/v1"}"#,
    )
    .unwrap();
    let elsewhere = elsewhere.to_str().unwrap();
    let path = format!("/{PLANTED}.json");
    let record = format!(r#"{{"$type": "lr/note/v1", "text": "{PLANTED}"}}"#);
    let runs: [(&[&str], &str); 6] = [
        (&["ls", &format!("/{PLANTED}")], ""),
        (&["-C", elsewhere, "ls", "/"], ""),
        (&["search", PLANTED], ""),
        (&["call", "chores.due", "--before", PLANTED], ""),
        (&["put", &path, "--json"], &record),
        (&["get", &path], ""),
    ];
    for (arguments, input) in runs {
        fixture.run(arguments, &[], input);
    }
    let text = std::fs::read_to_string(fixture.state().join("board/usage.jsonl")).unwrap();
    assert_eq!(text.lines().count(), runs.len(), "{text}");
    assert!(!text.contains("s3cr3t"), "{text}");
    assert!(!text.contains("PLANTED"), "{text}");
    let scratch = fixture.data.workdir().to_str().unwrap();
    assert!(!text.contains(scratch), "{text}");
}

/// The pid that `chores.wait` wrote, once the whole line is there. It fails
/// if `board` exits first.
fn written_pid(path: &Path, board: &mut Child) -> String {
    loop {
        let exited = board.try_wait().unwrap();
        if let Ok(text) = std::fs::read_to_string(path)
            && text.ends_with('\n')
        {
            return text.trim().to_owned();
        }
        if let Some(status) = exited {
            let mut stderr = String::new();
            let _ = board.stderr.take().unwrap().read_to_string(&mut stderr);
            panic!("board exited with {status} before the plugin wrote a pid: {stderr}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_run_ended_by_sigterm_writes_an_interrupted_line() {
    let fixture = Fixture::new();
    let mut child = fixture
        .command(&["call", "chores.wait"], &[])
        .process_group(0)
        .spawn()
        .unwrap();
    drop(child.stdin.take());
    let pid = fixture
        .data
        .workdir()
        .join("board/plugins/chores/program.pid");
    written_pid(&pid, &mut child);
    let killed = Command::new("kill")
        .args(["-s", "TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.signal(), Some(15), "{output:?}");
    let line = only(&fixture, &output);
    assert_eq!(line["command"], "call chores.wait");
    assert_eq!(line["interrupted"], true, "{line}");
}

/// `command` run by `nohup`, which starts it with SIGHUP ignored, with the
/// same arguments, directory and environment.
fn under_nohup(command: &Command) -> Command {
    let mut nohup = Command::new("nohup");
    nohup
        .arg(command.get_program())
        .args(command.get_args())
        .current_dir(command.get_current_dir().unwrap())
        .env_clear()
        .envs(
            command
                .get_envs()
                .map(|(name, value)| (name, value.unwrap())),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    nohup
}

/// Sends SIGHUP to `board call chores.wait` once the plugin runs. When
/// board is still running 300 ms later, it stops the plugin so the call
/// finishes. It returns board's output.
fn hang_up_during_a_call(fixture: &Fixture, mut command: Command) -> Output {
    let mut child = command.process_group(0).spawn().unwrap();
    drop(child.stdin.take());
    let pid = fixture
        .data
        .workdir()
        .join("board/plugins/chores/program.pid");
    let program = written_pid(&pid, &mut child);
    let hung_up = Command::new("kill")
        .args(["-s", "HUP", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(hung_up.success());
    std::thread::sleep(Duration::from_millis(300));
    if child.try_wait().unwrap().is_none() {
        let stopped = Command::new("kill")
            .args(["-s", "TERM", &program])
            .status()
            .unwrap();
        assert!(stopped.success());
    }
    child.wait_with_output().unwrap()
}

#[test]
fn a_run_started_under_nohup_survives_sighup_and_writes_its_line() {
    // The twin: without nohup, SIGHUP ends board and its line says so.
    let plain = Fixture::new();
    let command = plain.command(&["call", "chores.wait"], &[]);
    let output = hang_up_during_a_call(&plain, command);
    assert_eq!(output.status.signal(), Some(1), "{output:?}");
    assert_eq!(only(&plain, &output)["interrupted"], true);

    let fixture = Fixture::new();
    let command = under_nohup(&fixture.command(&["call", "chores.wait"], &[]));
    let output = hang_up_during_a_call(&fixture, command);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let line = only(&fixture, &output);
    assert_eq!(line["command"], "call chores.wait");
    assert_eq!(line["exit"], 0, "{line}");
    assert_eq!(line.get("interrupted"), None, "{line}");
}

#[test]
fn an_unwritable_state_directory_changes_neither_output_nor_exit() {
    let writable = Fixture::new();
    let wrote = writable.run(&["ls", "/"], &[], "");
    assert_eq!(writable.lines().len(), 1, "{wrote:?}");

    let unwritable = Fixture::new();
    std::fs::create_dir_all(unwritable.state()).unwrap();
    std::fs::set_permissions(unwritable.state(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let refused = unwritable.run(&["ls", "/"], &[], "");
    std::fs::set_permissions(unwritable.state(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!unwritable.state().join("board").exists());
    assert_eq!(refused.status.code(), wrote.status.code());
    assert_eq!(refused.stdout, wrote.stdout);
    assert_eq!(refused.stderr, wrote.stderr);
}

#[test]
fn a_run_with_crumbkit_usage_log_off_writes_no_line_and_creates_no_state_directory() {
    // The same run with the log on writes a line, so the run below would
    // show one if the switch did nothing.
    let on = Fixture::new();
    let output = on.run(&["ls", "/"], &[("CRUMBKIT_USAGE_LOG", Path::new("on"))], "");
    assert_eq!(on.lines().len(), 1, "{output:?}");

    let off = Fixture::new();
    let output = off.run(
        &["ls", "/"],
        &[("CRUMBKIT_USAGE_LOG", Path::new("off"))],
        "",
    );
    assert!(output.status.success(), "{output:?}");
    assert!(!off.state().exists(), "{:?}", off.lines());
}
