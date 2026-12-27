//! Plugins calling plugins through the real `board` binary
//! (docs/plugins.md, Calling a capability).
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "a nested call needs the real board on the plugin's PATH"
)]

use std::io::{Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

/// Reads the request, keeps it, and leaves the board's root in `$root`.
const PRELUDE: &str = r#"#!/bin/sh
cat > request.json
root=$(sed -n 's/^    "root": "\(.*\)",\{0,1\}$/\1/p' request.json)
"#;

fn manifest(name: &str, capability: &str) -> String {
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "version": "1.0.0",
        "description": "",
        "run": ["./run"],
        "capabilities": [{
            "name": capability,
            "description": "",
            "inputSchema": {"type": "object"},
            "outputSchema": {"type": "object"}
        }]
    })
    .to_string()
}

/// A board enabling `enabled`, and a data directory to install plugins in.
fn fixture(enabled: &[&str]) -> (Scenario, Scenario) {
    let board = Scenario::new();
    board.write(
        ".board/board.json",
        Item::File(&json!({"$type": "board/config/v1", "plugins": enabled}).to_string()),
    );
    (board, Scenario::new())
}

fn install(data: &Scenario, name: &str, capability: &str, script: &str) {
    data.write(
        &format!("board/plugins/{name}/plugin.json"),
        Item::File(&manifest(name, capability)),
    )
    .write(
        &format!("board/plugins/{name}/run"),
        Item::Executable(script),
    );
}

/// Installs `name` like `install`, but runs its script through the system
/// `sh`. macOS scans a new executable the first time it runs, which can
/// outlast a test that waits on the plugin.
fn install_for_sh(data: &Scenario, name: &str, capability: &str, script: &str) {
    let mut manifest: Value = serde_json::from_str(&manifest(name, capability)).unwrap();
    manifest["run"] = json!(["sh", "./run"]);
    data.write(
        &format!("board/plugins/{name}/plugin.json"),
        Item::File(&manifest.to_string()),
    )
    .write(&format!("board/plugins/{name}/run"), Item::File(script));
}

/// Runs the real `board` in `board` with plugins from `data`.
fn board_call(board: &Scenario, data: &Scenario, arguments: &[&str], input: &str) -> Output {
    start(board, data, arguments, input)
        .wait_with_output()
        .unwrap()
}

/// Starts the real `board` in `board` with plugins from `data`, and writes
/// `input` to its stdin. Board leads a new process group, as it does when a
/// shell starts it as a job, so Ctrl-C can be sent to that group.
fn start(board: &Scenario, data: &Scenario, arguments: &[&str], input: &str) -> Child {
    start_with(board, data, arguments, input, &[])
}

/// [`start`] with `variables` added to Board's environment.
fn start_with(
    board: &Scenario,
    data: &Scenario,
    arguments: &[&str],
    input: &str,
    variables: &[(&str, &str)],
) -> Child {
    let binary = Path::new(env!("CARGO_BIN_EXE_board"));
    let path = format!("{}:/usr/bin:/bin", binary.parent().unwrap().display());
    let mut child = Command::new(binary)
        .process_group(0)
        .args(arguments)
        .current_dir(board.workdir())
        .env_clear()
        .env("PATH", path)
        .env("XDG_DATA_HOME", data.workdir())
        .env("XDG_CACHE_HOME", data.workdir().join("cache"))
        .env("XDG_CONFIG_HOME", data.workdir().join("config"))
        .env("XDG_STATE_HOME", data.workdir().join("state"))
        .envs(variables.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child
}

#[test]
fn ctrl_c_on_a_call_stops_every_process_in_the_plugins_group() {
    // A program the plugin waits for, interrupted; then one that ends at
    // once, left alone. Ctrl-C sends SIGINT to the terminal's foreground
    // group, which is Board's group here.
    for (seconds, interrupted) in [(60, true), (0, false)] {
        let (board, data) = fixture(&["sleeper"]);
        install_for_sh(
            &data,
            "sleeper",
            "go",
            &format!(
                "#!/bin/sh\ncat > /dev/null\nsh -c 'echo $$ > program.pid; exec sleep {seconds}'\nprintf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{}}}}'\n"
            ),
        );
        let mut child = start(&board, &data, &["call", "sleeper.go"], "{}");
        let pid = written_pid(
            &data.workdir().join("board/plugins/sleeper/program.pid"),
            &mut child,
        );
        if interrupted {
            tool(&["kill", "-s", "INT", "--", &format!("-{}", child.id())]);
        }
        let output = child.wait_with_output().unwrap();
        if interrupted {
            assert_eq!(output.status.signal(), Some(2), "board stops on SIGINT");
            assert!(ends(&pid), "the program the plugin was waiting for");
        } else {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(printed, json!({}));
        }
    }
}

/// The pid a fixture script wrote to `path`, once the whole line is there.
/// It waits as long as `board` runs, because a loaded machine can take many
/// seconds to start the first `board` of a test run, and fails at once if
/// `board` exits first.
fn written_pid(path: &Path, board: &mut Child) -> String {
    loop {
        // Board's exit is checked first: once it has exited, the plugin has
        // written all it ever will.
        let exited = board.try_wait().unwrap();
        if let Ok(text) = std::fs::read_to_string(path)
            && text.ends_with('\n')
        {
            return text.trim().to_owned();
        }
        if let Some(status) = exited {
            let mut stderr = String::new();
            board
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
            panic!("board exited with {status} before the plugin wrote a pid: {stderr}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the process `pid` has ended within a bounded number of checks.
fn ends(pid: &str) -> bool {
    (0..500).any(|_| {
        let state = tool(&["ps", "-o", "stat=", "-p", pid]);
        // A zombie has ended; it only waits for init to reap it.
        let ended = state.trim().is_empty() || state.trim_start().starts_with('Z');
        if !ended {
            std::thread::sleep(Duration::from_millis(10));
        }
        ended
    })
}

/// The stdout of `command`, which asks about or signals a process.
fn tool(command: &[&str]) -> String {
    let output = Command::new(command[0])
        .args(&command[1..])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn a_plugin_calls_another_by_capability_through_board_call() {
    let (board, data) = fixture(&["chores", "planner"]);
    install(
        &data,
        "chores",
        "due",
        &format!(
            "{PRELUDE}printf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{\"count\": 2}}}}'\n"
        ),
    );
    install(
        &data,
        "planner",
        "plan",
        &format!(
            r#"{PRELUDE}due=$(cd "$root" && echo '{{}}' | board call --capability due) || exit 2
printf '{{"$type": "board/call-result/v1", "output": {{"due": %s}}}}' "$due"
"#
        ),
    );
    let output = board_call(&board, &data, &["call", "planner.plan", "--json"], "{}");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["output"], json!({"due": {"count": 2}}));
}

#[test]
fn a_plugin_sees_a_tools_usage_log_variable_its_manifest_does_not_name_and_no_other() {
    let (board, data) = fixture(&["teller"]);
    install_for_sh(
        &data,
        "teller",
        "tell",
        "cat > /dev/null\nprintf '{\"$type\": \"board/call-result/v1\", \"output\": {\"log\": \"%s\", \"token\": \"%s\"}}' \"${FOO_USAGE_LOG-unset}\" \"${FOO_TOKEN-unset}\"\n",
    );
    let output = start_with(
        &board,
        &data,
        &["call", "teller.tell", "--json"],
        "{}",
        &[("FOO_USAGE_LOG", "off"), ("FOO_TOKEN", "secret")],
    )
    .wait_with_output()
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["data"]["output"],
        json!({"log": "off", "token": "unset"})
    );
}

#[test]
fn a_plugin_calling_itself_is_refused_once_calls_nest_eight_deep() {
    let (board, data) = fixture(&["loop"]);
    install(
        &data,
        "loop",
        "go",
        &format!(
            r#"{PRELUDE}echo "$BOARD_CALL_DEPTH" >> depths.txt
(cd "$root" && echo '{{}}' | board call loop.go --json) > "nested-$BOARD_CALL_DEPTH.json"
exit 3
"#
        ),
    );
    let output = board_call(&board, &data, &["call", "loop.go", "--json"], "{}");
    assert_eq!(output.status.code(), Some(1));
    let plugin = data.workdir().join("board/plugins/loop");
    let depths = std::fs::read_to_string(plugin.join("depths.txt")).unwrap();
    assert_eq!(depths, "1\n2\n3\n4\n5\n6\n7\n8\n");
    let deepest: Value =
        serde_json::from_slice(&std::fs::read(plugin.join("nested-8.json")).unwrap()).unwrap();
    assert_eq!(deepest["code"], "board::plugin::too_deep");
    let shallower: Value =
        serde_json::from_slice(&std::fs::read(plugin.join("nested-7.json")).unwrap()).unwrap();
    assert_eq!(shallower["code"], "board::plugin::failed");
}

/// Installs `chores` offering `due`, whose input is `schema` with `"type":
/// "object"` and `"additionalProperties": false` added. It keeps the request
/// Board sent it in `request.json`.
fn install_due(data: &Scenario, schema: &Value) {
    let mut input = json!({"type": "object", "additionalProperties": false});
    input
        .as_object_mut()
        .unwrap()
        .extend(schema.as_object().unwrap().clone());
    let mut manifest: Value = serde_json::from_str(&manifest("chores", "due")).unwrap();
    manifest["capabilities"][0]["inputSchema"] = input;
    manifest["run"] = json!(["sh", "./run"]);
    let script = format!(
        "{PRELUDE}printf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{}}}}'\n"
    );
    data.write(
        "board/plugins/chores/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write("board/plugins/chores/run", Item::File(&script));
}

/// The input Board sent `chores`.
fn sent(data: &Scenario) -> Value {
    let request = std::fs::read(data.workdir().join("board/plugins/chores/request.json")).unwrap();
    serde_json::from_slice::<Value>(&request).unwrap()["input"].clone()
}

/// What the real `board` printed when run with `arguments` and stdin a pipe
/// that holds `written` and that nobody closes, as an agent's shell or
/// `(echo x; sleep 4) |` can leave it. It must exit within ten seconds, or
/// it is killed and the test fails.
fn left_open(board: &Scenario, data: &Scenario, arguments: &[&str], written: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_board"))
        .args(arguments)
        .current_dir(board.workdir())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("XDG_DATA_HOME", data.workdir())
        .env("XDG_CACHE_HOME", data.workdir().join("cache"))
        .env("XDG_CONFIG_HOME", data.workdir().join("config"))
        .env("XDG_STATE_HOME", data.workdir().join("state"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut open = child.stdin.take().unwrap();
    open.write_all(written.as_bytes()).unwrap();
    for _ in 0..1000 {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    panic!("board {arguments:?} did not answer within ten seconds");
}

#[test]
fn a_capability_whose_inputs_are_all_flags_answers_with_stdin_left_open() {
    let (board, data) = fixture(&["chores"]);
    install_due(
        &data,
        &json!({"properties": {"limit": {"type": "integer"}}}),
    );
    let output = left_open(&board, &data, &["call", "chores.due"], "");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(sent(&data), json!({}));
}

#[test]
fn a_target_nobody_offers_is_refused_with_stdin_left_open_and_the_offered_one_answers() {
    let (board, data) = fixture(&["chores"]);
    install_due(
        &data,
        &json!({"properties": {"limit": {"type": "integer"}}}),
    );
    let typo = left_open(&board, &data, &["--json", "call", "chores.dew"], "");
    assert_eq!(typo.status.code(), Some(1));
    let refused: Value = serde_json::from_slice(&typo.stdout).unwrap();
    assert_eq!(refused["code"], "board::plugin::no_capability");
    let offered = left_open(&board, &data, &["--json", "call", "chores.due"], "");
    assert_eq!(offered.status.code(), Some(0));
}

#[test]
fn a_capability_with_an_input_that_cannot_be_a_flag_reads_stdin() {
    let (board, data) = fixture(&["chores"]);
    let properties = json!({"limit": {"type": "integer"}, "tags": {"type": "array"}});
    install_due(&data, &json!({"properties": properties}));
    let given = board_call(&board, &data, &["call", "chores.due"], r#"{"tags": ["a"]}"#);
    assert!(
        given.status.success(),
        "{}",
        String::from_utf8_lossy(&given.stderr)
    );
    assert_eq!(sent(&data), json!({"tags": ["a"]}));
    let torn = board_call(&board, &data, &["--json", "call", "chores.due"], "{");
    let refused: Value = serde_json::from_slice(&torn.stdout).unwrap();
    assert_eq!(refused["code"], "board::plugin::bad_input");
}

#[test]
fn a_capability_whose_schema_admits_properties_by_pattern_reads_stdin() {
    let (board, data) = fixture(&["chores"]);
    install_due(
        &data,
        &json!({
            "properties": {"limit": {"type": "integer"}},
            "patternProperties": {"^x-": {"type": "integer"}}
        }),
    );
    let given = board_call(&board, &data, &["call", "chores.due"], r#"{"x-a": 1}"#);
    assert!(
        given.status.success(),
        "{}",
        String::from_utf8_lossy(&given.stderr)
    );
    assert_eq!(sent(&data), json!({"x-a": 1}));
}

#[test]
fn bad_input_with_stdin_left_open_is_refused_at_once_with_the_stdin_flag_hint_and_its_stdin_flag_twin_merges()
 {
    let (board, data) = fixture(&["chores"]);
    let properties = json!({"before": {"type": "string"}, "limit": {"type": "integer"}});
    install_due(
        &data,
        &json!({"required": ["before", "limit"], "properties": properties}),
    );
    let arguments = ["--json", "call", "chores.due", "--limit", "3"];
    let recovery = |output: &Output| {
        let refused: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(refused["code"], "board::plugin::bad_input");
        refused["recovery"]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let hint = "Board did not read stdin, because chores.due takes every input as a flag and \
                reads stdin only with --stdin or -; give the input as --before and --limit, or \
                add --stdin to merge a JSON object on stdin with the flags";
    for written in ["", "x\n", r#"{"before": "2026-10-05"}"#] {
        let open = recovery(&left_open(&board, &data, &arguments, written));
        assert!(open.starts_with(hint), "{written:?}: {open}");
    }
    let read = [&arguments[..], &["--stdin"]].concat();
    let merged = board_call(&board, &data, &read, r#"{"before": "2026-10-05"}"#);
    assert!(
        merged.status.success(),
        "{}",
        String::from_utf8_lossy(&merged.stderr)
    );
    assert_eq!(sent(&data), json!({"before": "2026-10-05", "limit": 3}));
}

#[test]
fn a_flagged_call_whose_stdin_holds_a_line_and_stays_open_answers_on_its_flags() {
    let (board, data) = fixture(&["chores"]);
    let properties = json!({"before": {"type": "string"}, "limit": {"type": "integer"}});
    install_due(&data, &json!({"properties": properties}));
    let arguments = ["call", "chores.due", "--limit", "3"];
    let output = left_open(&board, &data, &arguments, "x\n");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(sent(&data), json!({"limit": 3}));
}

#[test]
fn a_call_with_the_stdin_flag_reads_json_written_200_ms_after_it_starts_and_merges_it() {
    let (board, data) = fixture(&["chores"]);
    let properties = json!({"before": {"type": "string"}, "limit": {"type": "integer"}});
    install_due(&data, &json!({"properties": properties}));
    let arguments = ["call", "chores.due", "--limit", "3", "--stdin"];
    let binary = Path::new(env!("CARGO_BIN_EXE_board"));
    let mut child = Command::new(binary)
        .args(arguments)
        .current_dir(board.workdir())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("XDG_DATA_HOME", data.workdir())
        .env("XDG_CACHE_HOME", data.workdir().join("cache"))
        .env("XDG_CONFIG_HOME", data.workdir().join("config"))
        .env("XDG_STATE_HOME", data.workdir().join("state"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut late = child.stdin.take().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    late.write_all(br#"{"before": "2026-10-05", "limit": 9}"#)
        .unwrap();
    drop(late);
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(sent(&data), json!({"before": "2026-10-05", "limit": 3}));
    assert!(
        stderr.contains(
            "note: Board merged stdin's fields before and limit with the flag --limit; \
             --limit replaced stdin's limit"
        ),
        "{stderr}"
    );
}

#[test]
fn a_while_read_loop_that_calls_tasks_add_with_flags_writes_a_task_for_each_line() {
    let (board, data) = fixture(&["tasks"]);
    let config = json!({"$type": "board/config/v1", "commit_on_put": false, "plugins": ["tasks"]});
    board
        .write(".board/board.json", Item::File(&config.to_string()))
        .write("titles", Item::File("loop-a\nloop-b\nloop-c\n"));
    let binary = Path::new(env!("CARGO_BIN_EXE_board"));
    let path = format!("{}:/usr/bin:/bin", binary.parent().unwrap().display());
    let output = Command::new("/bin/sh")
        .arg("-c")
        .arg(
            r#"board plugin enable tasks > /dev/null || exit 1
while read t; do board call tasks.add --repo / --reason r --context /titles --title "$t" || exit 1; done < titles"#,
        )
        .current_dir(board.workdir())
        .env_clear()
        .env("PATH", path)
        .env("XDG_DATA_HOME", data.workdir())
        .env("XDG_CACHE_HOME", data.workdir().join("cache"))
        .env("XDG_CONFIG_HOME", data.workdir().join("config"))
        .env("XDG_STATE_HOME", data.workdir().join("state"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for title in ["loop-a", "loop-b", "loop-c"] {
        let task = board.workdir().join(format!("tasks/{title}.md"));
        assert!(
            task.exists(),
            "{title}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// The lines of the usage log that runs given `data`'s state directory
/// wrote, none when there is no log.
fn usage_lines(data: &Scenario) -> Vec<Value> {
    let log = data.workdir().join("state/board/usage.jsonl");
    let Ok(text) = std::fs::read_to_string(log) else {
        return Vec::new();
    };
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// A board enabling `chores` and `planner`, whose `plan` runs `board call
/// chores.due` and fails when that call fails.
fn nested_fixture() -> (Scenario, Scenario) {
    let (board, data) = fixture(&["chores", "planner"]);
    install(
        &data,
        "chores",
        "due",
        &format!(
            "{PRELUDE}printf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{}}}}'\n"
        ),
    );
    install(
        &data,
        "planner",
        "plan",
        &format!(
            r#"{PRELUDE}(cd "$root" && board call chores.due < /dev/null > /dev/null) || exit 2
printf '%s' '{{"$type": "board/call-result/v1", "output": {{}}}}'
"#
        ),
    );
    (board, data)
}

#[test]
fn a_nested_board_call_names_the_outer_run_as_its_parent() {
    let (board, data) = nested_fixture();
    let output = board_call(&board, &data, &["call", "planner.plan"], "{}");
    assert!(output.status.success(), "{output:?}");
    let lines = usage_lines(&data);
    let [inner, outer] = lines.as_slice() else {
        panic!("{lines:?}");
    };
    assert_eq!(outer["command"], "call planner.plan");
    assert_eq!(inner["command"], "call chores.due");
    assert!(outer["run"].is_string(), "{outer}");
    assert_eq!(inner["parent"], outer["run"]);
    assert_eq!(inner["trace"], outer["trace"]);
    assert_eq!(outer.get("parent"), None, "{outer}");
}

#[test]
fn a_nested_board_call_with_the_log_off_writes_no_line_either() {
    // With the log on, the outer run and the nested one each write a line,
    // so the run below would show them if the switch did not reach the
    // nested Board.
    let (board, data) = nested_fixture();
    let output = board_call(&board, &data, &["call", "planner.plan"], "{}");
    assert_eq!(usage_lines(&data).len(), 2, "{output:?}");

    let (board, data) = nested_fixture();
    let mut child = Command::new(env!("CARGO_BIN_EXE_board"))
        .args(["call", "planner.plan"])
        .current_dir(board.workdir())
        .env_clear()
        .env(
            "PATH",
            format!(
                "{}:/usr/bin:/bin",
                Path::new(env!("CARGO_BIN_EXE_board"))
                    .parent()
                    .unwrap()
                    .display()
            ),
        )
        .env("XDG_DATA_HOME", data.workdir())
        .env("XDG_CACHE_HOME", data.workdir().join("cache"))
        .env("XDG_CONFIG_HOME", data.workdir().join("config"))
        .env("XDG_STATE_HOME", data.workdir().join("state"))
        .env("BOARD_USAGE_LOG", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"{}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        !data.workdir().join("state").exists(),
        "{:?}",
        usage_lines(&data)
    );
}

/// The failure document `board --json` printed.
fn refused(output: &Output) -> Value {
    assert!(!output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The refusals of a call that no other test reaches through `board`: a
/// plugins directory Board cannot list, a call depth that is no number, a
/// plugin that outlives its timeout and input whose reference is malformed.
#[test]
fn a_call_refused_for_its_plugins_its_depth_its_timeout_or_its_input_has_its_code_and_fields() {
    let (board, data) = fixture(&["slow"]);
    let mut manifest: Value = serde_json::from_str(&manifest("slow", "wait")).unwrap();
    manifest["run"] = json!(["sh", "./run"]);
    manifest["capabilities"][0]["timeout"] = json!(1);
    manifest["capabilities"][0]["inputSchema"] = json!({
        "type": "object",
        "properties": {"task": {"type": "string", "format": "board-ref"}}
    });
    data.write(
        "board/plugins/slow/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write(
        "board/plugins/slow/run",
        Item::File(&format!("{PRELUDE}echo waiting >&2\nsleep 30\n")),
    );
    let call = ["--json", "call", "slow.wait"];
    let timed_out = refused(&board_call(&board, &data, &call, "{}"));
    assert_eq!(timed_out["code"], "board::plugin::timeout", "{timed_out}");
    assert_eq!(timed_out["fields"]["plugin"], "slow", "{timed_out}");
    assert_eq!(timed_out["fields"]["stderr"], "waiting\n", "{timed_out}");
    let input = r#"{"task": "/a//b"}"#;
    let malformed = refused(&board_call(&board, &data, &call, input));
    assert_eq!(malformed["code"], "board::plugin::bad_input", "{malformed}");
    assert_eq!(
        malformed["fields"],
        json!({"plugin": "slow", "capability": "wait", "pointer": "/task"})
    );
    let child = start_with(&board, &data, &call, "{}", &[("BOARD_CALL_DEPTH", "x")]);
    let deep = refused(&child.wait_with_output().unwrap());
    assert_eq!(deep["code"], "board::plugin::too_deep", "{deep}");
    data.write("board/plugins", Item::Locked);
    if std::fs::read_dir(data.workdir().join("board/plugins")).is_ok() {
        return;
    }
    let hidden = refused(&board_call(&board, &data, &call, "{}"));
    assert_eq!(hidden["code"], "board::plugin::not_installed", "{hidden}");
}

