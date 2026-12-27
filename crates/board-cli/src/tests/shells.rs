//! The shell reader: each command line Board prints, read back through sh,
//! bash, zsh and fish with a stand-in `board` on `PATH` that records its
//! arguments, so a test sees what each shell would hand Board when a person
//! pastes the line.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use board_model::command::word;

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
pub(crate) type Reading = Result<Vec<Vec<String>>, String>;

/// Reads `line` through each installed shell, and returns each shell's name
/// with its reading. sh must be installed; a missing bash, zsh or fish is
/// left out unless `BOARD_EVERY_SHELL` is set.
#[expect(
    clippy::disallowed_methods,
    reason = "the reader writes its stand-in board and the directories that record each run in a scratch directory of its own"
)]
pub(crate) fn read_back(line: &str) -> Vec<(&'static str, Reading)> {
    let scratch = tempfile::tempdir().unwrap();
    let bin = scratch.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let stand_in = bin.join("board");
    std::fs::write(&stand_in, STAND_IN).unwrap();
    let mut permissions = std::fs::metadata(&stand_in).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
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
#[expect(
    clippy::disallowed_methods,
    reason = "the reader starts each shell, which it finds on the test's PATH, and reads BOARD_EVERY_SHELL, which CI sets, to learn whether a missing shell may be left out"
)]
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
pub(crate) const PLAIN: &str = "plainvalue";

/// Asserts that each shell reads `line`, which holds `value`, as it reads
/// `twin`, the same line made with [`PLAIN`] in place of `value`, with
/// `value` in place of each [`PLAIN`] in an argument: so each value reaches
/// `board` whole, as one word, and nothing else runs. Each shell must also
/// read `twin` without a fault and run `board` at least once.
pub(crate) fn assert_one_word(line: &str, twin: &str, value: &str) {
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
pub(crate) fn commands(text: &str) -> Vec<&str> {
    (text.split('`').enumerate())
        .filter(|(index, span)| {
            index % 2 == 1 && (span.starts_with("board ") || span.starts_with("echo "))
        })
        .map(|(_, span)| span)
        .collect()
}

/// The values every test fills in. Each must reach `board` as one word in
/// each shell. A value that cannot be one word is in [`UNQUOTABLE`].
pub(crate) const VALUES: &[&str] = &["Jane's notes", "a b", "-x", "$HOME", "C:\\books"];

/// Values that hold a character Board prints as its escape, or a backtick,
/// which would end the Markdown code span around the command, so no command
/// may hold them.
pub(crate) const UNQUOTABLE: &[&str] = &["a\nb", "a\u{202e}b", "a`b"];

#[test]
fn the_stand_in_records_each_run_of_board_and_a_word_that_runs_a_command_fails_the_reading() {
    for (shell, reading) in read_back("board get /a | board put '/b c' --expect none") {
        assert_eq!(
            reading,
            Ok(vec![
                vec!["get".to_owned(), "/a".to_owned()],
                vec![
                    "put".to_owned(),
                    "/b c".to_owned(),
                    "--expect".to_owned(),
                    "none".to_owned()
                ]
            ]),
            "{shell}"
        );
    }
    for (shell, reading) in read_back("board get /a && date") {
        assert!(reading.is_err(), "{shell}: {reading:?}");
    }
}

#[test]
fn each_value_is_one_word_and_reads_back_whole_in_every_shell() {
    for value in VALUES {
        let quoted = word(value).unwrap();
        assert_one_word(
            &format!("board get {quoted}"),
            &format!("board get {PLAIN}"),
            value,
        );
    }
    for value in UNQUOTABLE {
        assert_eq!(word(value), None, "{value:?}");
    }
}

/// The handoff mod's resume line quotes a directory with its own copy of the
/// quoting, whose table its tests share with this one.
#[test]
fn the_handoff_mods_quoting_agrees_with_boards_and_reads_back_whole() {
    let table = include_str!("../../../../plugins/handoff/claude-code/tests/words.ts");
    let array = &table[table.find("= [").unwrap() + 2..];
    let pairs: Vec<(String, String)> = serde_json::from_str(array).unwrap();
    assert!(pairs.len() >= 8, "{pairs:?}");
    for (text, quoted) in pairs {
        assert_eq!(word(&text).as_deref(), Some(quoted.as_str()), "{text}");
        assert_one_word(&format!("board {quoted}"), &format!("board {PLAIN}"), &text);
    }
}

/// board-model quotes with crumbkit-codes, which does not bring clap, and
/// crumbkit's `help::quote` is that same function. So the first test checks
/// only that Board has a word for every printable text without a backtick
/// or a line or paragraph separator, and the second checks that Board leaves
/// out a command for exactly the characters crumbkit escapes and for a
/// backtick.
mod agrees {
    use proptest::prelude::*;

    use board_model::command::word;

    proptest! {
        #[test]
        fn boards_quoting_is_crumbkits(text in r"\PC{0,16}|[\\'=%$ a-c-]{0,12}") {
            // `\PC` holds the line and paragraph separators, for which
            // Board has no word; the next test covers them.
            prop_assume!(!text.contains(['\u{2028}', '\u{2029}']));
            // Board has no word for a text that holds a backtick either.
            prop_assume!(!text.contains('`'));
            prop_assert_eq!(word(&text).map(std::borrow::Cow::into_owned), Some(crumbkit::help::quote(&text)));
        }

        #[test]
        fn board_has_no_word_for_exactly_the_text_crumbkit_escapes_or_that_holds_a_backtick(text in r"\PC{0,4}.{0,2}\PC{0,4}") {
            let escapes = crumbkit::escaped(&text) != text;
            prop_assert_eq!(word(&text).is_none(), escapes || text.contains('`'), "{:?}", text);
        }
    }
}

/// The fields of a refusal with `value` in each path, as its last segment,
/// and as each other value a hint can name.
fn fields(value: &str) -> board_model::Fields {
    let path: board_model::LogicalPath = format!("/tasks/{value}").parse().unwrap();
    board_model::Fields {
        path: Some(path.clone()),
        ancestor: Some(path),
        var: Some(value.to_owned()),
        directory: Some(value.to_owned()),
        target: Some(value.to_owned()),
        found: Some(board_model::Found::Blob(board_model::ObjectId::Sha1(
            [1; 20],
        ))),
        ..board_model::Fields::default()
    }
}

/// `command` with its placeholders filled, so each shell can run it.
fn runnable(command: &str) -> String {
    command.replace("<new path>", "/b")
}

/// Every command a hint names, with a value in each field it fills, reads
/// back with the value as one word in each shell, and runs nothing else:
/// both the root board's hint and the hint for a file in a mounted board.
#[test]
fn every_command_a_hint_names_holds_each_value_as_one_word() {
    let mut checked = 0;
    for value in VALUES {
        let (filled, twin) = (fields(value), fields(PLAIN));
        let mount: board_model::LogicalPath = format!("/m/{value}").parse().unwrap();
        let plain_mount: board_model::LogicalPath = format!("/m/{PLAIN}").parse().unwrap();
        for code in board_model::Code::ALL {
            let hints = [
                (code.hint(&filled), code.hint(&twin)),
                (
                    code.hint_in_mount(&filled, &mount),
                    code.hint_in_mount(&twin, &plain_mount),
                ),
            ];
            for (hint, twin_hint) in hints {
                let (commands, twins) = (commands(&hint), commands(&twin_hint));
                assert_eq!(commands.len(), twins.len(), "{code}: {hint} | {twin_hint}");
                for (command, twin) in commands.into_iter().zip(twins) {
                    if twin.contains(PLAIN) {
                        assert_one_word(&runnable(command), &runnable(twin), value);
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked >= 5 * 20, "only {checked} commands held a value");
}

/// A value that Board would print as an escape never enters a command; the
/// hint says the step without it.
#[test]
fn a_hint_leaves_a_value_out_of_its_command_when_the_value_cannot_be_one_word() {
    for value in UNQUOTABLE {
        let fields = board_model::Fields {
            var: Some((*value).to_owned()),
            ..board_model::Fields::default()
        };
        for code in [
            board_model::Code::PutFolderUnfilled,
            board_model::Code::PutVarUnused,
        ] {
            let hint = code.hint(&fields);
            assert!(!hint.contains(value), "{code}: {hint:?}");
            assert_eq!(hint, code.hint(&board_model::Fields::default()));
        }
    }
}

/// Asserts that every command in the hint of each refusal `make` gives,
/// filled with each value, holds the value as one word, against the hint it
/// gives for [`PLAIN`]; returns how many commands held a value.
fn check_refusals(make: &dyn Fn(&str) -> Vec<board_model::Refusal>) -> usize {
    let mut checked = 0;
    for value in VALUES {
        for (refusal, twin) in make(value).into_iter().zip(make(PLAIN)) {
            let (hint, twin_hint) = (refusal.hint.unwrap(), twin.hint.unwrap());
            let (commands, twins) = (commands(&hint), commands(&twin_hint));
            assert_eq!(commands.len(), twins.len(), "{hint} | {twin_hint}");
            for (command, twin) in commands.into_iter().zip(twins) {
                if twin.contains(PLAIN) {
                    assert_one_word(&runnable(command), &runnable(twin), value);
                    checked += 1;
                }
            }
        }
    }
    checked
}

fn at(value: &str) -> board_model::LogicalPath {
    format!("/tasks/{value}").parse().unwrap()
}

/// The hints of `mount add` over a record, a directory, a link and a mount
/// hold the path, the link's target, the clone and the branch each as one
/// word, and a link's JSON as one word too.
#[test]
fn a_mount_adds_hints_hold_each_path_repository_and_branch_as_one_word() {
    use board_model::{Mount, ObjectId, Pointer};
    use board_ops::{MountError, PutError};
    let blob = ObjectId::Sha1([1; 20]);
    let checked = check_refusals(&|value| {
        let mount = Mount {
            repo: format!("/work/{value}"),
            follow: value.to_owned(),
            commit: blob,
        };
        [
            MountError::Taken(Box::new(PutError::Stale {
                path: at(value),
                found: Some(blob),
            })),
            MountError::Taken(Box::new(PutError::Write(
                board_tree::WriteError::Degraded {
                    path: at(value),
                    code: board_model::Code::JsonParse,
                },
            ))),
            MountError::Pointed {
                path: at(value),
                blob,
                pointer: Box::new(Pointer::Link(at(value))),
                follow: None,
            },
            MountError::Pointed {
                path: at(value),
                blob,
                pointer: Box::new(Pointer::Mount(mount)),
                follow: Some(value.to_owned()),
            },
        ]
        .iter()
        .map(MountError::refusal)
        .collect()
    });
    assert_eq!(checked, VALUES.len() * 6);
}

/// A mount's clone that starts with `-` never enters the `board mount add`
/// command of a hint, where `board` would read it as an option; the refusal
/// keeps its code's hint.
#[test]
fn a_mount_adds_hint_leaves_out_a_clone_that_starts_with_a_dash() {
    use board_model::{Mount, ObjectId, Pointer};
    use board_ops::MountError;
    let blob = ObjectId::Sha1([1; 20]);
    for repo in ["-x", "--follow=main", "--help"] {
        let refusal = MountError::Pointed {
            path: at(PLAIN),
            blob,
            pointer: Box::new(Pointer::Mount(Mount {
                repo: repo.to_owned(),
                follow: "main".to_owned(),
                commit: blob,
            })),
            follow: None,
        }
        .refusal();
        let hint = refusal.hint.clone().unwrap();
        assert!(!hint.contains("board mount add"), "{repo}: {hint}");
        assert!(!hint.contains(repo), "{repo}: {hint}");
    }
}

/// The hints of `foreign` and `repo add` name each path as one word.
#[test]
fn foreign_and_repo_hints_hold_each_path_as_one_word() {
    use board_ops::foreign::ForeignError;
    use board_ops::repo::RepoError;
    let uri = |value: &str| -> board_model::BoardUri {
        format!("board://acme/b/tasks/{value}").parse().unwrap()
    };
    let checked = check_refusals(&|value| {
        let mut refusals: Vec<board_model::Refusal> = [
            ForeignError::Taken {
                path: at(value),
                uri: uri("x"),
                found: None,
            },
            ForeignError::Folder {
                target: at(value),
                mount: Some(at(value)),
            },
            ForeignError::NotForeign { path: at(value) },
        ]
        .iter()
        .map(ForeignError::refusal)
        .collect();
        refusals.push(
            RepoError::Occupied {
                path: at(value),
                remote: board_model::repo_identity("acme/b").unwrap(),
                code: board_model::Code::RepoPathMismatch,
                why: String::new(),
            }
            .refusal(),
        );
        refusals
    });
    assert_eq!(checked, VALUES.len() * 6);
}

/// The commands in the hint lines that `board check` prints for a record at
/// `/tasks/<name>` whose reference leads nowhere.
fn check_commands(name: &str) -> Vec<String> {
    let scenario = super::board();
    scenario.write(
        &format!("tasks/{name}.json"),
        board_scenario::Item::File(
            r#"{"$type": "lr/task/v1", "title": "t", "project": "/projects/nope"}"#,
        ),
    );
    let output = super::board_in(scenario.workdir(), &["check"]);
    let stderr = super::text(&output.stderr);
    (stderr.lines())
        .filter(|line| line.starts_with("hint: "))
        .flat_map(|line| {
            commands(line)
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `board check` on a file whose name holds each value prints a hint whose
/// command reads back with the record's path as one word.
#[test]
fn board_check_of_a_file_named_with_each_value_hints_a_command_that_holds_its_path_as_one_word() {
    let twins = check_commands(PLAIN);
    assert_eq!(twins, [format!("board refs /tasks/{PLAIN}")]);
    for value in VALUES {
        let printed = check_commands(value);
        assert_eq!(printed.len(), 1, "{printed:?}");
        assert_one_word(&printed[0], &twins[0], value);
    }
}
