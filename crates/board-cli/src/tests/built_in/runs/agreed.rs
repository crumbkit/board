//! The shell blocks of the suite-loop skill and of its weekly prompt, taken
//! from the shipped files and run in bash and zsh with the built `board` on
//! a scratch board whose path holds a space. They show what each block
//! prints and writes; they do not show that a session follows the prose
//! around it. No test runs a suite's command.

use std::path::{Path, PathBuf};

use super::sample_loop::{block, shipped_file};
use super::*;

const SUITE_FILE: &str = "suites/app-tests.json";
const STANDARD: &str = "/standards/house.md";
const STANDARD_FILE: &str = "standards/house.md";
const STANDARD_TEXT: &str = "# House\n\n| ID | Rule |\n";
/// Text that only the suite or the standard holds, which a run that stops
/// must never print.
const MARK: &str = "MARKED-TEXT";

/// A suite run by its command, holding [`MARK`] in its method.
fn by_command(command: &str) -> String {
    json!({
        "$type": "runs/suite/v1",
        "method": MARK,
        "runner": "command",
        "command": command,
        "cases": [{"id": "login"}, {"id": "signup"}],
    })
    .to_string()
}

/// A suite that audits against the standard at `standard`.
fn by_standard(standard: &str) -> String {
    json!({
        "$type": "runs/suite/v1",
        "method": MARK,
        "runner": "apply-standard",
        "standard": standard,
    })
    .to_string()
}

/// The shells a session may run a block in, with the options that keep
/// each from reading a person's configuration.
const SHELLS: [(&str, &[&str]); 2] = [("bash", &["--noprofile", "--norc"]), ("zsh", &["-f"])];

/// A schedule that a person agreed to: its board, and the values its prompt
/// was filled with.
struct Schedule {
    board: Fixture,
    scratch: tempfile::TempDir,
    values: Vec<(&'static str, String)>,
}

impl Schedule {
    /// The schedule for `suite`, agreed as the board holds it now.
    fn new(board: Fixture, suite: &str, standard: Option<&str>) -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let spaced = scratch.path().join("my board");
        std::os::unix::fs::symlink(board.board.workdir(), &spaced).unwrap();
        board.write(SUITE_FILE, suite);
        let hash = |path: &str| {
            let got = board.run(&["get", path]);
            assert_eq!(got.code, 0, "{}", text(&got.stderr));
            sha256(&got.stdout)
        };
        let none = || "none".to_owned();
        let values = vec![
            ("board", spaced.to_str().unwrap().to_owned()),
            ("suite", "/suites/app-tests".to_owned()),
            ("suite_sha256", hash("/suites/app-tests")),
            (
                "runner",
                standard.map_or("command", |_| "apply-standard").to_owned(),
            ),
            ("standard", standard.map_or_else(none, str::to_owned)),
            ("standard_sha256", standard.map_or_else(none, hash)),
        ];
        Self {
            board,
            scratch,
            values,
        }
    }

    fn by_command() -> Self {
        let board = Fixture::enabling(&["runs", "tasks"]);
        Self::new(board, &by_command("cargo test"), None)
    }

    /// The prompt's block labelled `sh <name>`, filled in, with `checkout`
    /// as the checkout.
    fn filled(&self, name: &str, checkout: &Path) -> String {
        let mut script = block(&shipped_file("weekly-suite.md"), &format!("sh {name}"));
        for (name, value) in &self.values {
            script = script.replace(&format!("{{{{{name}}}}}"), value);
        }
        script = script.replace("{{checkout}}", checkout.to_str().unwrap());
        assert!(!script.contains("{{"), "{script}");
        script
    }

    /// What `script` writes to stdout and to stderr in each shell.
    #[expect(
        clippy::disallowed_methods,
        reason = "a session runs each block in a shell, so the test does too; BOARD_EVERY_SHELL, which CI sets, says whether a missing shell may be left out"
    )]
    fn run(&self, script: &str) -> Vec<(&'static str, String, String)> {
        let binary = PathBuf::from(super::super::super::help::binary());
        let path = format!("{}:/usr/bin:/bin", binary.parent().unwrap().display());
        // On macOS `mktemp -d` ignores TMPDIR, so the block's own call is
        // given a template, which puts its folder where the fixture deletes it.
        let script =
            format!("mktemp() {{ command mktemp \"$@\" \"$TMPDIR/tmp.XXXXXX\"; }}\n{script}");
        let mut ran = Vec::new();
        for (shell, options) in SHELLS {
            let started = std::process::Command::new(shell)
                .args(options)
                .args(["-c", &script])
                .env_clear()
                .env("PATH", &path)
                .env("HOME", self.scratch.path())
                .env("TMPDIR", self.scratch.path())
                .env("XDG_CACHE_HOME", self.scratch.path().join("cache"))
                .env("XDG_CONFIG_HOME", self.scratch.path().join("config"))
                .current_dir(self.scratch.path())
                .output();
            match started {
                Ok(output) => ran.push((shell, text(&output.stdout), text(&output.stderr))),
                Err(error) => assert!(
                    shell != "bash" && std::env::var_os("BOARD_EVERY_SHELL").is_none(),
                    "{shell} did not start: {error}"
                ),
            }
        }
        ran
    }

    /// The folder the prompt's compare block saved, where every shell must
    /// print `same`.
    fn same(&self) -> PathBuf {
        let mut folder = PathBuf::new();
        for (shell, out, err) in self.run(&self.filled("compare", Path::new("/none"))) {
            let lines: Vec<&str> = out.lines().collect();
            assert_eq!((lines.len(), lines[0]), (2, "same"), "{shell}: {out}{err}");
            assert_eq!(err, "", "{shell}");
            folder = PathBuf::from(lines[1]);
        }
        folder
    }

    /// Asserts that the compare block prints `differs` and nothing else in
    /// every shell, whatever the board now holds.
    fn differs(&self) {
        for (shell, out, err) in self.run(&self.filled("compare", Path::new("/none"))) {
            assert_eq!((out.as_str(), err.as_str()), ("differs\n", ""), "{shell}");
        }
    }

    /// The files in the board's `tasks` folder.
    fn tasks(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.board.board.workdir().join("tasks")) else {
            return Vec::new();
        };
        entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

/// The SHA-256 of `bytes` in hexadecimal, as `shasum -a 256` prints it.
#[expect(
    clippy::disallowed_methods,
    reason = "the test hashes with the program the skill names"
)]
fn sha256(bytes: &[u8]) -> String {
    use std::io::Write as _;
    let mut child = std::process::Command::new("shasum")
        .args(["-a", "256"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    text(&child.wait_with_output().unwrap().stdout)[..64].to_owned()
}

#[test]
fn an_unchanged_suite_is_the_same_and_one_changed_byte_differs() {
    let schedule = Schedule::by_command();
    let saved = schedule.same().join("suite.json");
    assert_eq!(
        std::fs::read_to_string(saved).unwrap(),
        by_command("cargo test")
    );
    (schedule.board).write(SUITE_FILE, &by_command("cargo tess"));
    schedule.differs();
    (schedule.board).write(SUITE_FILE, &(by_command("cargo test") + "\n"));
    schedule.differs();
    (schedule.board).write(SUITE_FILE, &by_command("cargo test"));
    schedule.same();
}

#[test]
fn a_missing_suite_and_a_refused_read_differ_and_print_nothing_else() {
    let schedule = Schedule::by_command();
    schedule.board.delete(SUITE_FILE);
    schedule.differs();
    (schedule.board).write(SUITE_FILE, &by_command("cargo test"));
    schedule.same();
    (schedule.board).write(".board/board.json", "not json");
    schedule.differs();
}

#[test]
fn a_changed_standard_differs() {
    let board = Fixture::enabling(&["runs", "tasks"]);
    board.write(STANDARD_FILE, STANDARD_TEXT);
    let schedule = Schedule::new(board, &by_standard(STANDARD), Some(STANDARD));
    let folder = schedule.same();
    assert!(folder.join("standard.md").is_file());
    (schedule.board).write(STANDARD_FILE, &format!("{STANDARD_TEXT}{MARK}\n"));
    schedule.differs();
}

#[test]
fn a_standard_in_a_mounted_repository_differs_once_the_mount_names_a_commit_that_changed_it() {
    let board = Fixture::enabling(&["runs", "tasks"]);
    let repository = Scenario::new();
    let first = repository.commit(&[("STANDARDS.md", STANDARD_TEXT)]);
    let changed = repository.commit(&[("STANDARDS.md", MARK)]);
    mount(&board, "repos/app.json", &repository, first);
    let standard = "/repos/app/STANDARDS.md";
    let schedule = Schedule::new(board, &by_standard(standard), Some(standard));
    schedule.same();
    mount(&schedule.board, "repos/app.json", &repository, changed);
    schedule.differs();
}

#[test]
fn a_stopped_run_opens_one_task_of_fixed_text_and_opens_it_again_once_it_is_done() {
    let schedule = Schedule::by_command();
    let stopped = schedule.filled("stopped", Path::new("/none"));
    (schedule.board).write(SUITE_FILE, &by_command("cargo tess"));
    for (shell, out, err) in schedule.run(&stopped) {
        assert_eq!(err, "", "{shell}");
        assert!(
            out.contains("/tasks/app-tests-not-agreed-"),
            "{shell}: {out}"
        );
    }
    let tasks = schedule.tasks();
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    let path = format!("tasks/{}", tasks[0]);
    let task = schedule.board.read(&path);
    for part in [
        "title: \"The weekly run of /suites/app-tests stopped on ",
        ": the suite is not what the person agreed to\"\n",
        "The run started nothing and recorded no result.",
        "`board log /suites/app-tests`",
    ] {
        assert!(task.contains(part), "no {part:?} in {task}");
    }
    for absent in [MARK, "cargo", "<machine>", "<today>"] {
        assert!(!task.contains(absent), "{absent} is in {task}");
    }
    let check = schedule.board.run(&["check"]);
    assert_eq!(check.code, 0, "{}", text(&check.stdout));

    for (shell, out, _) in schedule.run(&stopped) {
        assert!(out.ends_with(" is already open\n"), "{shell}: {out}");
    }
    let logical = format!("/{path}");
    schedule.board.call("tasks.done", &["--path", &logical]);
    assert!(!schedule.board.read(&path).contains("status: \"open\""));
    schedule.run(&stopped);
    assert!(schedule.board.read(&path).contains("status: \"open\""));
    assert_eq!(schedule.tasks().len(), 1);
}

#[test]
fn a_missing_suite_still_gets_its_task() {
    let schedule = Schedule::by_command();
    schedule.board.delete(SUITE_FILE);
    let ran = schedule.run(&schedule.filled("stopped", Path::new("/none")));
    assert_eq!(schedule.tasks().len(), 1, "{ran:?}");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test adds a worktree of the fixture's board with git"
)]
fn the_board_itself_is_no_checkout_and_a_worktree_of_it_is() {
    let schedule = Schedule::by_command();
    schedule.board.committing();
    let root = schedule.board.board.workdir();
    let worktree = schedule.scratch.path().join("my app");
    let added = std::process::Command::new("git")
        .args(["worktree", "add", "-q", "--detach"])
        .arg(&worktree)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(added.status.success(), "{added:?}");
    let plain = schedule.scratch.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    for (checkout, says) in [
        (root.to_owned(), "the board itself\n"),
        (root.join("suites"), "the board itself\n"),
        (worktree, "separate\n"),
        (plain, "not a checkout\n"),
    ] {
        for (shell, out, err) in schedule.run(&schedule.filled("checkout", &checkout)) {
            assert_eq!((out.as_str(), err.as_str()), (says, ""), "{shell}");
        }
    }
}

/// What the skill's `show` block prints in each shell.
fn shown(schedule: &Schedule) -> Vec<(&'static str, String)> {
    let script = block(&shipped_file("SKILL.md"), "sh show")
        .replace("<board>", &schedule.values[0].1)
        .replace("<suite>", "/suites/app-tests");
    (schedule.run(&script).into_iter())
        .map(|(shell, out, err)| {
            assert_eq!(err, "", "{shell}");
            (shell, out)
        })
        .collect()
}

#[test]
fn the_skill_shows_the_suite_and_the_hash_that_the_prompt_compares() {
    let schedule = Schedule::by_command();
    let hash = &schedule.values[2].1;
    for (shell, out) in shown(&schedule) {
        for part in [
            "Runner: command\nCommand:\n  1  cargo test\n",
            MARK,
            &format!("Suite SHA-256: {hash}\n"),
        ] {
            assert!(out.contains(part), "{shell}: no {part:?} in {out}");
        }
        assert!(!out.contains("Refused"), "{shell}: {out}");
    }
}

#[test]
fn the_skill_shows_a_standard_s_hash_and_saves_the_copy_to_read() {
    let board = Fixture::enabling(&["runs", "tasks"]);
    board.write(STANDARD_FILE, "caf\u{e9}\n");
    let schedule = Schedule::new(board, &by_standard(STANDARD), Some(STANDARD));
    for (shell, out) in shown(&schedule) {
        let hash = &schedule.values[5].1;
        let part = format!("Standard: {STANDARD}\nStandard SHA-256: {hash}\n");
        assert!(out.contains(&part), "{shell}: {out}");
        let folder = (out.lines().next().unwrap())
            .strip_prefix("Folder of the copies: ")
            .unwrap();
        let read = schedule.run(&format!("cat '{folder}/standard.txt'"));
        assert_eq!(read[0].1, "caf\\u{e9}\n");
    }
}

#[test]
fn the_skill_prints_a_hidden_character_as_its_code_and_refuses_it_in_a_command() {
    let schedule = Schedule::by_command();
    for (command, says) in [
        ("cargo test\nls \u{202e}x", "Refused: \\u{202e} on line 2\n"),
        (
            "a\tb\r",
            "Refused: \\u{9} on line 1\nRefused: \\u{d} on line 1\n",
        ),
        ("a\n```\nb", "Refused: three backticks on line 2\n"),
    ] {
        (schedule.board).write(SUITE_FILE, &by_command(command));
        for (shell, out) in shown(&schedule) {
            assert!(out.ends_with(says), "{shell}: {out}");
            let plain = |c: char| c == '\n' || (' '..='~').contains(&c);
            assert!(out.chars().all(plain), "{shell}: {out:?}");
        }
    }
}

#[test]
fn the_skill_prints_a_byte_that_is_not_utf_8_as_its_code_and_the_rest_of_the_suite() {
    let schedule = Schedule::by_command();
    let suite =
        b"{\"method\": \"\xff \xe2\x80\xae\", \"runner\": \"command\", \"command\": \"ls\"}";
    (schedule.board.board).write(SUITE_FILE, Item::Bytes(suite));
    for (shell, out) in shown(&schedule) {
        let part = r#"{"method": "\xFF \u{202e}", "runner": "command", "command": "ls"}"#;
        assert!(out.contains(part), "{shell}: {out}");
    }
}
