//! The shell reader: each command line Board prints, read back through sh,
//! bash, zsh and fish with a stand-in `board` on `PATH` that records its
//! arguments, so a test sees what each shell would hand Board when a person
//! pastes the line.
#![expect(
    clippy::disallowed_methods,
    reason = "test support: runs sh, bash, zsh and fish with a stand-in board script in a temporary directory"
)]

use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// The environment variable that makes a missing bash, zsh or fish fail the
/// reader. CI's test jobs install the four shells and set it.
const EVERY_SHELL: &str = "BOARD_EVERY_SHELL";

/// Each shell, with the options that keep it from reading a person's
/// configuration.
const SHELLS: [(&str, &[&str]); 4] = [
    ("sh", &[]),
    ("bash", &["--noprofile", "--norc"]),
    ("zsh", &["-f"]),
    ("fish", &["--no-config"]),
];

/// The stand-in `board`: it writes each argument, followed by a NUL byte,
/// which no argument can hold, to a new file of its own in the directory
/// `$BOARD_READ`, since the runs of a pipeline overlap, and reads its
/// standard input to the end, so a pipe into it never breaks.
const STAND_IN: &str = "#!/bin/sh\n\
    run=$(mktemp \"$BOARD_READ/run.XXXXXX\")\n\
    for argument in \"$@\"; do printf '%s\\0' \"$argument\" >> \"$run\"; done\n\
    cat > /dev/null\n";

/// What one shell made of a line: the arguments of each run of `board`,
/// sorted, since the runs of a pipeline overlap, or what went wrong, such as
/// a word the shell ran as a command.
pub type Reading = Result<Vec<Vec<String>>, String>;

/// Reads `line` through each installed shell, and returns each shell's name
/// with its reading. sh must be installed; a missing bash, zsh or fish is
/// left out unless `BOARD_EVERY_SHELL` is set.
pub fn read_back(line: &str) -> Vec<(&'static str, Reading)> {
    let scratch = tempfile::tempdir().unwrap();
    let bin = scratch.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let stand_in = bin.join("board");
    std::fs::write(&stand_in, STAND_IN).unwrap();
    let mut permissions = std::fs::metadata(&stand_in).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&stand_in, permissions).unwrap();
    let mut read = Vec::new();
    for (shell, options) in SHELLS {
        let log = scratch.path().join(format!("{shell}.read"));
        std::fs::create_dir(&log).unwrap();
        if let Some(reading) = run(shell, options, line, &bin, &log) {
            read.push((shell, reading));
        }
    }
    read
}

/// The reading of `line` by `shell`, or `None` when the shell is missing and
/// may be.
fn run(shell: &str, options: &[&str], line: &str, bin: &Path, log: &Path) -> Option<Reading> {
    let every = std::env::var_os(EVERY_SHELL).is_some();
    // The shell is found on the test's own PATH, since the line runs with a
    // PATH that holds the stand-in first.
    let Some(program) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(shell))
            .find(|program| program.is_file())
    }) else {
        assert!(shell != "sh" && !every, "{shell} is not installed");
        return None;
    };
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let started = Command::new(program)
        .args(options)
        .env_clear()
        .env("PATH", path)
        .env("LC_ALL", "C.UTF-8")
        .env("HOME", bin)
        .env("BOARD_READ", log)
        .current_dir(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = started.unwrap_or_else(|error| panic!("{shell} did not start: {error}"));
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(format!("{line}\n").as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    if !output.status.success() || !output.stdout.is_empty() || !output.stderr.is_empty() {
        return Some(Err(format!(
            "{}; stdout {:?}; stderr {:?}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let mut runs: Vec<Vec<String>> = (std::fs::read_dir(log).unwrap())
        .map(|run| {
            let bytes = std::fs::read(run.unwrap().path()).unwrap();
            let text = String::from_utf8(bytes).unwrap();
            text.split_terminator('\0').map(str::to_owned).collect()
        })
        .collect();
    runs.sort();
    Some(Ok(runs))
}

/// The text a test puts where a value goes in its twin line, which every
/// shell reads as written.
pub const PLAIN: &str = "plainvalue";

/// Asserts that each shell reads `line`, which holds `value`, as it reads
/// `twin`, the same line made with [`PLAIN`] in place of `value`, with
/// `value` in place of each [`PLAIN`] in an argument: so each value reaches
/// `board` whole, as one word, and nothing else runs. Each shell must also
/// read `twin` without a fault and run `board` at least once.
pub fn assert_one_word(line: &str, twin: &str, value: &str) {
    let expected = read_back(twin);
    let read = read_back(line);
    let mut differ = Vec::new();
    for ((shell, twin_reading), (_, reading)) in expected.into_iter().zip(read) {
        let twin_runs = twin_reading.unwrap_or_else(|fault| panic!("{shell} on `{twin}`: {fault}"));
        assert!(!twin_runs.is_empty(), "{shell} ran no board in `{twin}`");
        let mut wanted: Vec<Vec<String>> = (twin_runs.iter())
            .map(|run| run.iter().map(|word| word.replace(PLAIN, value)).collect())
            .collect();
        wanted.sort();
        if reading.as_ref() != Ok(&wanted) {
            differ.push(format!(
                "{shell} reads `{line}` as {reading:?}, not {wanted:?}"
            ));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// The commands in `text`: each Markdown code span that starts with `board `
/// or with `echo `, which pipes into `board`.
pub fn commands(text: &str) -> Vec<&str> {
    (text.split('`').enumerate())
        .filter(|(index, span)| {
            index % 2 == 1 && (span.starts_with("board ") || span.starts_with("echo "))
        })
        .map(|(_, span)| span)
        .collect()
}

/// The values every test fills in. Each must reach `board` as one word in
/// each shell. A value that cannot be one word is in [`UNQUOTABLE`].
pub const VALUES: &[&str] = &["Jane's notes", "a b", "-x", "$HOME", "C:\\books"];

/// Values that hold a character Board prints as its escape, or a backtick,
/// which would end the Markdown code span around the command, so no command
/// may hold them.
pub const UNQUOTABLE: &[&str] = &["a\nb", "a\u{202e}b", "a`b"];
