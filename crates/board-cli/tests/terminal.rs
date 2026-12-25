//! A plugin word called without `--json` prints text when stdout is a
//! terminal and canonical JSON when it is a pipe; `--json` prints the call
//! report on both (STANDARDS.md 26). The real `board` runs on a board made
//! with `board init`, its stdout a pseudo-terminal or a pipe.
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "the tests run the real board and git as child processes"
)]

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;
use tempfile::TempDir;

/// The directory that holds the built `board`.
fn bin() -> PathBuf {
    let binary = Path::new(env!("CARGO_BIN_EXE_board"));
    binary.parent().unwrap().to_owned()
}

/// `program` with `arguments`, run in `home`'s board with only that home's
/// settings, and stdin empty.
fn command(home: &Path, program: &str, arguments: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(home.join("board"))
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("PATH", format!("{}:/usr/bin:/bin", bin().display()))
        .stdin(Stdio::null())
        .stderr(Stdio::piped());
    command
}

/// What `board <arguments>` printed on stdout through a pipe, after it
/// exited 0.
fn piped(home: &Path, arguments: &[&str]) -> String {
    let output = command(home, "board", arguments).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{arguments:?}: {stderr}");
    String::from_utf8(output.stdout).unwrap()
}

/// `word` in single quotes for `sh`.
fn quoted(word: &str) -> String {
    assert!(!word.contains('\''), "{word}");
    format!("'{word}'")
}

/// What `board <arguments>` printed on stdout to a terminal, after it
/// exited 0. The system's `script` gives board a pseudo-terminal; a missing
/// `script` fails the test. The shell inside turns off the terminal's
/// `\r\n` translation, gives board an empty stdin and sends its stderr to
/// a file, so the terminal carries board's stdout alone, byte for byte.
/// `script`'s own stdin stays open until board exits, because macOS's
/// `script` echoes the end of its input into the terminal as `^D`.
fn on_terminal(home: &Path, arguments: &[&str]) -> String {
    let stderr = home.join("terminal-stderr");
    let words: Vec<String> = arguments.iter().map(|word| quoted(word)).collect();
    let shell = format!(
        "stty -onlcr && exec board {} 2>{} </dev/null",
        words.join(" "),
        quoted(stderr.to_str().unwrap())
    );
    let script: Vec<&str> = if cfg!(target_os = "macos") {
        vec!["-q", "/dev/null", "sh", "-c", &shell]
    } else {
        vec!["-qec", &shell, "/dev/null"]
    };
    let mut child = command(home, "script", &script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let open = child.stdin.take();
    let mut read = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut read).unwrap();
    let output = child.wait_with_output().unwrap();
    drop(open);
    let said = std::fs::read_to_string(&stderr).unwrap_or_default();
    let script_said = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{arguments:?}: {said}{script_said}"
    );
    String::from_utf8(read).unwrap()
}

/// A home with a git identity and a board made by `board init` in
/// `board/`, with the tasks, projects and plans plugins enabled.
fn home() -> TempDir {
    let home = tempfile::tempdir().unwrap();
    let identity = "[user]\n\tname = Ana Example\n\temail = ana@example.com\n";
    std::fs::write(home.path().join(".gitconfig"), identity).unwrap();
    std::fs::create_dir(home.path().join("board")).unwrap();
    for (program, arguments) in [
        ("git", &["init", "-q", "-b", "main"][..]),
        ("board", &["init"]),
        ("board", &["plugin", "enable", "tasks"]),
        ("board", &["plugin", "enable", "projects"]),
        ("board", &["plugin", "enable", "plans"]),
    ] {
        let output = command(home.path(), program, arguments).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{program} {arguments:?}: {stderr}");
    }
    home
}

/// The call report `board <arguments> --json` printed, and its output as
/// canonical JSON, which is what a pipe gets without `--json`.
fn report(home: &Path, arguments: &[&str]) -> (String, String) {
    let json = piped(home, &[arguments, &["--json"]].concat());
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["schema"], "board/call-report/v2", "{json}");
    let output = board_model::canonical_json(&report["data"]["output"]);
    (json, output.as_str().to_owned())
}

#[test]
fn tasks_available_prints_its_groups_as_text_to_a_terminal_and_canonical_json_to_a_pipe() {
    let home = home();
    let arguments = ["tasks", "available"];
    let (json, canonical) = report(home.path(), &arguments);
    assert_eq!(piped(home.path(), &arguments), canonical);
    let text = on_terminal(home.path(), &arguments);
    assert!(
        text.starts_with("available:\n  tasks: none\n  total: 0\n"),
        "{text}"
    );
    assert_eq!(
        on_terminal(home.path(), &[&arguments[..], &["--json"]].concat()),
        json
    );
}

#[test]
fn projects_new_prints_the_path_it_wrote_as_text_to_a_terminal_and_json_to_a_pipe() {
    let home = home();
    let new = |name: &'static str| ["projects", "new", "--name", name, "--title", "A place"];
    let text = on_terminal(home.path(), &new("house"));
    assert_eq!(text, "path: /projects/house.md\n");
    let json = piped(home.path(), &new("garden"));
    assert_eq!(json, "{\n  \"path\": \"/projects/garden.md\"\n}\n");
    let json = on_terminal(home.path(), &[&new("shed")[..], &["--json"]].concat());
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        report["data"]["output"]["path"], "/projects/shed.md",
        "{json}"
    );
}

#[test]
fn plans_waiting_prints_its_line_alone_to_a_terminal_and_canonical_json_to_a_pipe() {
    let home = home();
    let arguments = ["plans", "waiting"];
    let (json, canonical) = report(home.path(), &arguments);
    let piped_before = "{
  \"approvals_unreadable\": false,
  \"blocking\": 0,
  \"elsewhere\": 0,
  \"line\": \"No questions are waiting for you.\",
  \"stalled\": 0,
  \"total\": 0,
  \"unreadable\": 0
}
";
    assert_eq!(canonical, piped_before);
    assert_eq!(piped(home.path(), &arguments), piped_before);
    let text = on_terminal(home.path(), &arguments);
    assert_eq!(text, "No questions are waiting for you.\n");
    assert_eq!(
        on_terminal(home.path(), &[&arguments[..], &["--json"]].concat()),
        json
    );
}
