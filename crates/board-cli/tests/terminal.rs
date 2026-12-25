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

use rustix::fs::{Mode, OFlags};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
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

/// What `board <arguments>` printed on stdout to a pseudo-terminal, with
/// the terminal's `\r\n` read as `\n`, after it exited 0.
fn on_terminal(home: &Path, arguments: &[&str]) -> String {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let name = ptsname(&master, Vec::new()).unwrap();
    // NOCTTY: the terminal never becomes the test process's own.
    let terminal = rustix::fs::open(
        name.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY,
        Mode::empty(),
    );
    let terminal = std::fs::File::from(terminal.unwrap());
    // The command, which holds the terminal's other end, ends with this
    // block, so the reader sees the end once board exits.
    let child = command(home, "board", arguments)
        .stdout(terminal)
        .spawn()
        .unwrap();
    let reader = std::thread::spawn(move || {
        let mut file = std::fs::File::from(master);
        let (mut read, mut chunk) = (Vec::new(), [0; 4096]);
        // macOS and Linux end a terminal whose other end closed with EIO.
        while let Ok(count @ 1..) = file.read(&mut chunk) {
            read.extend_from_slice(&chunk[..count]);
        }
        read
    });
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{arguments:?}: {stderr}");
    let read = String::from_utf8(reader.join().unwrap()).unwrap();
    read.replace("\r\n", "\n")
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
