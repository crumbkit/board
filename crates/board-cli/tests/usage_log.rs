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

/// The variables that each run of the planted test is given, each holding
/// `PLANTED`. Three fields of a line copy an environment value on purpose,
/// and these plants are values those fields refuse: `program` holds
/// `BOARD_PROGRAM` only when it is a valid program name (1 to 32 lower-case
/// letters, digits, `-` and `_`), so the upper-case `PLANTED` is refused,
/// and `trace` and `parent` hold the trace id and parent span id of a valid
/// `TRACEPARENT`, so the malformed one here is refused.
const PLANTED_VARIABLES: [(&str, &str); 4] = [
    ("PLANTED_UNRELATED", "PLANTED"),
    ("TRACESTATE", "vendor=PLANTED"),
    ("BOARD_PROGRAM", "PLANTED"),
    ("TRACEPARENT", "00-PLANTED-PLANTED-01"),
];

/// A command line for each place a caller can type a value into a command
/// that `board commands list` gives in `fixture`'s board, so a new command
/// or flag is covered without a change here: each flag that takes a value,
/// spelled `--flag=PLANTED`; every positional word of a command as
/// `PLANTED`; an unknown flag name on each command; and an unknown
/// subcommand below the root and each command group. A flag of the root
/// goes before `ls /`.
fn each_place_planted(fixture: &Fixture) -> Vec<Vec<String>> {
    let listed = fixture.run(
        &["commands", "list", "--json", "--full", "--all"],
        &[("BOARD_USAGE_LOG", Path::new("off"))],
        "",
    );
    assert!(listed.status.success(), "{listed:?}");
    let listed: Value = serde_json::from_slice(&listed.stdout).unwrap();
    let below = |words: &[String], more: &[&str]| -> Vec<String> {
        let more = more.iter().map(|word| (*word).to_owned());
        words.iter().cloned().chain(more).collect()
    };
    let mut runs = vec![vec!["PLANTED-subcommand".to_owned()]];
    for command in listed["data"].as_array().unwrap() {
        let path = command["path"].as_str().unwrap();
        let words: Vec<String> = path.split(' ').skip(1).map(str::to_owned).collect();
        let arguments = command["arguments"].as_array().unwrap();
        if command["form"].is_null() && !words.is_empty() {
            // A command group: a word below it that names no command.
            runs.push(below(&words, &["PLANTED-subcommand"]));
            continue;
        }
        let root = words.is_empty();
        let positional = (arguments.iter())
            .filter(|argument| !argument["name"].as_str().unwrap().starts_with('-'))
            .count();
        if !root {
            runs.push(below(&words, &["--PLANTED-flag=PLANTED"]));
            if positional > 0 {
                runs.push(below(&words, &vec!["PLANTED"; positional]));
            }
        }
        for argument in arguments {
            let name = argument["name"].as_str().unwrap();
            let takes_value = !argument["value_names"].as_array().unwrap().is_empty();
            if !name.starts_with("--") || !takes_value {
                continue;
            }
            let planted = format!("{name}=PLANTED");
            runs.push(if root {
                vec![planted, "ls".to_owned(), "/".to_owned()]
            } else {
                below(&words, &[&planted])
            });
        }
    }
    runs
}

/// How many tests share the runs of `each_place_planted`, so that no one of
/// them runs Board for every place.
const PARTS: usize = 4;

/// Part `index` of `PARTS` of `runs`: the runs at positions `index`,
/// `index + PARTS`, `index + 2 * PARTS` and so on.
fn part<T>(runs: Vec<T>, index: usize) -> Vec<T> {
    assert!(index < PARTS, "part {index} of {PARTS}");
    (runs.into_iter())
        .enumerate()
        .filter(|(position, _)| position % PARTS == index)
        .map(|(_, run)| run)
        .collect()
}

/// The planted run that lasts until Board's 30-second limit on a plugin
/// call ends it, because the fixture's `wait` capability sleeps until it is
/// stopped. It runs in a test of its own, so that no part waits for it.
const WAITS_FOR_THE_CALL_LIMIT: [&str; 3] = ["call", "chores.wait", "--before=PLANTED"];

/// `runs` divided into the runs that are `WAITS_FOR_THE_CALL_LIMIT` and the
/// rest, each in the order of `runs`.
fn waiting(runs: Vec<Vec<String>>) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    (runs.into_iter()).partition(|run| run == &WAITS_FOR_THE_CALL_LIMIT)
}

#[test]
fn the_waiting_run_and_the_parts_of_the_planted_places_together_hold_each_place_once() {
    let waits: Vec<String> = WAITS_FOR_THE_CALL_LIMIT.map(str::to_owned).to_vec();
    for length in 0..=3 * PARTS + 1 {
        for at in 0..=length {
            let mut whole: Vec<Vec<String>> = (0..length).map(|n| vec![n.to_string()]).collect();
            whole.insert(at, waits.clone());
            let (waiting, rest) = waiting(whole.clone());
            assert_eq!(
                waiting,
                [WAITS_FOR_THE_CALL_LIMIT],
                "{length} runs, waiting at {at}"
            );
            let mut together: Vec<Vec<String>> = (waiting.into_iter())
                .chain((0..PARTS).flat_map(|index| part(rest.clone(), index)))
                .collect();
            together.sort_unstable();
            whole.sort_unstable();
            assert_eq!(together, whole, "{length} runs, waiting at {at}");
        }
    }
}

/// Runs `board` once for each of `runs`, its arguments with its input on
/// stdin, with each of `PLANTED_VARIABLES` set, and checks that the log has
/// one line for each run and that no line holds `PLANTED` or the scratch
/// directory.
fn no_line_holds_a_planted_value(fixture: &Fixture, runs: &[(Vec<String>, &str)]) {
    for (arguments, input) in runs {
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let mut child = fixture.command(&arguments, &[]);
        child.envs(PLANTED_VARIABLES);
        let mut child = child.spawn().unwrap();
        // A closed pipe only means board exited before it read stdin.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap();
    }
    let text = std::fs::read_to_string(fixture.state().join("board/usage.jsonl")).unwrap();
    assert_eq!(text.lines().count(), runs.len(), "{text}");
    assert!(!text.contains("s3cr3t"), "{text}");
    assert!(!text.contains("PLANTED"), "{text}");
    let scratch = fixture.data.workdir().to_str().unwrap();
    assert!(!text.contains(scratch), "{text}");
}

/// Checks part `index` of the runs of `each_place_planted` other than
/// `WAITS_FOR_THE_CALL_LIMIT`, in a fixture of its own.
fn no_line_holds_a_value_planted_in_part(index: usize) {
    let fixture = Fixture::new();
    let (_, rest) = waiting(each_place_planted(&fixture));
    let runs: Vec<(Vec<String>, &str)> =
        part(rest, index).into_iter().map(|run| (run, "")).collect();
    no_line_holds_a_planted_value(&fixture, &runs);
}

#[test]
fn no_line_holds_a_value_planted_in_a_call_that_waits_for_the_plugin_call_limit() {
    let fixture = Fixture::new();
    let (waits, _) = waiting(each_place_planted(&fixture));
    assert_eq!(waits, [WAITS_FOR_THE_CALL_LIMIT], "the planted places");
    let runs: Vec<(Vec<String>, &str)> = waits.into_iter().map(|run| (run, "")).collect();
    no_line_holds_a_planted_value(&fixture, &runs);
}

#[test]
fn no_line_holds_a_value_planted_in_every_fourth_place_from_the_first() {
    no_line_holds_a_value_planted_in_part(0);
}

#[test]
fn no_line_holds_a_value_planted_in_every_fourth_place_from_the_second() {
    no_line_holds_a_value_planted_in_part(1);
}

#[test]
fn no_line_holds_a_value_planted_in_every_fourth_place_from_the_third() {
    no_line_holds_a_value_planted_in_part(2);
}

#[test]
fn no_line_holds_a_value_planted_in_every_fourth_place_from_the_fourth() {
    no_line_holds_a_value_planted_in_part(3);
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
    let typed: [(&[&str], &str); 7] = [
        (&["ls", &format!("/{PLANTED}")], ""),
        (&["-C", elsewhere, "ls", "/"], ""),
        (&["search", PLANTED], ""),
        (&["call", "chores.due", "--before", PLANTED], ""),
        (&["chores", "due", "--before", PLANTED], ""),
        (&["put", &path, "--json"], &record),
        (&["get", &path], ""),
    ];
    let runs: Vec<(Vec<String>, &str)> = (typed.iter())
        .map(|(arguments, input)| {
            (
                arguments.iter().map(|word| (*word).to_owned()).collect(),
                *input,
            )
        })
        .collect();
    // The places that the four parts above plant a value in include these.
    let flagged = each_place_planted(&fixture);
    for covered in [
        &["self", "usage", "--since=PLANTED"][..],
        &["call", "chores.due", "--before=PLANTED"],
        &["get", "PLANTED"],
        &["mount", "PLANTED-subcommand"],
        &["ls", "--PLANTED-flag=PLANTED"],
    ] {
        assert!(
            flagged.iter().any(|run| run == covered),
            "{covered:?}: {flagged:?}"
        );
    }
    no_line_holds_a_planted_value(&fixture, &runs);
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
fn a_run_with_board_usage_log_off_writes_no_line_and_creates_no_state_directory() {
    // The same run with the log on writes a line, so the run below would
    // show one if the switch did nothing.
    let on = Fixture::new();
    let output = on.run(&["ls", "/"], &[("BOARD_USAGE_LOG", Path::new("on"))], "");
    assert_eq!(on.lines().len(), 1, "{output:?}");

    let off = Fixture::new();
    let output = off.run(&["ls", "/"], &[("BOARD_USAGE_LOG", Path::new("off"))], "");
    assert!(output.status.success(), "{output:?}");
    assert!(!off.state().exists(), "{:?}", off.lines());
}

#[test]
fn crumbkit_usage_log_and_another_tools_variable_leave_boards_log_on() {
    for variable in ["CRUMBKIT_USAGE_LOG", "TREW_USAGE_LOG"] {
        let fixture = Fixture::new();
        let output = fixture.run(&["ls", "/"], &[(variable, Path::new("off"))], "");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(fixture.lines().len(), 1, "{variable}: {output:?}");
    }
}

/// The index file of `fixture`'s board, once a run has made it.
fn index_file(fixture: &Fixture) -> PathBuf {
    let boards = fixture.data.workdir().join("cache/board");
    let mut files = Vec::new();
    for board in std::fs::read_dir(boards).unwrap() {
        let board = board.unwrap().path();
        if !board.is_dir() {
            continue;
        }
        for file in std::fs::read_dir(board).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            if name.starts_with("index-") && name.ends_with(".sqlite") {
                files.push(path);
            }
        }
    }
    assert_eq!(files.len(), 1, "{files:?}");
    files.remove(0)
}

/// Runs `ls /` in `fixture` after a task changed, while another process
/// holds the write lock of the board's index for `hold`, and returns the
/// run's line. A first run fills the index, and its line has neither field.
fn locked_line(fixture: &Fixture, hold: Duration) -> Value {
    let first = fixture.run(&["ls", "/"], &[], "");
    let plain = only(fixture, &first);
    assert_eq!(plain.get("lock_ms"), None, "{plain}");
    assert_eq!(plain.get("facts"), None, "{plain}");
    fixture.board.write("notes/new.json", Item::Fresh("{}"));
    let cache = fixture.data.workdir().join("cache");
    let root = fixture.board.workdir().canonicalize().unwrap();
    assert_eq!(board_index::location(&cache, &root), index_file(fixture));
    let holder = board_index::Index::open(Some(&cache), &root)
        .unwrap()
        .write()
        .unwrap();
    let released = std::thread::spawn(move || {
        std::thread::sleep(hold);
        holder.decide(Vec::new()).unwrap();
    });
    let output = fixture.run(&["ls", "/"], &[], "");
    released.join().unwrap();
    assert!(output.status.success(), "{output:?}");
    let lines = fixture.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    lines.into_iter().next_back().unwrap()
}

#[test]
fn a_run_that_waited_for_the_index_lock_records_the_wait_as_lock_ms() {
    let fixture = Fixture::new();
    // The hold starts before `board` does, so the wait is the hold less
    // however long `board` took to start and reach the lock. A hold of 3
    // seconds and a floor of 1 second leave 2 seconds for that start, and a
    // wait no longer than the hold stays clear of the 5-second fallback.
    let line = locked_line(&fixture, Duration::from_secs(3));
    let waited = line["lock_ms"].as_u64().unwrap_or_default();
    assert!((1_000..5_000).contains(&waited), "{line}");
    assert!(waited <= line["ms"].as_u64().unwrap_or_default(), "{line}");
    assert_eq!(line.get("facts"), None, "{line}");
}

#[test]
fn a_run_that_fell_back_from_a_busy_index_records_busy_and_the_wait() {
    let fixture = Fixture::new();
    let line = locked_line(&fixture, Duration::from_secs(7));
    assert_eq!(
        line["facts"]["labels"]["index_fallback"],
        json!(["busy"]),
        "{line}"
    );
    let waited = line["lock_ms"].as_u64().unwrap_or_default();
    assert!(waited >= 4_900, "{line}");
}

#[test]
fn a_run_whose_cache_cannot_hold_an_index_records_unusable() {
    let fixture = Fixture::new();
    // A file where the cache directory should be, so no index file can be
    // made under it.
    fixture.data.write("cache-file", Item::File(""));
    let cache = fixture.data.workdir().join("cache-file");
    let output = fixture.run(&["ls", "/"], &[("XDG_CACHE_HOME", &cache)], "");
    assert!(output.status.success(), "{output:?}");
    let line = only(&fixture, &output);
    assert_eq!(
        line["facts"]["labels"]["index_fallback"],
        json!(["unusable"]),
        "{line}"
    );
    assert_eq!(line.get("lock_ms"), None, "{line}");
}

/// The JSON lines that `board` prints with `arguments`, `--json` and
/// `--no-input` in `fixture`, failing unless it exits 0.
fn self_command(fixture: &Fixture, arguments: &[&str]) -> Vec<Value> {
    let mut arguments = arguments.to_vec();
    arguments.extend(["--json", "--no-input"]);
    let output = fixture.run(&arguments, &[], "");
    assert_eq!(output.status.code(), Some(0), "{arguments:?}: {output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn each_self_command_reads_the_line_of_an_earlier_run_back_and_exits_0() {
    let fixture = Fixture::new();
    let output = fixture.run(&["ls", "/"], &[], "");
    assert!(output.status.success(), "{output:?}");
    let ran = only(&fixture, &output);

    let exported = self_command(&fixture, &["self", "runs", "export"]);
    assert_eq!(exported.len(), 1, "{exported:?}");
    assert_eq!(
        exported[0]["data"]["record"]["run"], ran["run"],
        "{exported:?}"
    );
    assert_eq!(exported[0]["data"]["record"]["command"], "ls");

    // The export streams, so its own line has its exit code and no size.
    let exporting = fixture.lines().pop().unwrap();
    assert_eq!(exporting["command"], "self runs export");
    assert_eq!(exporting["exit"], 0, "{exporting}");
    assert_eq!(exporting.get("out_bytes"), None, "{exporting}");

    let runs = self_command(&fixture, &["self", "runs", "list"]);
    let rows = runs[0]["data"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["command"] == "ls"), "{runs:?}");

    let figures = self_command(&fixture, &["self", "figures", "list"]);
    let rows = figures[0]["data"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["command"] == "ls"), "{figures:?}");

    let usage = self_command(&fixture, &["self", "usage"]);
    assert_eq!(usage.len(), 1, "{usage:?}");

    // `ls` and each self command before the last wrote a line.
    assert_eq!(fixture.lines().len(), 5);
}

#[test]
fn self_usage_help_names_the_log_file_and_boards_own_variable() {
    let fixture = Fixture::new();
    let output = fixture.run(&["self", "usage", "--help"], &[], "");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("board/usage.jsonl"), "{help}");
    assert!(help.contains("BOARD_USAGE_LOG=off"), "{help}");
    assert!(!help.to_lowercase().contains("crumbkit"), "{help}");
}

/// Fills `log` with whole lines of about 1 KiB until it holds more than
/// `bytes`.
fn fill(log: &Path, bytes: usize) {
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let line = format!(
        "{{\"schema\":\"board/usage/v1\",\"command\":\"ls\",\"pad\":\"{}\"}}\n",
        "x".repeat(1000)
    );
    let mut file = std::fs::File::create(log).unwrap();
    let mut written = 0;
    while written <= bytes {
        file.write_all(line.as_bytes()).unwrap();
        written += line.len();
    }
}

#[test]
fn a_log_past_10_mb_keeps_its_newest_5_mb_after_the_next_run() {
    let fixture = Fixture::new();
    let log = fixture.state().join("board/usage.jsonl");
    fill(&log, 10_000_000);
    let output = fixture.run(&["get", "/missing.json"], &[], "");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let size = std::fs::metadata(&log).unwrap().len();
    // The trim keeps the newest whole lines that fit in 5 MB, and this
    // run's line of at most 1 KiB may follow them.
    assert!(size <= 5_000_000 + 1024, "{size}");
    assert_eq!(fixture.lines().last().unwrap()["command"], "get");
}
