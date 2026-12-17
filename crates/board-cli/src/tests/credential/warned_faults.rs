//! A put that warns of a record failing its schema in one or several
//! places: the warning states the first fault and counts the others, with
//! the same count `board put --strict` gives, and no output, commit or
//! filed task shows a credential in a fault, whether the warning states
//! the fault or only counts it. Each record is in HEAD already, so the
//! put's own scan lets it through and only the warning could print it.

use board_model::{canonical_json, parse_json};
use board_scenario::{Item, Scenario};
use serde_json::{Map, Value, json};

use super::straddled::shows_no_part;
use super::{api_key, aws_key, scanned_run};

/// The schema Board files warned writes' tasks with.
const TASK_V3: &str = include_str!("../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// The task a warned put files for a record of `lr/wide/v1`.
const TASK: &str = "tasks/board-record-invalid-lr-wide-v1.md";

/// A type whose named fields are integers and whose other fields are
/// booleans, so a string in any field but `$type` is a fault.
fn wide() -> String {
    json!({
        "type": "object",
        "properties": {
            "$type": {"type": "string"},
            "a": {"type": "integer"},
            "api_key": {"type": "integer"},
            "m": {"type": "integer"},
            "z": {"type": "integer"}
        },
        "additionalProperties": {"type": "boolean"}
    })
    .to_string()
}

/// A board whose HEAD holds each of `records`, of type `lr/wide/v1`, by
/// its file, with the task schema.
fn holding(records: &[(String, Value)]) -> Scenario {
    let scenario = Scenario::board();
    let schema = wide();
    let held: Vec<(String, String)> = (records.iter())
        .map(|(file, record)| {
            let bytes = parse_json(record.to_string().as_bytes()).unwrap();
            let canonical = canonical_json(&bytes).into_bytes();
            (
                format!("{file}.json"),
                String::from_utf8(canonical).unwrap(),
            )
        })
        .collect();
    let mut files = vec![
        (".board/types/lr/wide/v1.schema.json", schema.as_str()),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
    ];
    files.extend((held.iter()).map(|(file, text)| (file.as_str(), text.as_str())));
    for (at, text) in &files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    scenario
}

/// What `git` prints for `arguments` in `scenario`'s board.
#[expect(
    clippy::disallowed_methods,
    reason = "the test reads what a put committed"
)]
fn git(scenario: &Scenario, arguments: &[&str]) -> String {
    let ran = std::process::Command::new("git")
        .current_dir(scenario.workdir())
        .args(arguments)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{ran:?}");
    String::from_utf8(ran.stdout).unwrap()
}

/// A record of `lr/wide/v1` holding `fields`.
fn record(fields: &[(&str, &str)]) -> Value {
    let mut record = Map::new();
    record.insert("$type".to_owned(), json!("lr/wide/v1"));
    for (name, value) in fields {
        record.insert((*name).to_owned(), json!(value));
    }
    Value::Object(record)
}

/// Records with a credential in a fault, each with the credential and how
/// many faults the record has beside the first: in a value, after a NUL
/// in a property's name, which prints as the two characters `\0` and so
/// joins the key to a digit, and in a value a rule flags only after its
/// property's name. Each is the record's one fault, its first of three,
/// and one the warning only counts.
fn faulty() -> Vec<(&'static str, Value, String, usize)> {
    let mut cases = Vec::new();
    for (place, beside, more) in [
        ("alone", &[][..], 0),
        ("first", &[("y", "late"), ("z", "late")][..], 2),
        ("counted", &[("a", "early")][..], 1),
    ] {
        let with = |name: &str, value: &str| {
            let mut fields = vec![(name, value)];
            fields.extend(beside);
            record(&fields)
        };
        let (value, named, generic) = (aws_key(), aws_key(), api_key());
        cases.push((place, with("m", &value), value, more));
        cases.push((place, with(&format!("n\0{named}"), "x"), named, more));
        cases.push((place, with("api_key", &generic), generic, more));
    }
    cases
}

/// What a warning adds when its record, at `path` as a shell takes it, has
/// `more` faults than it states.
fn counted(more: usize, path: &str) -> String {
    let faults = match more {
        0 => return String::new(),
        1 => "1 more fault".to_owned(),
        _ => format!("{more} more faults"),
    };
    format!(
        " ({faults}; to list up to 8 in total, run \"board get {path} | board put {path} --strict --json\")"
    )
}

/// The line a batch takes for `record` at `path`, strict when `strict`.
fn line(path: &str, record: &Value, strict: bool) -> String {
    let mut line = json!({"path": path, "record": record});
    if strict {
        line["strict"] = json!(true);
    }
    format!("{line}\n")
}

/// Runs a put of each of [`faulty`] as text or `--json`, alone and in a
/// batch, and asserts that nothing it writes shows the credential.
fn no_credential_shows(as_json: bool) {
    let cases = faulty();
    let records: Vec<(String, Value)> = (cases.iter().enumerate())
        .map(|(at, (_, record, _, _))| (format!("notes/c{at}"), record.clone()))
        .collect();
    let scenario = holding(&records);
    let base = git(&scenario, &["rev-parse", "HEAD"]).trim().to_owned();
    for (at, (place, record, secret, more)) in cases.iter().enumerate() {
        let path = format!("/notes/c{at}");
        for batch in [false, true] {
            let mut arguments = if batch {
                vec!["put", "--batch"]
            } else {
                vec!["put", path.as_str()]
            };
            if as_json {
                arguments.insert(0, "--json");
            }
            let stdin = if batch {
                line(&path, record, false)
            } else {
                record.to_string()
            };
            let (code, stdout, stderr) = scanned_run(&scenario, &arguments, &stdin);
            let shown = format!("{stdout}{stderr}");
            let at = format!("{place} {at} {arguments:?}");
            assert_eq!(code, 0, "{at}: {shown}");
            shows_no_part(&shown, secret, &at);
            let warning = (stderr.lines())
                .find(|line| line.starts_with("warning: board::record::invalid: "))
                .unwrap_or_else(|| panic!("{at}: {shown}"));
            assert!(
                warning.contains(&format!("{} (task /", counted(*more, &path))),
                "{at}: {warning}"
            );
            assert!(!warning.contains("smallest input"), "{at}: {warning}");
            if as_json {
                json_warning_lists_every_fault(&stdout, secret, more + 1, &at);
            }
        }
    }
    let task = std::fs::read_to_string(scenario.workdir().join(TASK)).unwrap();
    let commits = git(
        &scenario,
        &["log", "-p", "--format=%B", &format!("{base}..")],
    );
    assert!(commits.contains("board put /notes/c0"), "{commits}");
    for (at, (place, _, secret, more)) in cases.iter().enumerate() {
        shows_no_part(&task, secret, place);
        shows_no_part(&commits, secret, place);
        let entry = (task.lines())
            .find(|line| line.starts_with(&format!("- `/notes/c{at}`: ")))
            .unwrap_or_else(|| panic!("{place} {at}: {task}"));
        assert!(
            entry.ends_with(&counted(*more, &format!("/notes/c{at}"))),
            "{place} {at}: {entry}"
        );
    }
}

/// Asserts that the one warning of `stdout`, a put report, lists
/// `faults` faults and that no string of it, decoded, shows `secret`.
fn json_warning_lists_every_fault(stdout: &str, secret: &str, faults: usize, at: &str) {
    let document: Value = serde_json::from_str(stdout).unwrap();
    let mut texts = Vec::new();
    super::strings(&document, &mut texts);
    for text in texts {
        shows_no_part(&text, secret, at);
    }
    let warning = &document["data"]["writes"][0]["warnings"][0];
    let listed = warning["faults"].as_array().expect(at);
    assert_eq!(listed.len(), faults, "{at}: {warning}");
    assert!(listed.iter().any(|fault| {
        fault["fix"]
            .as_str()
            .is_some_and(|fix| fix == "*" || fix.contains(" is a string; give "))
    }));
}

#[test]
fn a_warning_of_one_or_several_faults_shows_no_credential_in_text_its_commit_or_its_task() {
    no_credential_shows(false);
}

#[test]
fn a_warning_of_one_or_several_faults_shows_no_credential_in_json_its_commit_or_its_task() {
    no_credential_shows(true);
}

#[test]
fn a_strict_batch_line_that_would_warn_is_refused_and_shows_no_credential() {
    let cases = faulty();
    let records: Vec<(String, Value)> = (cases.iter().enumerate())
        .map(|(at, (_, record, _, _))| (format!("notes/c{at}"), record.clone()))
        .collect();
    let scenario = holding(&records);
    for (at, (place, record, secret, more)) in cases.iter().enumerate() {
        let stdin = line(&format!("/notes/c{at}"), record, true);
        for arguments in [&["put", "--batch"][..], &["--json", "put", "--batch"][..]] {
            let (code, stdout, stderr) = scanned_run(&scenario, arguments, &stdin);
            let shown = format!("{stdout}{stderr}");
            let at = format!("{place} {at} {arguments:?}");
            assert_eq!(code, 1, "{at}: {shown}");
            assert!(shown.contains("board::record::invalid"), "{at}: {shown}");
            shows_no_part(&shown, secret, &at);
            if *more > 0 {
                let places = format!("fails its schema in {} places: ", more + 1);
                assert!(shown.contains(&places), "{at}: {shown}");
            }
            if arguments[0] == "--json" {
                let document: Value = serde_json::from_str(&stdout).unwrap();
                let mut texts = Vec::new();
                super::strings(&document, &mut texts);
                for text in texts {
                    shows_no_part(&text, secret, &at);
                }
            }
        }
    }
    assert!(!scenario.workdir().join(TASK).exists());
}

#[test]
fn a_warning_shows_no_credential_from_its_records_path() {
    for more in [0, 2] {
        let key = aws_key();
        let faults = [("a", "x"), ("m", "x"), ("z", "x")];
        let record = record(&faults[..=more]);
        let scenario = holding(&[(format!("notes/{key}"), record.clone())]);
        let path = format!("/notes/{key}");
        // A put of one record names its path in its commit's message, and
        // a task's entry names the path too, so each is refused.
        let batch = line(&path, &record, false);
        for (arguments, stdin) in [
            (vec!["put", &path], record.to_string()),
            (vec!["--json", "put", &path], record.to_string()),
            (vec!["put", "--batch"], batch.clone()),
            (vec!["--json", "put", "--batch"], batch.clone()),
        ] {
            let (code, stdout, stderr) = scanned_run(&scenario, &arguments, &stdin);
            let shown = format!("{stdout}{stderr}");
            assert_eq!(code, 1, "{arguments:?}: {shown}");
            assert!(shown.contains("board::put::credential"), "{shown}");
            shows_no_part(&shown, &key, "the refusal");
            assert!(!scenario.workdir().join(TASK).exists());
        }
        // With no task schema that compiles the batch files no task, so it
        // is written.
        scenario.write(
            ".board/types/tasks/task/v3.schema.json",
            Item::File(r#"{"type": 1}"#),
        );
        for arguments in [&["put", "--batch"][..], &["--json", "put", "--batch"][..]] {
            let (code, stdout, stderr) = scanned_run(&scenario, arguments, &batch);
            assert_eq!(code, 0, "{stdout}{stderr}");
            let warning = (stderr.lines())
                .find(|line| line.starts_with("warning: "))
                .unwrap();
            shows_no_part(warning, &key, "the warning");
            assert!(warning.contains("the record for /notes/*"), "{warning}");
            // A path that the mask changes gets no command.
            assert_eq!(commands_in(warning), Vec::<String>::new(), "{warning}");
            assert_eq!(warning.contains(&told(more)), more > 0, "{warning}");
            if arguments[0] == "--json" {
                let document: Value = serde_json::from_str(&stdout).unwrap();
                let warnings = document["data"]["writes"][0]["warnings"].to_string();
                shows_no_part(&warnings, &key, "the JSON warning");
            }
        }
    }
}

/// The number before `after` in `text`.
fn number_before(text: &str, after: &str) -> usize {
    let (before, _) = text.split_once(after).unwrap_or_else(|| panic!("{text}"));
    let digits = before.rsplit(|c: char| !c.is_ascii_digit()).next();
    digits.unwrap_or_default().parse().expect(text)
}

#[test]
fn a_warning_counts_the_faults_the_strict_refusal_counts_also_when_neither_lists_them_all() {
    for faults in [2, 3, 8, 9, 12] {
        let names: Vec<String> = (0..faults).map(|at| format!("f{at:02}")).collect();
        // Eight faults of 190 characters each pass the refusal's 1,500
        // characters, so it lists fewer than eight.
        for value in ["y".to_owned(), "y".repeat(190)] {
            let fields: Vec<(&str, &str)> = (names.iter())
                .map(|name| (name.as_str(), value.as_str()))
                .collect();
            let record = record(&fields);
            let scenario = holding(&[]);
            let (code, _, refused) =
                scanned_run(&scenario, &["put", "--strict", "/n/a"], &record.to_string());
            assert_eq!(code, 1, "{refused}");
            let (code, stdout, warned) =
                scanned_run(&scenario, &["--json", "put", "/n/a"], &record.to_string());
            assert_eq!(code, 0, "{stdout}{warned}");
            assert_eq!(number_before(&refused, " places:"), faults, "{refused}");
            assert_eq!(
                number_before(&warned, " more fault") + 1,
                faults,
                "{warned}"
            );
            let document: Value = serde_json::from_str(&stdout).unwrap();
            let warning = &document["data"]["writes"][0]["warnings"][0];
            assert_eq!(warning["faults"].as_array().unwrap().len(), faults.min(8));
            assert_eq!(warning["pointer"], "/f00");
            assert_eq!(warning["fields"].as_array().unwrap().len(), faults.min(8));
        }
    }
}

#[test]
fn a_plain_record_with_three_faults_warns_in_one_line_that_its_task_repeats() {
    let scenario = holding(&[]);
    let record = record(&[("a", "y"), ("m", "y"), ("z", "y")]);
    let (code, stdout, stderr) = scanned_run(&scenario, &["put", "/notes/b"], &record.to_string());
    assert_eq!(code, 0, "{stdout}{stderr}");
    let said = "the record for /notes/b fails its schema at \"/a\": \"y\" is a string; give an integer (2 more faults; to list up to 8 in total, run \"board get /notes/b | board put /notes/b --strict --json\")";
    assert!(
        stderr.contains(&format!(
            "warning: board::record::invalid: {said} (task /{TASK})\n"
        )),
        "{stderr}"
    );
    let task = std::fs::read_to_string(scenario.workdir().join(TASK)).unwrap();
    assert!(task.contains(&format!("- `/notes/b`: {said}\n")), "{task}");
    assert!(
        task.contains("To fix each: change the record to satisfy its schema in `.board/types/`; to list up to 8 of its faults, run `board get /notes/b | board put /notes/b --strict --json`, which saves nothing while a fault remains. "),
        "{task}"
    );
}

#[test]
fn the_command_a_warning_and_its_task_give_lists_up_to_eight_faults_and_writes_nothing() {
    for (faults, more) in [(2, "1 more fault"), (9, "8 more faults")] {
        let names: Vec<String> = (0..faults).map(|at| format!("f{at}")).collect();
        let fields: Vec<(&str, &str)> = (names.iter()).map(|name| (name.as_str(), "y")).collect();
        let scenario = holding(&[]);
        let input = record(&fields).to_string();
        let (code, _, warned) = scanned_run(&scenario, &["put", "/n/a"], &input);
        assert_eq!(code, 0, "{warned}");
        let given = "board get /n/a | board put /n/a --strict --json";
        assert!(
            warned.contains(&format!(
                "({more}; to list up to 8 in total, run \"{given}\")"
            )),
            "{warned}"
        );
        let task = std::fs::read_to_string(scenario.workdir().join(TASK)).unwrap();
        assert!(
            task.contains(&format!(
                "run `{given}`, which saves nothing while a fault remains. "
            )),
            "{task}"
        );
        let state = || {
            let head = git(&scenario, &["rev-parse", "HEAD"]);
            head + &git(&scenario, &["status", "--porcelain"])
        };
        let before = state();
        let (code, stored, stderr) = scanned_run(&scenario, &["get", "/n/a"], "");
        assert_eq!(code, 0, "{stderr}");
        let arguments = ["put", "/n/a", "--strict", "--json"];
        let (code, stdout, stderr) = scanned_run(&scenario, &arguments, &stored);
        assert_eq!(code, 1, "{stdout}{stderr}");
        let document: Value = serde_json::from_str(&stdout).unwrap();
        let listed = document["fields"]["faults"].as_array();
        assert_eq!(listed.expect(&stdout).len(), faults.min(8), "{stdout}");
        assert_eq!(state(), before);
    }
}

/// What a warning says in place of the command that lists the faults of
/// a record whose path is not of plain characters, for a record with
/// `more` faults than it states.
fn told(more: usize) -> String {
    let faults = if more == 1 {
        "1 more fault".to_owned()
    } else {
        format!("{more} more faults")
    };
    format!(
        " ({faults}; to list up to 8 in total, pass what \"board get\" prints for the record to \"board put\" at the same path with --strict --json)"
    )
}

/// What a task says in place of the command, in its "To fix each" line.
const TOLD_IN_TASK: &str = "to list up to 8 of its faults, pass what `board get` prints for the record to `board put` at the same path with `--strict --json`, which saves nothing while a fault remains. ";

/// Each command in `text` that starts `board get ` and ends at the next
/// `--strict --json`.
fn commands_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("board get ") {
        let Some(end) = rest[at..].find("--strict --json") else {
            break;
        };
        let end = at + end + "--strict --json".len();
        found.push(rest[at..end].to_owned());
        rest = &rest[end..];
    }
    found
}

/// Each of sh, bash, zsh and fish that this machine has, by its path,
/// with the flags that run one line and read no startup file.
fn shells() -> Vec<(&'static str, &'static [&'static str])> {
    let candidates: [(&[&str], &[&str]); 4] = [
        (&["/bin/sh"], &["-c"]),
        (
            &["/bin/bash", "/usr/bin/bash"],
            &["--noprofile", "--norc", "-c"],
        ),
        (&["/bin/zsh", "/usr/bin/zsh"], &["-f", "-c"]),
        (
            &[
                "/opt/homebrew/bin/fish",
                "/usr/local/bin/fish",
                "/usr/bin/fish",
            ],
            &["--no-config", "-c"],
        ),
    ];
    let found: Vec<_> = (candidates.iter())
        .filter_map(|(paths, flags)| {
            let path = paths
                .iter()
                .find(|path| std::path::Path::new(path).exists())?;
            Some((*path, *flags))
        })
        .collect();
    assert!(found.len() >= 2, "no sh or no bash");
    found
}

/// Runs `line`, a command that a warning or a task printed, in each shell
/// of [`shells`] with a `board` that keeps its arguments, and asserts that
/// the line runs `board get <path>` and `board put <path> --strict
/// --json`, and that the folder it runs in stays empty.
#[expect(
    clippy::disallowed_methods,
    reason = "the test writes a stand-in board and runs a printed line in each shell"
)]
fn runs_as_printed(line: &str, path: &str) {
    use std::os::unix::fs::PermissionsExt;
    let scratch = tempfile::tempdir().unwrap();
    let bin = scratch.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let board = bin.join("board");
    std::fs::write(
        &board,
        "#!/bin/sh\ncat >/dev/null\nprintf '%s\\0' \"$@\" > \"$(mktemp \"$CALLS/call.XXXXXX\")\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&board, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut expected = vec![
        vec!["get".to_owned(), path.to_owned()],
        vec![
            "put".to_owned(),
            path.to_owned(),
            "--strict".to_owned(),
            "--json".to_owned(),
        ],
    ];
    expected.sort();
    for (at, (shell, flags)) in shells().into_iter().enumerate() {
        let [work, calls, home] =
            ["work", "calls", "home"].map(|name| scratch.path().join(format!("{name}{at}")));
        for folder in [&work, &calls, &home] {
            std::fs::create_dir(folder).unwrap();
        }
        let ran = std::process::Command::new(shell)
            .args(flags)
            .arg(line)
            .current_dir(&work)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("HOME", &home)
            .env("CALLS", &calls)
            .output()
            .unwrap();
        let mut made: Vec<Vec<String>> = (std::fs::read_dir(&calls).unwrap())
            .map(|entry| {
                let bytes = std::fs::read(entry.unwrap().path()).unwrap();
                let text = String::from_utf8(bytes).unwrap();
                let mut words: Vec<String> = text.split('\0').map(str::to_owned).collect();
                words.pop();
                words
            })
            .collect();
        made.sort();
        assert_eq!(made, expected, "{shell}: {line}: {ran:?}");
        let left = std::fs::read_dir(&work).unwrap().count();
        assert_eq!(left, 0, "{shell}: {line}");
    }
}

/// Paths of plain characters, for which a warning and its task print the
/// command that lists a record's faults.
const PLAIN: [&str; 2] = ["/notes/b", "/notes/A-9_z.d/e"];

/// Paths that hold another character, for which they say in words what
/// to run.
const OTHER: [&str; 7] = [
    r"/notes/a\",
    r"/notes/x\'; touch made; #",
    r"/notes/(touch made)\",
    r"/notes/a;touch made #\",
    "/notes/b c",
    "/notes/it's",
    "/notes/$(x)`y",
];

#[test]
fn a_warning_and_its_task_give_a_command_only_for_a_path_of_plain_characters() {
    let input = record(&[("a", "y"), ("m", "y")]).to_string();
    for path in OTHER.into_iter().chain(PLAIN) {
        let scenario = holding(&[]);
        let (code, _, warned) = scanned_run(&scenario, &["put", path], &input);
        assert_eq!(code, 0, "{warned}");
        let task = std::fs::read_to_string(scenario.workdir().join(TASK)).unwrap();
        let printed = [commands_in(&warned), commands_in(&task)].concat();
        for line in &printed {
            runs_as_printed(line, path);
        }
        if PLAIN.contains(&path) {
            let given = format!("board get {path} | board put {path} --strict --json");
            assert!(warned.contains(&counted(1, path)), "{warned}");
            assert!(task.contains(&format!("run `{given}`, which")), "{task}");
        } else {
            assert_eq!(printed, Vec::<String>::new(), "{path}");
            assert!(warned.contains(&format!("{} (task /", told(1))), "{warned}");
            assert!(task.contains(TOLD_IN_TASK), "{task}");
        }
    }
}

#[test]
fn a_warning_gives_no_command_for_a_path_that_shows_a_credential_as_a_star() {
    // gitleaks flags a generic key only after a name such as `api_key=`.
    for (key, named) in [(aws_key(), ""), (api_key(), "api_key=")] {
        for path in [
            format!("/notes/{named}{key}"),
            format!("/notes/a; touch made; #{named}{key}"),
            format!("/notes/it's {named}{key}"),
        ] {
            let record = record(&[("a", "x"), ("m", "x")]);
            let scenario = holding(&[(path[1..].to_owned(), record.clone())]);
            // With no task schema that compiles the batch files no task, so
            // it is written.
            scenario.write(
                ".board/types/tasks/task/v3.schema.json",
                Item::File(r#"{"type": 1}"#),
            );
            for arguments in [&["put", "--batch"][..], &["--json", "put", "--batch"][..]] {
                let batch = line(&path, &record, false);
                let (code, stdout, stderr) = scanned_run(&scenario, arguments, &batch);
                assert_eq!(code, 0, "{stdout}{stderr}");
                let warning = (stderr.lines())
                    .find(|line| line.starts_with("warning: "))
                    .unwrap();
                for line in commands_in(&format!("{stdout}{stderr}")) {
                    runs_as_printed(&line, &path);
                }
                shows_no_part(warning, &key, "the warning");
                assert!(warning.contains(&told(1)), "{warning}");
                if arguments[0] == "--json" {
                    let document: Value = serde_json::from_str(&stdout).unwrap();
                    let warnings = document["data"]["writes"][0]["warnings"].to_string();
                    shows_no_part(&warnings, &key, "the JSON warning");
                    assert_eq!(commands_in(&warnings), Vec::<String>::new());
                }
            }
        }
    }
}
