//! `board put` warns of a record HEAD already holds a credential in, and
//! shows each span gitleaks finds as `*`: on stderr, in `--json`'s
//! warnings and for a `--batch` line, for each row of the shared table of
//! credential shapes. When the scan that masks a warning cannot finish,
//! each of the warning's texts shows as `*` and the put still writes; when
//! gitleaks cannot scan at all, the put is refused as unscanned.

use board_model::{CapabilityName, RecordType, canonical_json, parse_json};
use board_ops::{BuiltIn, Host, Offered, Plugin, PluginError, Shipped, run_shipped};
use board_plugin::Manifest;
use board_scenario::credentials::{gitlab_trigger, shapes};
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::super::built_in::ran_in_built;
use super::{gitleaks, scanned, text};

/// A type whose `n` is an integer.
const COUNTED: &str = r#"{"type": "object", "properties": {"n": {"type": "integer"}}}"#;

/// A board whose HEAD holds `/notes/a` with `value` in its integer field,
/// and that record's bytes.
fn holding(value: &str) -> (Scenario, String) {
    let scenario = Scenario::board();
    let record = json!({"$type": "lr/count/v1", "n": value}).to_string();
    let held = canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes();
    let held = String::from_utf8(held).unwrap();
    let files = [
        (".board/types/lr/count/v1.schema.json", COUNTED),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    (scenario, held)
}

#[test]
fn a_put_warning_on_stderr_in_json_and_for_a_batch_line_shows_each_credential_shape_as_a_star() {
    for (shape, value) in shapes() {
        let (scenario, held) = holding(&value);
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        for (arguments, stdin) in [
            (&["put", "/notes/a"][..], held.as_str()),
            (&["--json", "put", "/notes/a"][..], held.as_str()),
            (&["put", "--batch"][..], line.as_str()),
        ] {
            let ran = scanned(
                scenario.workdir(),
                gitleaks(),
                None,
                arguments,
                stdin.as_bytes(),
            );
            let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
            assert_eq!(ran.code, 0, "{shape} {arguments:?}: {stdout}{stderr}");
            assert!(
                !stdout.contains(&value) && !stderr.contains(&value),
                "{shape} {arguments:?}: {stdout}{stderr}"
            );
            let warned = if arguments[0] == "--json" {
                &stdout
            } else {
                &stderr
            };
            assert!(
                warned.contains("board::record::invalid") && warned.contains('*'),
                "{shape} {arguments:?}: {stdout}{stderr}"
            );
        }
    }
}

#[test]
fn a_strict_refusal_and_a_warning_show_a_key_right_after_an_escaped_control_character_as_a_star() {
    for escape in ["\n", "\t", "\r", "\u{c}", "\u{8}", "\u{1}", "\n\t"] {
        let key = board_scenario::credentials::aws();
        let (scenario, held) = holding(&format!("x{escape}{key}"));
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        for (arguments, stdin, code) in [
            (&["put", "--strict", "/notes/a"][..], held.as_str(), 1),
            (
                &["--json", "put", "--strict", "/notes/a"][..],
                held.as_str(),
                1,
            ),
            (
                &["--json", "put", "--strict", "--batch"][..],
                line.as_str(),
                1,
            ),
            (&["put", "/notes/a"][..], held.as_str(), 0),
            (&["put", "--batch"][..], line.as_str(), 0),
        ] {
            let ran = scanned(
                scenario.workdir(),
                gitleaks(),
                None,
                arguments,
                stdin.as_bytes(),
            );
            let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
            assert_eq!(ran.code, code, "{escape:?} {arguments:?}: {stdout}{stderr}");
            assert!(
                !stdout.contains(&key) && !stderr.contains(&key),
                "{escape:?} {arguments:?}: {stdout}{stderr}"
            );
            assert!(
                stdout.contains('*') || stderr.contains('*'),
                "{escape:?} {arguments:?}: {stdout}{stderr}"
            );
        }
    }
}

/// The schema Board files warned writes' tasks with.
const TASK_V3: &str = include_str!("../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

#[test]
fn a_warnings_task_path_on_stderr_and_in_json_shows_a_credential_in_the_record_type_as_a_star() {
    let token = gitlab_trigger();
    let scenario = Scenario::board();
    let held = format!(r#"{{"$type":"{token}/x/v1","n":1}}"#);
    let held = canonical_json(&parse_json(held.as_bytes()).unwrap()).into_bytes();
    let held = String::from_utf8(held).unwrap();
    let task = format!("tasks/board-record-unknown-type-{token}-x-v1.md");
    let files = [
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        ("notes/a.json", held.as_str()),
        (
            task.as_str(),
            "---\n$type: \"tasks/task/v3\"\ntitle: \"t\"\nstatus: \"open\"\n---\n",
        ),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    for arguments in [&["put", "/notes/a"][..], &["--json", "put", "/notes/a"][..]] {
        let ran = scanned(
            scenario.workdir(),
            gitleaks(),
            None,
            arguments,
            held.as_bytes(),
        );
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, 0, "{arguments:?}: {stdout}{stderr}");
        assert!(
            !stdout.contains(&token) && !stderr.contains(&token),
            "{arguments:?}: {stdout}{stderr}"
        );
        let warned = if arguments[0] == "--json" {
            &stdout
        } else {
            &stderr
        };
        assert!(
            warned.contains("board-record-unknown-type-*"),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}

#[test]
fn a_key_a_json_pointer_escapes_is_shown_as_a_star_in_a_warning_and_a_strict_refusal_in_text_and_json()
 {
    let (_, webhook) = (shapes().into_iter())
        .find(|(shape, _)| *shape == "a Slack incoming webhook")
        .unwrap();
    let tail = webhook.rsplit('/').next().unwrap().to_owned();
    let scenario = Scenario::board();
    let mut record = serde_json::Map::new();
    record.insert("$type".to_owned(), json!("lr/count/v1"));
    record.insert(webhook.clone(), json!("x"));
    let held =
        String::from_utf8(canonical_json(&serde_json::Value::Object(record)).into_bytes()).unwrap();
    let files = [
        (
            ".board/types/lr/count/v1.schema.json",
            r#"{"type": "object", "properties": {"$type": {"type": "string"}}, "additionalProperties": {"type": "integer"}}"#,
        ),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    for arguments in [
        &["put", "--strict", "/notes/a"][..],
        &["--json", "put", "--strict", "/notes/a"][..],
        &["put", "/notes/a"][..],
        &["--json", "put", "/notes/a"][..],
    ] {
        let ran = scanned(
            scenario.workdir(),
            gitleaks(),
            None,
            arguments,
            held.as_bytes(),
        );
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        let strict = arguments.contains(&"--strict");
        assert_eq!(
            ran.code,
            u8::from(strict),
            "{arguments:?}: {stdout}{stderr}"
        );
        assert!(
            stdout.contains("board::record::invalid") || stderr.contains("board::record::invalid"),
            "{arguments:?}: {stdout}{stderr}"
        );
        assert!(
            !stdout.contains(&tail) && !stderr.contains(&tail),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}

/// Board 0.2.0's refusal of a put of a record whose `$type`, which names
/// no schema, holds a GitLab trigger token, on stderr and in `--json`.
const REFUSED_IN_0_2_0: &str = "error: the record for /notes/a is refused: no schema for *x/v1 at .board/types/*x/v1.schema.json
  help:  add the type's schema at `.board/types/*x/v1.schema.json`, or fix `$type`
  code:  board::record::unknown_type
";
const REFUSED_IN_0_2_0_JSON: &str = r#"{"schema":"board/failure/v1","code":"board::record::unknown_type","message":"the record for /notes/a is refused: no schema for *x/v1 at .board/types/*x/v1.schema.json","fields":{"path":"/notes/a","schema":".board/types/*x/v1.schema.json"},"recovery":{"kind":"hint","text":"add the type's schema at `.board/types/*x/v1.schema.json`, or fix `$type`"}}
"#;

#[test]
fn a_put_whose_new_task_path_would_hold_a_credential_from_the_record_type_is_refused_byte_for_byte_as_in_board_0_2_0()
 {
    let token = gitlab_trigger();
    let sent = format!(r#"{{"$type":"{token}/x/v1","n":1}}"#);
    let canonical = canonical_json(&parse_json(sent.as_bytes()).unwrap()).into_bytes();
    let canonical = String::from_utf8(canonical).unwrap();
    // HEAD holds the record as the put writes it, so the scan of the
    // record finds nothing new; holds it on one line, so the put adds the
    // line that holds the token; or does not hold it.
    for (case, held) in [Some(canonical.as_str()), Some(sent.as_str()), None]
        .into_iter()
        .enumerate()
    {
        let scenario = Scenario::board();
        let mut files = vec![(".board/types/tasks/task/v3.schema.json", TASK_V3)];
        files.extend(held.map(|held| ("notes/a.json", held)));
        for (at, text) in &files {
            scenario.write(at, Item::File(text));
        }
        scenario.commit(&files);
        scenario.identified();
        for (arguments, stdout, stderr) in [
            (&["put", "/notes/a"][..], "", REFUSED_IN_0_2_0),
            (
                &["--json", "put", "/notes/a"][..],
                REFUSED_IN_0_2_0_JSON,
                "",
            ),
        ] {
            let ran = scanned(
                scenario.workdir(),
                gitleaks(),
                None,
                arguments,
                sent.as_bytes(),
            );
            assert_eq!(
                (
                    ran.code,
                    text(&ran.stdout).as_str(),
                    text(&ran.stderr).as_str()
                ),
                (1, stdout, stderr),
                "case {case} {arguments:?}"
            );
        }
        assert!(!scenario.workdir().join("tasks").exists());
    }
}

/// A gitleaks that runs the real one for every scan but the one that
/// masks a warning, which reads the warning's message. That scan runs
/// `failure`, a shell command, in its place.
fn failing_warning_scan(fake: &Scenario, failure: &str) -> std::ffi::OsString {
    let real = gitleaks();
    let real = real.to_string_lossy();
    let script = format!(
        concat!(
            "#!/bin/sh\n",
            "case \"$1\" in version) exec '{real}' \"$@\" ;; esac\n",
            "cat > input\n",
            "if grep -q 'fails its schema at' input; then {failure}; fi\n",
            "exec '{real}' \"$@\" < input\n",
        ),
        real = real,
        failure = failure,
    );
    fake.write("gitleaks", Item::Executable(&script));
    fake.workdir().join("gitleaks").into_os_string()
}

/// The three ways of putting `/notes/a` again, each with what it reads.
fn put_lines(held: &str) -> Vec<(Vec<&'static str>, String)> {
    let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
        .to_string()
        + "\n";
    vec![
        (vec!["put", "/notes/a"], held.to_owned()),
        (vec!["--json", "put", "/notes/a"], held.to_owned()),
        (vec!["put", "--batch"], line),
    ]
}

/// A cache folder whose scratch folder for gitleaks is a file, so no scan
/// can make its scratch directory, and the scratch board that holds it.
fn blocked_cache() -> (Scenario, std::path::PathBuf) {
    let held = Scenario::new();
    held.write("cache/board/gitleaks", Item::File("not a folder"));
    let cache = held.workdir().join("cache");
    (held, cache)
}

/// Every shape's value, and a plain value, which a warning would print
/// whole if it fell back to guessing what to hide.
fn values() -> Vec<(&'static str, String)> {
    let mut values = shapes();
    values.push(("plain", "plain7value".to_owned()));
    values
}

/// What every warning of a put of `/notes/a` prints on stderr when the
/// scan that masks it cannot finish.
const STARRED: &str = "warning: board::record::invalid: *\n";

#[test]
fn a_warning_whose_scan_exits_wrongly_shows_each_text_as_a_star_and_the_put_still_writes() {
    let fake = Scenario::new();
    let program = failing_warning_scan(&fake, "exit 9");
    for (shape, value) in values() {
        let (scenario, held) = holding(&value);
        for (arguments, stdin) in put_lines(&held) {
            let ran = scanned(
                scenario.workdir(),
                program.clone(),
                None,
                &arguments,
                stdin.as_bytes(),
            );
            let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
            assert_eq!(ran.code, 0, "{shape} {arguments:?}: {stdout}{stderr}");
            assert!(
                !stdout.contains(&value) && !stderr.contains(&value),
                "{shape} {arguments:?}: {stdout}{stderr}"
            );
            assert_eq!(stderr, STARRED, "{shape} {arguments:?}");
            if arguments[0] == "--json" {
                let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
                assert_eq!(
                    report["data"]["writes"][0]["warnings"],
                    json!([{
                        "code": "board::record::invalid",
                        "fields": ["*"],
                        "message": "*",
                        "pointer": "*",
                        "task": null,
                    }]),
                    "{shape}"
                );
            }
        }
    }
}

/// A gitleaks command that sleeps past Board's 30 s deadline.
const ASLEEP: &str = "sleep 40";

#[test]
fn a_warning_whose_scan_runs_past_its_deadline_shows_each_text_as_a_star() {
    let fake = Scenario::new();
    let program = failing_warning_scan(&fake, ASLEEP);
    let values = values();
    std::thread::scope(|scope| {
        let runs: Vec<_> = (values.iter())
            .map(|(shape, value)| {
                let program = program.clone();
                scope.spawn(move || {
                    let (scenario, held) = holding(value);
                    let ran = scanned(
                        scenario.workdir(),
                        program,
                        None,
                        &["put", "/notes/a"],
                        held.as_bytes(),
                    );
                    (shape, value, ran)
                })
            })
            .collect();
        for run in runs {
            let (shape, value, ran) = run.join().unwrap();
            let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
            assert_eq!(ran.code, 0, "{shape}: {stdout}{stderr}");
            assert!(
                !stdout.contains(value.as_str()) && !stderr.contains(value.as_str()),
                "{shape}: {stdout}{stderr}"
            );
            assert_eq!(stderr, STARRED, "{shape}");
        }
    });
}

#[test]
fn a_warned_put_with_gitleaks_missing_or_no_scratch_folder_is_refused_as_unscanned_and_shows_no_credential()
 {
    let fake = Scenario::new();
    let missing = fake.workdir().join("absent/gitleaks").into_os_string();
    let (_held, cache) = blocked_cache();
    for (shape, value) in values() {
        let (scenario, held) = holding(&value);
        let environment = board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            ..board_plugin::Environment::default()
        };
        let unwritable = crate::tests::board_environment(
            scenario.workdir(),
            Some(&cache),
            None,
            environment,
            &["put", "/notes/a"],
            held.as_bytes(),
        );
        let absent = scanned(
            scenario.workdir(),
            missing.clone(),
            None,
            &["put", "/notes/a"],
            held.as_bytes(),
        );
        for (failure, ran) in [("unwritable", unwritable), ("missing", absent)] {
            let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
            assert_eq!(ran.code, 1, "{shape} {failure}: {stdout}{stderr}");
            assert_eq!(
                ran.error.as_deref(),
                Some("board::put::unscanned"),
                "{shape} {failure}"
            );
            assert!(
                !stdout.contains(&value) && !stderr.contains(&value),
                "{shape} {failure}: {stdout}{stderr}"
            );
        }
    }
}

/// What a plugin run prints on stderr when its code puts two records that
/// each fail their schema and the scan that masks the warnings cannot
/// finish: one line for each warning of the put, as `board put` prints.
const STARRED_TWICE: &str = "warning: board::record::invalid: *; change the value at `*` so the record satisfies its schema in `.board/types/`
warning: board::record::invalid: *; change the value at `*` so the record satisfies its schema in `.board/types/`
";

#[test]
fn a_plugin_run_whose_put_warns_twice_and_whose_scan_exits_wrongly_shows_both_warnings_as_stars() {
    let fake = Scenario::new();
    let program = failing_warning_scan(&fake, "exit 9");
    let (first, second) = ("plain7value", "other7value");
    let plugin = json!({
        "$type": "board/plugin/v1",
        "summary": "Count the board.",
        "capabilities": [{
            "name": "count",
            "description": "Count.",
            "input": {"type": "object"},
            "output": {"type": "object"},
            "read_only": false,
        }],
        "writes": ["lr/count/v1"],
    })
    .to_string();
    let source = format!(
        "def count(input):\n    board.put('/notes/a', {{'$type': 'lr/count/v1', 'n': '{first}'}})\n    board.put('/notes/b', {{'$type': 'lr/count/v1', 'n': '{second}'}})\n    return {{}}\n"
    );
    let scenario = Scenario::board();
    let files = [
        (".board/types/lr/count/v1.schema.json", COUNTED),
        ("plugins/count/plugin.json", plugin.as_str()),
        ("plugins/count/main.star", source.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    let arguments = ["plugin", "run", "--name", "count", "--capability", "count"];
    let ran = scanned(scenario.workdir(), program, None, &arguments, b"");
    let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
    assert_eq!(ran.code, 0, "{stdout}{stderr}");
    for value in [first, second] {
        assert!(
            !stdout.contains(value) && !stderr.contains(value),
            "{stdout}{stderr}"
        );
    }
    assert_eq!(stderr, STARRED_TWICE, "{stdout}");
}

/// The code of [`Tally`], a built-in plugin that only these tests build
/// in. Its `findings` puts two records of `tally/count/v1` that fail their
/// schema, and its `show` puts one at the loop it is given.
const TALLY_SOURCE: &str = r#"VALUES = {"/notes/a": "plain7value", "/notes/b": "other7value"}
def findings(input):
    board.put("/notes/a", {"$type": "tally/count/v1", "n": VALUES["/notes/a"]})
    board.put("/notes/b", {"$type": "tally/count/v1", "n": VALUES["/notes/b"]})
    return {}
def show(input):
    board.put(input["loop"], {"$type": "tally/count/v1", "n": VALUES[input["loop"]]})
    return {}
"#;

static TALLY_CODE: Shipped = Shipped {
    plugin: "tally",
    source: TALLY_SOURCE,
    modules: &[],
    summary: "Tally, as shipped",
    capabilities: &["findings", "show"],
    types: &["tally/count/v1"],
    programs: &[],
};

/// A built-in plugin whose `findings` and `show` run [`TALLY_SOURCE`] and
/// whose own type is `tally/count/v1`. A plugin's `board.call` runs built-in
/// code and never a board's copy, so the nested call needs a plugin that
/// is built in.
struct Tally;

impl Plugin for Tally {
    fn manifest(&self) -> Manifest {
        let capability = |name: &str| {
            json!({
                "name": name,
                "description": format!("{name} the board."),
                "inputSchema": {"type": "object"},
                "outputSchema": {"type": "object"},
                "annotations": {"readOnlyHint": false},
            })
        };
        Manifest::built_in(
            json!({
                "$type": "board/plugin-manifest/v1",
                "name": "tally",
                "version": "0.1.0",
                "description": "Tallies the board.",
                "types": ["tally/count/v1"],
                "capabilities": [capability("findings"), capability("show")],
            }),
            board_validate::Schema::compile,
        )
        .unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        vec![(
            "tally/count/v1".parse().unwrap(),
            serde_json::from_str(COUNTED).unwrap(),
        )]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        let offered = Offered {
            timeout: None,
            output: None,
            programs: None,
        };
        run_shipped(host, &TALLY_CODE, (capability.as_str(), &input), offered)
    }

    fn starlark(&self) -> Option<&'static Shipped> {
        Some(&TALLY_CODE)
    }
}

static TALLIED: &[&dyn Plugin] = &[&Tally];

/// Runs `count`, a board's own plugin whose code is `source` and which
/// calls the built-in [`Tally`], with the scan that masks a put's warnings
/// failing, as text and as `--json`. Asserts that neither value of the
/// records tally puts shows on stdout or stderr, and that each run prints
/// tally's put warning twice on stderr.
fn nested_put_warns_twice(source: &str) {
    let fake = Scenario::new();
    let program = failing_warning_scan(&fake, "exit 9");
    let plugin = json!({
        "$type": "board/plugin/v1",
        "summary": "Count the board.",
        "capabilities": [{
            "name": "count",
            "description": "Count.",
            "input": {"type": "object"},
            "output": {"type": "object"},
            "read_only": false,
        }],
    })
    .to_string();
    let scenario = Scenario::board();
    let files = [
        (".board/types/tally/count/v1.schema.json", COUNTED),
        ("plugins/count/plugin.json", plugin.as_str()),
        ("plugins/count/main.star", source),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    let cache = scenario.workdir().join("../cache");
    // As `scanned` runs Board, with the plugins built into it.
    let run_with = |program: std::ffi::OsString, arguments: &[&str]| {
        let environment = board_plugin::Environment {
            gitleaks: Some(program),
            ..board_plugin::Environment::default()
        };
        let (ran, _) = ran_in_built(
            scenario.workdir(),
            None,
            Some(&cache),
            environment,
            arguments,
            b"",
            BuiltIn(TALLIED),
        );
        ran
    };
    let enabled = run_with(gitleaks(), &["plugin", "enable", "tally"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let run = ["plugin", "run", "--name", "count", "--capability", "count"];
    for json in [false, true] {
        let arguments = [&["--json"][..usize::from(json)], &run[..]].concat();
        let ran = run_with(program.clone(), &arguments);
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, 0, "{arguments:?}: {stdout}{stderr}");
        for value in ["plain7value", "other7value"] {
            assert!(
                !stdout.contains(value) && !stderr.contains(value),
                "{arguments:?}: {stdout}{stderr}"
            );
        }
        let invalid = stderr.matches("board::record::invalid").count();
        assert!(
            invalid == 2 && stderr.contains(STARRED_TWICE),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}

#[test]
fn a_nested_call_whose_put_warns_twice_and_whose_scan_exits_wrongly_shows_both_warnings_as_stars() {
    nested_put_warns_twice(
        "def count(input):\n    board.call('tally.findings', {})\n    return {}\n",
    );
}

#[test]
fn two_nested_calls_whose_puts_each_warn_once_and_whose_scan_exits_wrongly_show_both_warnings_as_stars()
 {
    nested_put_warns_twice(
        "def count(input):\n    board.call('tally.show', {'loop': '/notes/a'})\n    board.call('tally.show', {'loop': '/notes/b'})\n    return {}\n",
    );
}

#[test]
fn board_check_prints_a_long_reason_by_type_and_size_and_a_short_reason_whole() {
    let token = board_scenario::credentials::github();
    // The token spans characters 195 to 235 of the record's whole message.
    let prefix = r#"fails its schema at "/n": ""#.len();
    let (scenario, _) = holding(&format!("{}{token}", "x".repeat(195 - prefix)));
    let ran = scanned(scenario.workdir(), gitleaks(), None, &["check"], b"");
    let printed = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert_eq!(ran.code, 1, "{printed}");
    let chars: Vec<char> = token.chars().collect();
    for run in chars.windows(8) {
        let run: String = run.iter().collect();
        assert!(!printed.contains(&run), "{printed}");
    }
    assert!(printed.contains("it is a string of"), "{printed}");
    let (scenario, _) = holding("short");
    let ran = scanned(scenario.workdir(), gitleaks(), None, &["check"], b"");
    let printed = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(
        printed.contains(r#""short" is not of type "integer""#),
        "{printed}"
    );
}

/// A type whose `a` has a description holding one double quote, then an
/// integer `b`.
const QUOTED: &str = r#"{"type": "object", "properties": {"a": {"type": "integer", "description": "a 12\" pipe"}, "b": {"type": "integer"}}}"#;

#[test]
fn a_key_after_a_description_with_one_quote_shows_in_no_message_line_or_reason() {
    let key = board_scenario::credentials::aws();
    let scenario = Scenario::board();
    let record = json!({"$type": "lr/count/v1", "a": "s", "b": format!("x\n{key}")}).to_string();
    let held =
        String::from_utf8(canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes())
            .unwrap();
    let files = [
        (".board/types/lr/count/v1.schema.json", QUOTED),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
        .to_string()
        + "\n";
    for (arguments, stdin, code) in [
        (
            &["--json", "put", "--strict", "/notes/a"][..],
            held.as_str(),
            1,
        ),
        (
            &["--json", "put", "--strict", "--batch"][..],
            line.as_str(),
            1,
        ),
        (&["--json", "put", "/notes/a"][..], held.as_str(), 0),
        (&["put", "--batch"][..], line.as_str(), 0),
        (&["check"][..], "", 1),
        (&["--json", "check"][..], "", 1),
    ] {
        let ran = scanned(
            scenario.workdir(),
            gitleaks(),
            None,
            arguments,
            stdin.as_bytes(),
        );
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, code, "{arguments:?}: {stdout}{stderr}");
        assert!(
            !stdout.contains(&key) && !stderr.contains(&key),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}

/// A type whose integer `a` is described with an inch mark, then an
/// integer `n`.
const INCHES: &str = r#"{"type": "object", "properties": {"a": {"type": "integer", "description": "size as 12\""}, "n": {"type": "integer"}}}"#;

#[test]
fn a_key_after_a_value_and_a_description_with_inch_marks_shows_in_no_refusal_or_warning() {
    let key = board_scenario::credentials::aws();
    let scenario = Scenario::board();
    let record = json!({"$type": "lr/count/v1", "a": "12\" screen", "n": format!("x\n{key}")});
    let held = String::from_utf8(canonical_json(&record).into_bytes()).unwrap();
    let files = [
        (".board/types/lr/count/v1.schema.json", INCHES),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    scenario.identified();
    let line = json!({"path": "/notes/a", "record": record}).to_string() + "\n";
    for (arguments, stdin, code) in [
        (&["put", "--strict", "/notes/a"][..], held.as_str(), 1),
        (
            &["--json", "put", "--strict", "--batch"][..],
            line.as_str(),
            1,
        ),
        (&["--json", "put", "/notes/a"][..], held.as_str(), 0),
        (&["put", "--batch"][..], line.as_str(), 0),
    ] {
        let ran = scanned(
            scenario.workdir(),
            gitleaks(),
            None,
            arguments,
            stdin.as_bytes(),
        );
        let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
        assert_eq!(ran.code, code, "{arguments:?}: {stdout}{stderr}");
        assert!(
            !stdout.contains(&key) && !stderr.contains(&key),
            "{arguments:?}: {stdout}{stderr}"
        );
    }
}
