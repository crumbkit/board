//! The `board` command line, run in-process against real repositories.
#![allow(clippy::disallowed_methods, reason = "BASE-5: test code")]

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;

use board_model::{BINARY_NAME, Code, Fields, LogicalPath, ObjectId};
use board_scenario::seed::{Exhibit, NOT_CHECKED, NOT_REPRODUCED, Seed, mount_of};
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use board_cli::RunContext as Context;
use board_cli::report::Output;

/// What a test run recorded: the logical path it started in and the trace
/// of the board it opened.
pub(crate) type Ran = board_cli::run::Traced;

/// Runs `arguments` as the binary does, and records in `ran` what the run
/// recorded.
pub(crate) fn run(
    arguments: impl IntoIterator<Item = OsString>,
    context: &Context,
    stdin: &mut dyn std::io::Read,
    ran: &mut Ran,
) -> Output {
    *ran = Ran::default();
    board_cli::run_traced(arguments, context, stdin, ran)
}

const CONFIG: &str = r#"{"$type": "board/config/v1"}"#;
const TASK_SCHEMA: &str = r#"{
  "type": "object",
  "required": ["title"],
  "properties": {
    "title": {"type": "string"},
    "project": {"type": "string", "format": "board-ref", "x-board-type": "lr/project/v1"}
  }
}"#;

fn board() -> Scenario {
    let scenario = Scenario::board();
    scenario
        .write(
            ".board/types/lr/task/v1.schema.json",
            Item::File(TASK_SCHEMA),
        )
        .write(
            ".board/types/lr/project/v1.schema.json",
            Item::File(r#"{"type": "object"}"#),
        )
        .write(
            "projects/p.json",
            Item::File(r#"{"$type": "lr/project/v1"}"#),
        );
    scenario
}

fn board_in(directory: &Path, arguments: &[&str]) -> Output {
    board_cached(directory, None, arguments)
}

fn board_cached(directory: &Path, cache: Option<&Path>, arguments: &[&str]) -> Output {
    board_with(directory, cache, arguments, b"")
}

/// Runs `board` with `stdin` as its standard input.
fn board_with(directory: &Path, cache: Option<&Path>, arguments: &[&str], stdin: &[u8]) -> Output {
    board_full(directory, cache, None, arguments, stdin)
}

/// Runs `board` with plugins installed in `plugins`.
fn board_full(
    directory: &Path,
    cache: Option<&Path>,
    plugins: Option<&Path>,
    arguments: &[&str],
    stdin: &[u8],
) -> Output {
    let environment = board_plugin::Environment {
        path: Some("/usr/bin:/bin".into()),
        ..board_plugin::Environment::default()
    };
    board_environment(directory, cache, plugins, environment, arguments, stdin)
}

/// Runs `board` with plugins that inherit `environment`.
fn board_environment(
    directory: &Path,
    cache: Option<&Path>,
    plugins: Option<&Path>,
    environment: board_plugin::Environment,
    arguments: &[&str],
    stdin: &[u8],
) -> Output {
    let context = Context {
        cache: cache.map(Path::to_path_buf),
        plugins: plugins.map(Path::to_path_buf),
        environment,
        ..context_in(directory)
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &stdin[..], &mut Ran::default())
}

/// Call handler stored on a [`TestPlugin`].
type TestCall = Box<
    dyn Fn(
            &dyn board_ops::Host,
            &board_model::CapabilityName,
            Value,
        ) -> Result<Value, board_ops::PluginError>
        + Sync,
>;

/// A test plugin built into a test `Context`, without spawning a subprocess.
pub(crate) struct TestPlugin {
    manifest: Value,
    schemas: Vec<(board_model::RecordType, Value)>,
    call: TestCall,
}

impl board_ops::Plugin for TestPlugin {
    fn manifest(&self) -> board_plugin::Manifest {
        board_plugin::Manifest::built_in(self.manifest.clone(), board_validate::Schema::compile)
            .unwrap()
    }

    fn schemas(&self) -> Vec<(board_model::RecordType, Value)> {
        self.schemas.clone()
    }

    fn call(
        &self,
        host: &dyn board_ops::Host,
        capability: &board_model::CapabilityName,
        input: Value,
    ) -> Result<Value, board_ops::PluginError> {
        (self.call)(host, capability, input)
    }
}

/// Builds a leaked `&'static dyn Plugin` from a manifest JSON string, optional
/// `(record_type, schema_json)` pairs, and a call handler.
pub(crate) fn stub_plugin(
    manifest: &str,
    schemas: &[(&str, &str)],
    call: impl Fn(
        &dyn board_ops::Host,
        &board_model::CapabilityName,
        Value,
    ) -> Result<Value, board_ops::PluginError>
    + Sync
    + 'static,
) -> &'static dyn board_ops::Plugin {
    let manifest: Value = serde_json::from_str(manifest).unwrap();
    let schemas = schemas
        .iter()
        .map(|(t, s)| (t.parse().unwrap(), serde_json::from_str(s).unwrap()))
        .collect();
    Box::leak(Box::new(TestPlugin {
        manifest,
        schemas,
        call: Box::new(call),
    }))
}

/// Bundles `plugins` into a `board_ops::BuiltIn` for tests.
pub(crate) fn built_in_plugins(plugins: Vec<&'static dyn board_ops::Plugin>) -> board_ops::BuiltIn {
    board_ops::BuiltIn(Box::leak(plugins.into_boxed_slice()))
}

/// Loads each fixture plugin manifest under `dir/<name>/plugin.json` as an
/// in-process recording `TestPlugin` (writing its request and `BOARD_PLUGIN`
/// beside the manifest, and returning `{"count": 2}`).
pub(crate) fn recording_plugins(dir: &Path) -> board_ops::BuiltIn {
    let mut plugins = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return board_ops::BuiltIn::default();
    };
    let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(path.join("plugin.json")) else {
            continue;
        };
        let Ok(mut manifest) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if let Some(obj) = manifest.as_object_mut() {
            obj.remove("run");
        }
        let dir_for_call = path.clone();
        let types: Vec<String> = manifest["types"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let mut schemas = Vec::new();
        for t in types {
            let schema_path = path.join(format!("types/{t}.schema.json"));
            if let Ok(s) = std::fs::read_to_string(&schema_path)
                && let Ok(v) = serde_json::from_str::<Value>(&s)
            {
                schemas.push((t.parse().unwrap(), v));
            }
        }
        let plugin: &'static dyn board_ops::Plugin = Box::leak(Box::new(TestPlugin {
            manifest,
            schemas,
            call: Box::new(move |host, cap, input| {
                let req = json!({"capability": cap.as_str(), "input": input});
                let _ = std::fs::write(dir_for_call.join("request"), req.to_string());
                let plugin_env = host
                    .settings()
                    .environment
                    .get("BOARD_PLUGIN")
                    .map_or_default(|v| v.to_string_lossy().into_owned());
                let _ = std::fs::write(dir_for_call.join("plugin"), plugin_env);
                Ok(json!({"count": 2}))
            }),
        }));
        plugins.push(plugin);
    }
    built_in_plugins(plugins)
}

/// Runs `board` in `directory` with `built_in` plugins and `stdin`.
pub(crate) fn board_with_plugins(
    directory: &Path,
    built_in: board_ops::BuiltIn,
    arguments: &[&str],
    stdin: &[u8],
) -> Output {
    let context = Context {
        built_in,
        environment: board_plugin::Environment {
            path: Some("/usr/bin:/bin".into()),
            ..board_plugin::Environment::default()
        },
        ..context_in(directory)
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &stdin[..], &mut Ran::default())
}

/// The context of a run in `directory` with no cache, plugins, home or
/// built-in plugins.
pub(crate) fn context_in(directory: &Path) -> Context {
    Context {
        start: directory.to_path_buf(),
        home: None,
        cache: None,
        plugins: None,
        boards: None,
        environment: board_plugin::Environment::default(),
        terminal: false,
        shows_person: false,
        built_in: board_ops::BuiltIn::default(),
    }
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Each answer of a batch document in the order of its keys: crumbkit
/// prints the successes in `data` and the failures in `failures`, each
/// failure with the index of its key.
fn answers(output: &Output) -> Vec<Value> {
    let report = json(output);
    let mut data = report["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter();
    let failures = report["failures"].as_array().cloned().unwrap_or_default();
    let count = data.len() + failures.len();
    (0..count)
        .map(|index| {
            (failures.iter())
                .find(|failure| failure["index"] == index)
                .cloned()
                .unwrap_or_else(|| data.next().unwrap_or_default())
        })
        .collect()
}

/// The one answer in a `board refs --json` run of one path.
fn answer(output: &Output) -> Value {
    assert_eq!(json(output)["schema"], "board/refs-report/v2");
    let answers = answers(output);
    assert_eq!(answers.len(), 1);
    answers[0].clone()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The hint line of a text error.
fn hint_of(output: &Output) -> String {
    let stderr = text(&output.stderr);
    stderr
        .lines()
        .find_map(|line| line.strip_prefix("  help:  "))
        .unwrap_or_default()
        .to_owned()
}

fn code_named(name: &str) -> Code {
    Code::ALL
        .into_iter()
        .find(|code| code.as_str() == name)
        .unwrap_or_else(|| panic!("{name} is not a code"))
}

#[test]
fn help_prints_to_stdout_and_succeeds() {
    let output = board_in(Path::new("."), &["--help"]);
    assert_eq!(output.code, 0);
    assert!(text(&output.stdout).contains("Usage: board"));
}

#[test]
fn the_command_line_names_the_app_through_its_constants() {
    let help = text(&board_in(Path::new("."), &["--help"]).stdout);
    assert!(
        help.starts_with(&format!("{}: ", board_model::DISPLAY_NAME)),
        "{help}"
    );
    assert!(help.contains(&format!("Usage: {BINARY_NAME} ")), "{help}");
    assert_eq!(BINARY_NAME, env!("CARGO_BIN_NAME"));
}

#[test]
fn a_refused_command_line_exits_two() {
    let scenario = board();
    assert_eq!(
        board_in(scenario.workdir(), &["get", "/projects/p"]).code,
        0
    );
    for refused in [
        &["frobnicate"][..],
        &["get"],
        &["get", "projects//p"],
        &["check", "--colour"],
    ] {
        let output = board_in(scenario.workdir(), refused);
        assert_eq!(output.code, 2, "{refused:?}");
        assert_eq!(output.stdout, b"");
        assert_ne!(output.stderr, b"");
    }
}

/// A healthy board prints only the count it checked, and lists every entry
/// with `--healthy`; the same board with one degraded entry fails.
#[test]
fn check_of_a_healthy_board_prints_one_summary_line_and_exits_0() {
    let scenario = board();
    let clean = board_in(scenario.workdir(), &["check"]);
    assert_eq!(clean.code, 0);
    assert_eq!(text(&clean.stdout), "4 entries checked, 0 degraded\n");
    assert!(text(&clean.stderr).starts_with("note: no entry is degraded\n"));
    let report = json(&board_in(scenario.workdir(), &["check", "--json"]));
    assert_eq!(report["data"], json!([]));
    assert_eq!(report["total"], 0);
    assert_eq!(
        report["summary"],
        json!({"checked": 4, "degraded": 0, "findings": 0, "plugins_failed": 0, "left_out": 0})
    );
    let healthy = board_in(scenario.workdir(), &["check", "--healthy"]);
    assert_eq!(healthy.code, 0);
    let printed = text(&healthy.stdout);
    let mut lines = printed.lines();
    assert_eq!(lines.next(), Some("4 entries checked, 0 degraded"));
    assert_eq!(lines.clone().count(), 4, "{printed}");
    assert!(lines.all(|line| line.starts_with("ok ")), "{printed}");
    scenario.write("bad.json", Item::File("{"));
    assert_eq!(board_in(scenario.workdir(), &["check"]).code, 1);
}

/// One degraded entry is the whole default listing, and `--healthy` lists
/// it first with every healthy entry after it. Both runs fail.
#[test]
fn check_lists_only_the_degraded_entry_by_default_and_every_entry_with_healthy() {
    let scenario = board();
    scenario.write("bad.json", Item::File("{"));
    let degraded = board_in(scenario.workdir(), &["check"]);
    assert_eq!(degraded.code, 1);
    assert_eq!(
        text(&degraded.stdout),
        "5 entries checked, 1 degraded\n\
         degraded board::json::parse /bad \
         is invalid: json does not parse: EOF while parsing an object at line 1 column 1\n"
    );
    let report = json(&board_in(scenario.workdir(), &["check", "--json"]));
    assert_eq!(
        report["summary"],
        json!({"checked": 5, "degraded": 1, "findings": 0, "plugins_failed": 0, "left_out": 0, "folders": {"/": 1}})
    );
    assert_eq!(
        (report["total"].clone(), report["truncated"].clone()),
        (json!(1), json!(false))
    );
    let rows = report["data"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["logical"], "/bad");
    let healthy = board_in(scenario.workdir(), &["check", "--healthy"]);
    assert_eq!(healthy.code, 1);
    let printed = text(&healthy.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 6, "{printed}");
    assert!(lines[1].starts_with("degraded board::json::parse /bad "));
    assert!(
        lines[2..].iter().all(|line| line.starts_with("ok ")),
        "{printed}"
    );
    let report = json(&board_in(
        scenario.workdir(),
        &["check", "--healthy", "--json"],
    ));
    assert_eq!(report["total"], 5);
    assert_eq!(report["data"].as_array().unwrap().len(), 5);
}

/// `--all` is the paging flag: it lists every degraded entry and no healthy
/// one, and the note on a cut listing points to it. With `--healthy` it
/// lists every entry, and `--healthy` with `--limit` cuts the whole listing.
#[test]
fn check_all_pages_every_degraded_entry_and_with_healthy_every_entry() {
    let scenario = board();
    scenario
        .write("bad.json", Item::File("{"))
        .write("worse.json", Item::File("["));
    let cut = board_in(scenario.workdir(), &["check", "--limit", "1"]);
    assert_eq!(cut.code, 1);
    let note = text(&cut.stderr);
    assert!(
        note.starts_with("1 of 2 entries; `board check --all` prints every one\n"),
        "{note}"
    );
    let all = json(&board_in(scenario.workdir(), &["check", "--all", "--json"]));
    assert_eq!(
        (all["total"].clone(), all["truncated"].clone()),
        (json!(2), json!(false))
    );
    let rows = all["data"].as_array().unwrap();
    assert!(
        rows.iter().all(|row| row["status"] == "degraded"),
        "{rows:?}"
    );
    let every = json(&board_in(
        scenario.workdir(),
        &["check", "--healthy", "--all", "--json"],
    ));
    assert_eq!(every["total"], 6);
    assert_eq!(every["data"].as_array().unwrap().len(), 6);
    let first = json(&board_in(
        scenario.workdir(),
        &["check", "--healthy", "--limit", "3", "--json"],
    ));
    assert_eq!(
        first["data"].as_array().unwrap()[..],
        every["data"].as_array().unwrap()[..3]
    );
    assert_eq!(
        (first["total"].clone(), first["truncated"].clone()),
        (json!(6), json!(true))
    );
    assert_eq!(
        first["summary"],
        json!({"checked": 6, "degraded": 2, "findings": 0, "plugins_failed": 0, "left_out": 0, "folders": {"/": 2}})
    );
}

/// The row declares the columns a table shows, so flightdeck shows where an
/// entry is, what it is, its code and its hint.
#[test]
fn check_declares_the_columns_logical_kind_code_and_hint() {
    let scenario = board();
    let help = text(&board_in(scenario.workdir(), &["check", "--help"]).stdout);
    assert!(
        help.contains("Columns:\n  logical\n  kind\n  code\n  hint\n"),
        "{help}"
    );
    let listed = json(&board_in(
        scenario.workdir(),
        &["commands", "list", "check", "--json", "--full"],
    ));
    let columns: Vec<&str> = listed["data"][0]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|column| column["name"].as_str().unwrap())
        .collect();
    assert_eq!(columns, ["logical", "kind", "code", "hint"]);
}

#[test]
fn check_json_is_a_check_report() {
    let scenario = board();
    scenario.write("bad.json", Item::File("{"));
    let output = board_in(scenario.workdir(), &["check", "--json"]);
    let report = json(&output);
    assert_eq!(report["schema"], "board/check-report/v3");
    assert_eq!(report["summary"]["degraded"], 1);
    let bad = report["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"] == "bad.json")
        .unwrap();
    assert_eq!(bad["status"], "degraded");
    assert_eq!(bad["code"], "board::json::parse");
    assert_eq!(bad["kind"], "json");
    assert_eq!(bad["logical"], "/bad");
}

#[test]
fn check_says_where_and_why_an_entry_is_degraded_and_how_many_failures_it_has() {
    let scenario = board();
    scenario
        .write(
            "tasks/t5.json",
            Item::File(r#"{"$type": "lr/task/v1", "title": 5}"#),
        )
        .write(
            "tasks/t6.json",
            Item::File(r#"{"$type": "lr/task/v1", "title": 5, "project": 1}"#),
        )
        .write("tasks/t7.json", Item::File(r#"{"$type": "lr/task/v1"}"#))
        .write(
            "tasks/t8.json",
            Item::File(r#"{"$type": "lr/task/v1", "title": "t", "project": "/nowhere"}"#),
        )
        .write(
            "tasks/t9.json",
            Item::File(r#"{"$type": "lr/task/v1", "title": "t", "project": "/projects/p"}"#),
        )
        .write(
            "tasks/t10.json",
            Item::File(r#"{"$type": "lr/task/v1", "title": "t", "project": "a//b"}"#),
        );
    let output = board_in(scenario.workdir(), &["check", "--healthy"]);
    let lines = text(&output.stdout);
    for line in [
        r#"degraded board::record::invalid /tasks/t5 fails its schema at "/title": 5 is not of type "string""#,
        r#"degraded board::record::invalid /tasks/t6 fails its schema at "/project": 1 is not of type "string" (and 1 more)"#,
        r#"degraded board::record::invalid /tasks/t7 fails its schema at its root: "title" is a required property"#,
        r#"degraded board::ref::malformed /tasks/t10 holds a reference at "/project": "a//b" is not a logical path"#,
        r#"degraded board::ref::dangling /tasks/t8 holds a reference at "/project": nothing is at /nowhere"#,
        "ok /tasks/t9",
    ] {
        assert!(
            lines.lines().any(|printed| printed == line),
            "{line}\n{lines}"
        );
    }
    let report = json(&board_in(
        scenario.workdir(),
        &["check", "--json", "--healthy"],
    ));
    let entry = |path: &str| {
        report["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == path)
            .unwrap()
            .clone()
    };
    let t6 = entry("tasks/t6.json");
    assert_eq!(t6["pointer"], "/project");
    assert_eq!(
        t6["reason"],
        r#"fails its schema at "/project": 1 is not of type "string""#
    );
    assert_eq!(t6["failures"], 2);
    let t9 = entry("tasks/t9.json");
    assert_eq!(t9.get("pointer"), None);
    assert_eq!(t9.get("reason"), None);
}

#[test]
fn get_prints_the_stored_bytes_and_json_adds_where_they_are() {
    let scenario = board();
    let stored = "{ \"$type\": \"lr/project/v1\", \"name\": \"q\" }\n";
    scenario.write("projects/q.json", Item::File(stored)).write(
        "l.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/projects/q"}"#),
    );
    let plain = board_in(scenario.workdir(), &["get", "/l"]);
    assert_eq!((plain.code, text(&plain.stdout)), (0, stored.to_owned()));
    let report = get::got(&board_in(scenario.workdir(), &["get", "/l", "--json"]));
    assert_eq!(report["record"]["name"], "q");
    assert_eq!(report["location"]["display"], "/projects/q");
    assert_eq!(report["location"]["path"], "projects/q.json");
    assert_eq!(report["location"]["source"], "worktree");
    assert_eq!(report["location"]["pointers"][0]["path"], "l.json");
}

#[test]
fn get_json_names_why_bytes_that_do_not_parse_are_not_a_record_and_gives_its_parsed_twin_its_record()
 {
    let scenario = board();
    scenario
        .write("torn.json", Item::File(r#"{"$type": "lr/project/v1", "#))
        .write("whole.json", Item::File(r#"{"$type": "lr/project/v1"}"#));
    let torn = board_in(scenario.workdir(), &["get", "/torn", "--json"]);
    assert_eq!(torn.code, 0);
    let answer = get::got(&torn);
    assert_eq!(answer["code"], "board::json::parse");
    assert_eq!(answer["record"], Value::Null);
    assert_eq!(answer["text"], r#"{"$type": "lr/project/v1", "#);
    assert!(answer["blob"].is_string());
    let whole = board_in(scenario.workdir(), &["get", "/whole", "--json"]);
    assert_eq!(whole.code, 0);
    let answer = get::got(&whole);
    assert_eq!(answer["record"]["$type"], "lr/project/v1");
    assert_eq!(answer["code"], Value::Null);
}

#[test]
fn get_prints_a_files_bytes_and_json_gives_them_with_why_it_is_not_a_record() {
    let scenario = board();
    scenario.write("notes.md", Item::File("# n\n"));
    let plain = board_in(scenario.workdir(), &["get", "/notes.md"]);
    assert_eq!((plain.code, text(&plain.stdout)), (0, "# n\n".to_owned()));
    let document = board_in(scenario.workdir(), &["get", "/notes.md", "--json"]);
    assert_eq!(document.code, 0);
    let answer = get::got(&document);
    assert_eq!(answer["code"], "board::record::not_a_record");
    assert_eq!(answer["text"], "# n\n");
    scenario.write("bad.json", Item::File(r#"{"$type": "task"}"#));
    let broken = board_in(scenario.workdir(), &["get", "/bad"]);
    assert_eq!(broken.code, 0);
    let broken = board_in(scenario.workdir(), &["get", "/bad", "--json"]);
    assert_eq!(get::got(&broken)["code"], "board::record::bad_type");
    let record = board_in(scenario.workdir(), &["get", "/projects/p", "--json"]);
    assert_eq!(record.code, 0);
    assert_eq!(get::got(&record)["record"]["$type"], "lr/project/v1");
}

#[test]
fn get_refuses_a_path_beside_an_invalid_pointer_with_the_code_check_gives_it() {
    let scenario = board();
    scenario
        .write("x.json", Item::File("{}"))
        .write("x/c.json", Item::File("{}"));
    let get = board_in(scenario.workdir(), &["get", "/x/c"]);
    assert_eq!((get.code, text(&get.stdout)), (0, "{}".to_owned()));
    assert!(
        text(&board_in(scenario.workdir(), &["check", "--healthy"]).stdout).contains("ok /x/c\n")
    );
    scenario.write(
        "x.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/a", "repo": "r"}"#),
    );
    let get = board_in(scenario.workdir(), &["get", "/x/c", "--json"]);
    assert_eq!(get::got(&get)["code"], Code::PathShadowed.as_str());
    let check = text(&board_in(scenario.workdir(), &["check"]).stdout);
    assert!(
        check.contains("degraded board::path::shadowed x/c.json\n"),
        "{check}"
    );
}

#[test]
fn init_makes_a_repository_a_board_and_says_what_to_run_next() {
    let scenario = Scenario::new();
    let refused = board_in(scenario.workdir(), &["check"]);
    assert_eq!(refused.code, 1);
    let created = board_in(scenario.workdir(), &["init"]);
    assert_eq!(created.code, 0);
    assert!(text(&created.stdout).starts_with("created .board/board.json in "));
    assert!(!text(&created.stdout).contains("next:"));
    assert!(text(&created.stderr).starts_with("next: run `board check`"));
    assert_eq!(board_in(scenario.workdir(), &["check"]).code, 0);
    let fresh = Scenario::new();
    let created = board_in(fresh.workdir(), &["init", "--json"]);
    assert_eq!(json(&created)["data"]["created"], true);
    assert_eq!(
        text(&created.stderr),
        "",
        "the JSON document leaves the note out"
    );
    let again = board_in(scenario.workdir(), &["init"]);
    assert!(text(&again.stdout).ends_with(" is already a board\n"));
    assert_eq!(text(&again.stderr), "");
    let again = json(&board_in(scenario.workdir(), &["init", "--json"]));
    assert_eq!(again["schema"], "board/init-report/v2");
    assert_eq!(again["data"]["created"], false);
}

#[test]
fn init_outside_a_repository_says_to_run_git_init_and_inside_one_succeeds() {
    let outside = tempfile::tempdir().unwrap();
    let refused = board_in(outside.path(), &["init"]);
    assert_eq!(refused.code, 1);
    assert!(text(&refused.stderr).contains("run `git init` first"));
    assert_eq!(board_in(Scenario::new().workdir(), &["init"]).code, 0);
}

#[test]
fn check_outside_a_repository_hints_git_init_and_in_a_repository_without_a_board_hints_board_init()
{
    let outside = tempfile::tempdir().unwrap();
    let refused = json(&board_in(outside.path(), &["check", "--json"]));
    assert_eq!(refused["code"], "board::config::not_found");
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.starts_with("run `git init` first"), "{hint}");
    assert!(!hint.contains("board init"), "{hint}");
    let repository = Scenario::new();
    let refused = json(&board_in(repository.workdir(), &["check", "--json"]));
    assert_eq!(refused["code"], "board::config::not_found");
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("`board init` makes it a board"), "{hint}");
}

#[test]
fn ls_lists_directories_and_entries() {
    let scenario = board();
    scenario.write("projects/sub/x.md", Item::File(""));
    let output = board_in(scenario.workdir(), &["ls", "/projects"]);
    assert_eq!(output.code, 0);
    assert_eq!(
        text(&output.stdout),
        "/projects:\nrecord ok /projects/p\ndirectory /projects/sub/\n"
    );
    let report = json(&board_in(
        scenario.workdir(),
        &["ls", "/projects", "--json"],
    ));
    assert_eq!(report["schema"], "board/ls-report/v2");
    assert_eq!(report["data"][1]["kind"], "directory");
}

#[test]
fn a_failure_is_an_error_line_or_an_error_document() {
    let scenario = board();
    let plain = board_in(scenario.workdir(), &["get", "/missing"]);
    assert_eq!(plain.code, 1);
    assert_eq!(plain.stdout, b"");
    assert_eq!(
        text(&plain.stderr),
        "error: nothing is at /missing\n\
         \x20 key:   /missing (index 0)\n\
         \x20 help:  run `board ls /` to see what is there; paths leave out `.json`\n\
         \x20 code:  board::path::not_found\n"
    );
    let document = board_in(scenario.workdir(), &["get", "/missing", "--json"]);
    assert_eq!(document.code, 1);
    let error = get::got(&document);
    assert_eq!(error["key"], "/missing");
    assert_eq!(error["code"], "board::path::not_found");
    assert_eq!(
        error["recovery"]["text"],
        Code::PathNotFound.hint(&Fields {
            ancestor: Some(LogicalPath::root()),
            ..Fields::at(&"/missing".parse().unwrap())
        })
    );
}

/// Every entry `check --json` reports, as an exhibit, sorted by path.
fn exhibits(report: &Value) -> Vec<Exhibit> {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let reported = report["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| Exhibit {
            logical: text(&entry["logical"]),
            path: text(&entry["path"]).unwrap(),
            code: text(&entry["code"]).map(|code| code_named(&code)),
        })
        .collect();
    by_path(reported)
}

fn by_path(mut exhibits: Vec<Exhibit>) -> Vec<Exhibit> {
    exhibits.sort_by(|a, b| (&a.logical, &a.path).cmp(&(&b.logical, &b.path)));
    exhibits
}

/// Every code but those the seed lists as never given by `check` has an
/// exhibit, so a new code fails here until it has one or a reason.
#[test]
fn the_seed_board_has_an_exhibit_for_every_code_check_can_give() {
    let seed = Seed::new();
    let exhibited: BTreeSet<&str> = seed
        .exhibits
        .iter()
        .filter_map(|exhibit| exhibit.code.map(Code::as_str))
        .collect();
    let checkable: BTreeSet<&str> = Code::ALL
        .iter()
        .filter(|code| !NOT_CHECKED.iter().any(|(never, _)| never == *code))
        .map(|code| code.as_str())
        .collect();
    assert_eq!(exhibited, checkable);
}

/// The seed board checks with exactly the codes it describes, from a cold
/// index, a warm one and one in memory.
#[test]
fn check_gives_each_seed_exhibit_its_code_from_a_warm_index_and_a_cold_one() {
    let seed = Seed::new();
    let cache = tempfile::tempdir().unwrap();
    let dir = seed.board.workdir();
    let arguments = ["check", "--json", "--healthy", "--all"];
    let cold = json(&board_cached(dir, Some(cache.path()), &arguments));
    // A warm check hashes, parses and writes nothing, and opens only the
    // schema it could not read.
    let rechecked = board_ops::Board::open(dir, None)
        .unwrap()
        .check(None, Some(cache.path()))
        .unwrap();
    assert_eq!(
        (
            rechecked.work.hashed,
            rechecked.work.parsed,
            rechecked.work.wrote
        ),
        (0, 0, false),
        "the cold run left the index warm"
    );
    let warm = json(&board_cached(dir, Some(cache.path()), &arguments));
    let memory = json(&board_cached(dir, None, &arguments));
    assert_eq!(warm["data"], cold["data"]);
    assert_eq!(memory["data"], cold["data"]);
    let reported = exhibits(&cold);
    let described = by_path(seed.exhibits);
    let degraded = |exhibits: &[Exhibit]| -> Vec<Exhibit> {
        exhibits
            .iter()
            .filter(|exhibit| exhibit.code.is_some())
            .cloned()
            .collect()
    };
    assert_eq!(degraded(&reported), degraded(&described));
    let unreported: Vec<&Exhibit> = described
        .iter()
        .filter(|exhibit| !reported.contains(exhibit))
        .collect();
    assert!(
        unreported.is_empty(),
        "described but not reported: {unreported:?}"
    );
}

#[test]
fn check_says_on_stderr_when_the_index_is_in_memory() {
    let scenario = board();
    let cache = tempfile::tempdir().unwrap();
    let kept = board_cached(scenario.workdir(), Some(cache.path()), &["check"]);
    assert_eq!(kept.code, 0);
    assert_eq!(text(&kept.stderr), "note: no entry is degraded\n");
    let memory = board_cached(scenario.workdir(), None, &["check"]);
    assert_eq!(memory.stdout, kept.stdout);
    assert_eq!(
        text(&memory.stderr),
        "note: no entry is degraded\n\
         note: the index is in memory for this run: there is no cache directory\n"
    );
}

#[test]
fn ls_says_on_stderr_when_the_index_is_in_memory() {
    let scenario = board();
    let cache = tempfile::tempdir().unwrap();
    let kept = board_cached(scenario.workdir(), Some(cache.path()), &["ls"]);
    assert_eq!(kept.code, 0);
    assert_eq!(text(&kept.stderr), "");
    let memory = board_cached(scenario.workdir(), None, &["ls"]);
    assert_eq!(memory.stdout, kept.stdout);
    assert_eq!(
        text(&memory.stderr),
        "note: the index is in memory for this run: there is no cache directory\n"
    );
}

/// Runs `ls` once, removes the cache root's tag, then runs `ls` again
/// with the root unwritable when `locked`, and gives what that printed on
/// stderr.
fn ls_under_cache_root(locked: bool) -> (u8, String) {
    use std::os::unix::fs::PermissionsExt as _;
    let scenario = board();
    let cache = tempfile::tempdir().unwrap();
    board_cached(scenario.workdir(), Some(cache.path()), &["ls"]);
    let board = cache.path().join("board");
    std::fs::remove_file(board.join("CACHEDIR.TAG")).unwrap();
    let mode = |mode| std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(&board, mode(if locked { 0o500 } else { 0o700 })).unwrap();
    let output = board_cached(scenario.workdir(), Some(cache.path()), &["ls"]);
    std::fs::set_permissions(&board, mode(0o700)).unwrap();
    (output.code, text(&output.stderr))
}

#[test]
fn a_run_under_an_unwritable_cache_root_warns_that_it_is_unmarked_and_still_succeeds() {
    let (code, stderr) = ls_under_cache_root(true);
    assert_eq!(code, 0);
    assert!(
        stderr.starts_with("warning: board::cache::unmarked: the cache directory "),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
}

#[test]
fn a_run_under_a_writable_cache_root_warns_nothing() {
    assert_eq!(ls_under_cache_root(false), (0, String::new()));
}

/// crumbkit's JSON document has no place for a note, so Board prints the
/// index's note on stderr after it, as it does in text.
#[test]
fn a_json_report_says_on_stderr_when_the_index_is_in_memory_and_nothing_when_it_is_kept() {
    let scenario = board();
    let cache = tempfile::tempdir().unwrap();
    let lines: [&[&str]; 4] = [
        &["check", "--json"],
        &["ls", "--json"],
        &["query", "SELECT 1", "--json"],
        &["refs", "/projects/p", "--json"],
    ];
    for words in lines {
        let kept = board_cached(scenario.workdir(), Some(cache.path()), words);
        assert_eq!(text(&kept.stderr), "", "{words:?}");
        let memory = board_cached(scenario.workdir(), None, words);
        assert_eq!(memory.stdout, kept.stdout, "{words:?}");
        assert_eq!(
            text(&memory.stderr),
            "note: the index is in memory for this run: there is no cache directory\n",
            "{words:?}"
        );
    }
}

#[test]
fn check_names_a_mounted_entry_by_its_logical_path_and_its_source() {
    let library = Scenario::new();
    let commit = library.commit(&[("notes/a.md", "a")]);
    let scenario = board();
    scenario.write(
        "vendor/lib.json",
        Item::File(&mount_of(library.workdir().to_str().unwrap(), commit)),
    );
    let output = board_in(scenario.workdir(), &["check", "--healthy"]);
    assert!(text(&output.stdout).contains("ok /vendor/lib/notes/a.md\n"));
    assert!(text(&output.stdout).contains("ok /vendor/lib\n"));
    let report = json(&board_in(
        scenario.workdir(),
        &["check", "--json", "--healthy"],
    ));
    let entry = report["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"] == "notes/a.md")
        .unwrap();
    assert_eq!(entry["source"], commit.to_string());
    assert_eq!(entry["logical"], "/vendor/lib/notes/a.md");
}

/// A board that mounts a library at `/lib`, whose mounted commit holds the
/// pointer `peer`, and `beside` at `/beside` when it is given.
fn mounting_peer(library: &Scenario, peer: &str, beside: Option<&str>) -> Scenario {
    let commit = library.commit(&[("a.json", "{}"), ("peer.json", peer)]);
    let scenario = board();
    let repo = library.workdir().to_str().unwrap();
    scenario.write("lib.json", Item::File(&mount_of(repo, commit)));
    if let Some(beside) = beside {
        scenario.write("beside.json", Item::File(beside));
    }
    scenario
}

/// The degraded entries of `check --json --all` in `scenario`, as their
/// logical path, code and reason.
fn degraded_entries(scenario: &Scenario) -> Vec<(Value, Value, Value)> {
    let report = json(&board_in(scenario.workdir(), &["check", "--json", "--all"]));
    (report["data"].as_array().unwrap().iter())
        .map(|entry| {
            let field = |name: &str| entry[name].clone();
            (field("logical"), field("code"), field("reason"))
        })
        .collect()
}

#[test]
fn check_reports_a_mount_of_a_board_above_it_as_a_cycle_and_a_board_mounted_twice_beside_it_as_ok()
{
    let library = Scenario::new();
    let repo = library.workdir().to_str().unwrap();
    let earlier = library.commit(&[("earlier.json", "{}")]);
    let refused = mounting_peer(&library, &mount_of(repo, earlier), None);
    assert_eq!(
        degraded_entries(&refused),
        [(
            Value::from("/lib/peer"),
            Value::from("board::mount::cycle"),
            Value::from(
                "mounts the repository of the board at /lib, which already holds this mount, \
                 so the board is not walked again"
            ),
        )]
    );
    let other = Scenario::new();
    let (first, second) = (
        other.commit(&[("o.json", "{}")]),
        other.commit(&[("o2.json", "{}")]),
    );
    let other_repo = other.workdir().to_str().unwrap();
    let admitted = mounting_peer(
        &library,
        &mount_of(other_repo, first),
        Some(&mount_of(other_repo, second)),
    );
    assert_eq!(degraded_entries(&admitted), []);
    let report = json(&board_in(
        admitted.workdir(),
        &["check", "--json", "--healthy"],
    ));
    let logical: Vec<&str> = (report["data"].as_array().unwrap().iter())
        .filter_map(|entry| entry["logical"].as_str())
        .collect();
    for walked in ["/lib/peer/o", "/beside/o2"] {
        assert!(logical.contains(&walked), "{walked}: {logical:?}");
    }
}

/// `scenario` with `url` as its `origin`.
fn originating(scenario: &Scenario, url: &str) {
    let remote = format!("[remote \"origin\"]\n\turl = {url}\n");
    scenario.write(".git/config", Item::Appended(&remote));
}

#[test]
fn a_warm_index_reports_a_mount_cycle_that_begins_between_runs_as_a_cold_one_does() {
    let clone = Scenario::new();
    originating(&clone, "https://github.com/example-org/r.git");
    let cloned = clone.commit(&[("k.json", "{}")]);
    let library = Scenario::new();
    let peer = mount_of(clone.workdir().to_str().unwrap(), cloned);
    let scenario = mounting_peer(&library, &peer, None);
    let cache = tempfile::tempdir().unwrap();
    let arguments = ["check", "--json", "--all"];
    let run = |cache: Option<&Path>| json(&board_cached(scenario.workdir(), cache, &arguments));
    assert_eq!(run(Some(cache.path()))["data"], json!([]));
    // The root now has the clone's origin, so the clone repeats it.
    originating(&scenario, "git@github.com:example-org/r");
    let warm = run(Some(cache.path()));
    assert_eq!(warm["data"], run(None)["data"]);
    assert_eq!(warm["data"][0]["logical"], "/lib/peer");
    assert_eq!(warm["data"][0]["code"], "board::mount::cycle");
}

#[test]
fn query_prints_its_columns_then_one_json_row_per_line() {
    let scenario = board();
    let output = board_in(
        scenario.workdir(),
        &[
            "query",
            "SELECT path, status FROM entries WHERE path LIKE 'projects/%'",
        ],
    );
    assert_eq!(output.code, 0);
    assert_eq!(
        text(&output.stdout),
        "[\"path\",\"status\"]\n[\"projects/p.json\",\"ok\"]\n"
    );
    let report = json(&board_in(
        scenario.workdir(),
        &[
            "query",
            "SELECT path FROM entries",
            "--limit",
            "1",
            "--json",
        ],
    ));
    assert_eq!(report["schema"], "board/query-report/v2");
    assert_eq!(report["data"].as_array().unwrap().len(), 1);
    assert_eq!(report["truncated"], true);
}

#[test]
fn a_limit_outside_one_to_ten_thousand_is_refused_and_the_bounds_are_admitted() {
    let scenario = board();
    let run =
        |limit: &str| board_in(scenario.workdir(), &["query", "SELECT 1", "--limit", limit]).code;
    assert_eq!(run("1"), 0);
    assert_eq!(run("10000"), 0);
    assert_eq!(run("0"), 2);
    assert_eq!(run("10001"), 2);
}

#[test]
fn sql_that_cannot_run_fails_with_its_code_and_a_read_succeeds() {
    let scenario = board();
    let refused = json(&board_in(
        scenario.workdir(),
        &["query", "DELETE FROM main.blobs", "--json"],
    ));
    assert_eq!(refused["code"], "board::query::invalid");
    let admitted = board_in(scenario.workdir(), &["query", "SELECT count(*) FROM blobs"]);
    assert_eq!(admitted.code, 0);
}

#[test]
fn refs_prints_what_a_record_reaches_and_what_reaches_it() {
    let scenario = board();
    scenario.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a", "project": "/projects/p"}"#),
    );
    let from = board_in(scenario.workdir(), &["refs", "/tasks/a"]);
    assert_eq!(text(&from.stdout), "from /project /projects/p ok\n");
    let to = board_in(scenario.workdir(), &["refs", "/projects/p"]);
    assert_eq!(text(&to.stdout), "to /tasks/a /project\n");
    let report = answer(&board_in(
        scenario.workdir(),
        &["refs", "/projects/p", "--json"],
    ));
    assert_eq!(report["to"][0]["pointers"][0], "/project");
}

#[test]
fn refs_json_is_one_report_whose_answers_match_their_golden_bytes() {
    let scenario = board();
    scenario.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a", "project": "/projects/p"}"#),
    );
    let ran = board_in(
        scenario.workdir(),
        &["refs", "/tasks/a", "/tasks/zz", "--json"],
    );
    assert_eq!(
        (ran.code, ran.error.as_deref()),
        (1, Some("board::path::not_found"))
    );
    let root = std::fs::canonicalize(scenario.workdir()).unwrap();
    let printed = text(&ran.stdout).replace(&root.display().to_string(), "<root>");
    assert_eq!(printed, GOLDEN_REFS);
}

/// `board refs /tasks/a /tasks/zz --json`, with the board's root as `<root>`.
const GOLDEN_REFS: &str = r#"{"schema":"board/refs-report/v2","data":[{"from":[{"link":false,"location":{"display":"/projects/p","path":"projects/p.json","pointers":[],"repository":"<root>","source":"worktree"},"pointer":"/project","status":"ok","target":"/projects/p"}],"location":{"display":"/tasks/a","path":"tasks/a.json","pointers":[],"repository":"<root>","source":"worktree"},"missing":null,"to":[],"total":1,"truncated":false}],"failures":[{"key":"/tasks/zz","index":1,"code":"board::path::not_found","message":"nothing is at /tasks/zz","fields":{"ancestor":"/tasks","path":"/tasks/zz"},"recovery":{"kind":"hint","text":"run `board ls /tasks` to see what is there; paths leave out `.json`"}}]}
"#;

#[test]
fn refs_of_several_paths_answers_each_as_alone_and_one_that_names_nothing_fails_the_run() {
    let scenario = board();
    scenario.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a", "project": "/projects/p"}"#),
    );
    let cache = tempfile::tempdir().unwrap();
    let run = |arguments: &[&str]| board_cached(scenario.workdir(), Some(cache.path()), arguments);
    let admitted = run(&["refs", "/tasks/a", "/projects/p"]);
    assert_eq!(admitted.code, 0);
    assert_eq!(
        text(&admitted.stdout),
        "==> /tasks/a <==\nfrom /project /projects/p ok\n\n==> /projects/p <==\nto /tasks/a /project\n"
    );
    assert_eq!(text(&admitted.stderr), "");
    let refused = run(&["refs", "/tasks/a", "/tasks/zz", "/projects/p"]);
    assert_eq!(refused.code, 1);
    assert_eq!(refused.error.as_deref(), Some("board::path::not_found"));
    assert_eq!(text(&refused.stdout), text(&admitted.stdout));
    let alone = text(&run(&["refs", "/tasks/zz"]).stderr);
    assert_eq!(
        text(&refused.stderr),
        alone.replacen("(index 0)", "(index 1)", 1),
        "the refusal is printed as it is alone, but for the index of its path"
    );
    assert!(
        alone.starts_with("error: nothing is at /tasks/zz\n"),
        "{alone}"
    );
    let ran = run(&[
        "refs",
        "/tasks/a",
        "/tasks/zz",
        "/projects/p",
        "--limit",
        "1",
        "--json",
    ]);
    assert_eq!(
        (ran.code, ran.error.as_deref()),
        (1, Some("board::path::not_found"))
    );
    assert_eq!(json(&ran)["schema"], "board/refs-report/v2");
    let alone: Vec<Value> = ["/tasks/a", "/tasks/zz", "/projects/p"]
        .iter()
        .map(|path| answer(&run(&["refs", path, "--limit", "1", "--json"])))
        .collect();
    let mut merged = answers(&ran);
    assert_eq!(merged[1]["code"], "board::path::not_found");
    // A failure names its key's index in the run, which alone is 0.
    merged[1]["index"] = 0.into();
    assert_eq!(merged, alone);
}

#[test]
fn refs_of_several_refused_paths_names_each_path_and_its_index_in_its_refusal() {
    let scenario = board();
    let cache = tempfile::tempdir().unwrap();
    let run = |arguments: &[&str]| board_cached(scenario.workdir(), Some(cache.path()), arguments);
    let mut expected = String::new();
    for (index, path) in ["/tasks/zz", "/projects/p.json"].iter().enumerate() {
        let alone = text(&run(&["refs", path]).stderr);
        assert!(
            alone.contains(&format!("\n  key:   {path} (index 0)\n")),
            "{alone}"
        );
        expected += &alone.replacen("(index 0)", &format!("(index {index})"), 1);
    }
    let refused = run(&["refs", "/tasks/zz", "/projects/p.json"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (1, Some("board::path::not_found"))
    );
    assert_eq!(text(&refused.stderr), expected);
    let admitted = run(&["refs", "/projects/p", "/projects/p"]);
    assert_eq!((admitted.code, admitted.error.as_deref()), (0, None));
}

#[test]
fn refs_answers_at_most_max_limit_paths_and_refuses_one_more() {
    let scenario = board();
    scenario.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a", "project": "/projects/p"}"#),
    );
    let cache = tempfile::tempdir().unwrap();
    let run = |count: usize| {
        let mut arguments = vec!["refs"];
        arguments.extend(std::iter::repeat_n("/tasks/a", count));
        board_cached(scenario.workdir(), Some(cache.path()), &arguments)
    };
    let admitted = run(board_ops::MAX_LIMIT);
    assert_eq!((admitted.code, admitted.error.as_deref()), (0, None));
    let headers = text(&admitted.stdout).matches("==> /tasks/a <==").count();
    assert_eq!(headers, board_ops::MAX_LIMIT);
    let refused = run(board_ops::MAX_LIMIT + 1);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert_eq!(text(&refused.stdout), "");
    assert!(
        text(&refused.stderr).starts_with(
            "error: refs was given more than 10000 paths, and one run answers at most 10000\n"
        ),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(
        hint_of(&refused),
        "split the paths over several runs of at most 10000 each"
    );
}

#[test]
fn refs_of_several_paths_names_each_path_in_its_note_and_limits_each_on_its_own() {
    let scenario = board();
    scenario.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a", "project": "/projects/p"}"#),
    );
    scenario.write(
        "tasks/b.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "b", "project": "/projects/p"}"#),
    );
    let cache = tempfile::tempdir().unwrap();
    let output = board_cached(
        scenario.workdir(),
        Some(cache.path()),
        &[
            "refs",
            "/projects/p",
            "/tasks/a",
            "--missing",
            "/tasks/new.md",
            "--limit",
            "1",
        ],
    );
    assert_eq!(output.code, 0);
    assert_eq!(
        text(&output.stdout),
        "==> /projects/p <==\nto /tasks/a /project\n\n==> /tasks/a <==\nfrom /project /projects/p ok\n\n\
         ==> /tasks/new.md <==\n"
    );
    assert_eq!(
        text(&output.stderr),
        "note: /projects/p: showing 1 of 2 references from and to the record; --limit <n> (at most 10000) or --all shows more\n\
         note: /tasks/new.md: nothing is there yet; a file there would be /tasks/new.md, at tasks/new.md\n"
    );
}

#[test]
fn refs_missing_prints_where_a_new_file_would_be_and_without_it_refuses() {
    let scenario = board();
    scenario.write(
        "links/l.json",
        Item::File(r#"{"$type": "board/mount/v1", "path": "/projects"}"#),
    );
    let refused = answer(&board_in(
        scenario.workdir(),
        &["refs", "/links/l/new.md", "--json"],
    ));
    assert_eq!(refused["code"], "board::path::not_found");
    let report = answer(&board_in(
        scenario.workdir(),
        &["refs", "--missing", "/links/l/new.md", "--json"],
    ));
    assert_eq!(report["location"]["display"], "/projects");
    assert_eq!(
        report["missing"],
        serde_json::json!({"segments": ["new.md"], "path": "projects/new.md", "display": "/projects/new.md"})
    );
    let shown = board_in(
        scenario.workdir(),
        &["refs", "--missing", "/links/l/new.md"],
    );
    assert_eq!(shown.code, 0);
    assert_eq!(
        text(&shown.stderr),
        "note: nothing is there yet; a file there would be /projects/new.md, at projects/new.md\n"
    );
    let present = answer(&board_in(
        scenario.workdir(),
        &["refs", "--missing", "/projects/p", "--json"],
    ));
    assert_eq!(present["missing"], Value::Null);
}

#[test]
fn refs_missing_names_the_mounted_board_a_new_file_would_be_in() {
    let library = Scenario::new();
    let commit = library.commit(&[("docs/a.md", "text")]);
    let scenario = board();
    scenario.write(
        "vendor/lib.json",
        Item::File(&format!(
            r#"{{"$type": "board/mount/v1", "repo": "{}", "follow": "main", "commit": "{commit}"}}"#,
            library.path()
        )),
    );
    let mounted = board_in(
        scenario.workdir(),
        &["refs", "--missing", "/vendor/lib/docs/new.md"],
    );
    assert_eq!(mounted.code, 0, "{}", text(&mounted.stderr));
    let repository = std::fs::canonicalize(library.path()).unwrap();
    assert_eq!(
        text(&mounted.stderr),
        format!(
            "note: nothing is there yet; a file there would be /vendor/lib/docs/new.md, at docs/new.md in the board mounted from {} at commit {commit}\n",
            repository.display()
        )
    );
    let own = board_in(scenario.workdir(), &["refs", "--missing", "/docs/new.md"]);
    assert_eq!(
        text(&own.stderr),
        "note: nothing is there yet; a file there would be /docs/new.md, at docs/new.md\n"
    );
}

#[test]
fn refs_missing_refuses_an_existing_record_named_by_its_file_with_a_hint_and_admits_a_new_one() {
    let scenario = board();
    let refused = answer(&board_in(
        scenario.workdir(),
        &["refs", "--missing", "/projects/p.json", "--json"],
    ));
    assert_eq!(refused["code"], "board::path::not_found");
    assert_eq!(
        refused["recovery"]["text"],
        "a logical path leaves out .json: try `board refs /projects/p`"
    );
    let admitted = answer(&board_in(
        scenario.workdir(),
        &["refs", "--missing", "/projects/new.json", "--json"],
    ));
    assert_eq!(admitted["missing"]["path"], "projects/new.json");
}

#[test]
fn put_writes_the_record_on_stdin_and_reports_where() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let record = br#"{"title": "a", "$type": "lr/task/v1"}"#;
    let output = board_with(scenario.workdir(), None, &["put", "/tasks/a"], record);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let blob = scenario.blob("{\n  \"$type\": \"lr/task/v1\",\n  \"title\": \"a\"\n}\n");
    assert_eq!(text(&output.stdout), format!("wrote /tasks/a {blob}\n"));
    let again = json(&board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a", "--expect", &blob.to_string(), "--json"],
        record,
    ));
    assert_eq!(again["schema"], "board/put-report/v3");
    assert_eq!(again["data"]["writes"][0]["previous"], blob.to_string());
    assert_eq!(again["data"]["writes"][0]["display"], "/tasks/a");
    assert_eq!(again["data"]["commit"], Value::Null);
}

#[test]
fn rm_removes_the_file_and_reports_its_path_and_blob_and_a_stale_expect_removes_nothing() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let blob = scenario.blob(r#"{"$type": "lr/project/v1"}"#);
    let run = |args: &[&str]| board_with(scenario.workdir(), None, args, b"");
    let stale = run(&["rm", "/projects/p", "--expect", "none"]);
    assert_eq!(stale.code, 1);
    assert!(scenario.workdir().join("projects/p.json").exists());
    let report = json(&run(&["rm", "/projects/p", "--json"]));
    assert_eq!(report["schema"], "board/put-report/v3");
    assert_eq!(report["data"]["writes"], json!([]));
    assert_eq!(
        report["data"]["removed"],
        json!([{"path": "/projects/p", "blob": blob.to_string()}])
    );
    assert!(!scenario.workdir().join("projects/p.json").exists());
}

#[test]
fn rm_message_names_the_commit_and_an_empty_message_is_refused_as_usage() {
    let scenario = committing();
    let run = |args: &[&str]| board_with(scenario.workdir(), None, args, b"");
    for empty in ["", "  \n"] {
        let refused = run(&["rm", "/projects/p", "-m", empty]);
        assert_eq!(refused.code, 2, "{empty:?}");
        let document = json(&run(&["rm", "/projects/p", "-m", empty, "--json"]));
        assert_eq!(document["code"], "board::cli::usage", "{empty:?}");
        assert_eq!(document["fields"]["argument"], "--message", "{empty:?}");
        let message = document["message"].as_str().unwrap_or_default();
        assert!(
            message.ends_with(
                ": must hold text that names the work, such as 'Close the docs obligation'"
            ),
            "{message}"
        );
        assert!(scenario.workdir().join("projects/p.json").exists());
    }
    // A removal commits only a file HEAD holds, so each task is put first.
    for at in ["/tasks/a", "/tasks/b"] {
        let put = board_with(
            scenario.workdir(),
            None,
            &["put", at],
            br#"{"$type": "lr/task/v1", "title": "t"}"#,
        );
        assert_eq!(put.code, 0, "{}", text(&put.stderr));
    }
    let message = "Close the docs obligation\n\nThe sweep landed in #12.";
    let removed = run(&["rm", "/tasks/a", "--message", message]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    assert_eq!(scenario.head().unwrap().message, message);
    let plain = run(&["rm", "/tasks/b"]);
    assert_eq!(plain.code, 0, "{}", text(&plain.stderr));
    assert_eq!(scenario.head().unwrap().message, "board rm /tasks/b");
}

#[test]
fn rm_ignore_unmatch_reports_an_absent_path_and_recursive_refuses_an_expect() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let run = |args: &[&str]| board_with(scenario.workdir(), None, args, b"");
    let refused = run(&["rm", "/projects/zz", "--json"]);
    assert_eq!(refused.code, 1);
    let report = json(&run(&["rm", "/projects/zz", "--ignore-unmatch", "--json"]));
    assert_eq!(report["data"]["absent"], json!(["/projects/zz"]));
    assert_eq!(report["data"].get("removed"), None);
    let removed = json(&run(&["rm", "/projects/p", "--json"]));
    assert_eq!(removed["data"].get("absent"), None);
    scenario.write("tasks/a.md", Item::File("a"));
    scenario.write("tasks/b.md", Item::File("b"));
    let conflict = run(&["rm", "-r", "/tasks", "--expect", "none"]);
    assert_eq!(conflict.code, 2);
    assert!(scenario.workdir().join("tasks").exists());
    let recursive = json(&run(&["rm", "-r", "/tasks", "--json"]));
    let paths = recursive["data"]["removed"].as_array().map(|removed| {
        removed
            .iter()
            .map(|one| one["path"].clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        paths,
        Some(vec![json!("/tasks/a.md"), json!("/tasks/b.md")])
    );
    assert!(!scenario.workdir().join("tasks").exists());
}

#[test]
fn put_notes_a_write_it_leaves_degraded_and_its_clean_twin_has_no_note() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let run = |arguments: &[&str], project: &str| {
        let record = format!(r#"{{"$type": "lr/task/v1", "title": "t", "project": "{project}"}}"#);
        board_with(scenario.workdir(), None, arguments, record.as_bytes())
    };
    let clean = run(&["put", "/tasks/a"], "/projects/p");
    assert_eq!(clean.code, 0);
    assert_eq!(text(&clean.stderr), "");
    let degraded = run(&["put", "/tasks/b"], "/nowhere");
    assert_eq!(degraded.code, 0, "the record is written");
    assert_eq!(
        text(&degraded.stderr),
        "note: /tasks/b is written but degraded: board::ref::dangling /tasks/b holds a reference \
         at \"/project\": nothing is at /nowhere\n"
    );
    let report = json(&run(&["put", "/tasks/b", "--json"], "/nowhere"));
    assert_eq!(
        report["data"]["writes"][0]["warnings"],
        json!([{
            "code": "board::ref::dangling",
            "fields": ["/project"],
            "message": "/tasks/b is written but degraded: holds a reference at \"/project\": nothing is at /nowhere",
            "pointer": "/project",
            "task": null,
        }])
    );
    let report = json(&run(&["put", "/tasks/a", "--json"], "/projects/p"));
    assert_eq!(report["data"]["writes"][0]["warnings"], json!([]));
}

#[test]
fn put_refuses_a_stale_expect_with_exit_one_and_a_malformed_one_with_exit_two() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let record = br#"{"$type": "lr/project/v1"}"#;
    let run = |expect: &str| {
        board_with(
            scenario.workdir(),
            None,
            &["put", "/projects/p", "--expect", expect],
            record,
        )
    };
    let stale = run("none");
    assert_eq!(stale.code, 1);
    assert!(text(&stale.stderr).contains("\n  code:  board::put::stale\n"));
    assert_eq!(run("not-a-blob").code, 2);
    let current = scenario.blob(r#"{"$type": "lr/project/v1"}"#);
    assert_eq!(run(&current.to_string()).code, 0);
}

#[test]
fn a_strict_batch_refused_for_several_reasons_prints_each_line_as_golden_text_and_its_fixed_twin_writes()
 {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let good = r#"{"path": "/tasks/a", "record": {"$type": "lr/task/v1", "title": "a"}}"#;
    let refused = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch", "--strict"],
        format!("{good}\n{{\n{good}\n{{\"path\": \"/tasks/c\", \"record\": {{\"$type\": \"lr/nope/v1\"}}}}\n")
            .as_bytes(),
    );
    assert_eq!(refused.code, 1);
    assert_eq!(refused.stdout, b"");
    assert_eq!(
        text(&refused.stderr),
        "error: the batch is refused\n\
         \x20 help:  fix each line listed, then send the whole batch again; nothing was written\n\
         \x20 code:  board::put::invalid\n\
         \x20 line 2: board::json::parse: json does not parse: EOF while parsing an object at line 1 column 1\n\
         \x20 line 3: board::put::invalid: it writes /tasks/a, the same file as line 1's /tasks/a\n\
         \x20 line 4: board::record::unknown_type: the record for /tasks/c is refused: \
         no schema for lr/nope/v1 at .board/types/lr/nope/v1.schema.json\n"
    );
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch"],
        format!("{good}\n").as_bytes(),
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn put_batch_writes_every_line_or_strictly_lists_the_refused_ones() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let good = r#"{"path": "/tasks/a", "record": {"$type": "lr/task/v1", "title": "a"}}"#;
    let bad = r#"{"path": "/tasks/b", "record": {"$type": "lr/task/v1"}}"#;
    let refused = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch", "--strict"],
        format!("{good}\n{bad}\n").as_bytes(),
    );
    assert_eq!(refused.code, 1);
    assert_eq!(
        text(&refused.stderr),
        "error: the batch is refused\n\
         \x20 help:  fix each line listed, then send the whole batch again; nothing was written\n\
         \x20 code:  board::put::invalid\n\
         \x20 line 2: board::record::invalid: the record for /tasks/b \
         fails its schema at its root: add \"title\"; smallest input: {\"$type\":\"lr/task/v1\",\"title\":\"<title>\"}\n"
    );
    let document = json(&board_with(
        scenario.workdir(),
        None,
        &["put", "--batch", "--strict", "--json"],
        format!("{good}\n{bad}\n").as_bytes(),
    ));
    assert_eq!(document["schema"], "board/failure/v1");
    assert_eq!(
        document["recovery"]["text"],
        "fix each line listed, then send the whole batch again; nothing was written"
    );
    assert_eq!(document["fields"]["refusals"][0]["line"], 2);
    assert_eq!(
        document["fields"]["refusals"][0]["code"],
        "board::record::invalid"
    );
    assert_eq!(
        document["fields"]["refusals"][0]["fields"]["path"],
        "/tasks/b"
    );
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    let written = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch", "--json"],
        format!("{good}\n").as_bytes(),
    );
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
    assert_eq!(json(&written)["data"]["writes"][0]["display"], "/tasks/a");
}

#[test]
fn put_batch_bulk_ends_the_commit_message_in_its_trailer_and_a_reason_no_trailer_holds_warns() {
    let scenario = board();
    scenario.identified();
    let line = r#"{"path": "/tasks/a", "record": {"$type": "lr/task/v1", "title": "a"}}"#;
    let refused = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch", "--strict", "--bulk", "", "--json"],
        format!("{line}\n").as_bytes(),
    );
    assert_eq!(refused.code, 1);
    assert_eq!(json(&refused)["code"], "board::put::bulk_reason");
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    let long = "x".repeat(81);
    let over = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch", "--bulk", &long, "--json"],
        format!("{line}\n").as_bytes(),
    );
    assert_eq!(over.code, 0, "{}", text(&over.stderr));
    assert_eq!(
        json(&over)["data"]["writes"][0]["warnings"][0]["code"],
        "board::put::bulk_reason"
    );
    assert!(
        text(&over.stderr).starts_with("warning: board::put::bulk_reason: --bulk "),
        "{}",
        text(&over.stderr)
    );
    assert_eq!(
        scenario.head().unwrap().message,
        "board put --batch /tasks/a",
        "the commit has no trailer"
    );
    let other = line.replace("/tasks/a", "/tasks/b");
    let wrote = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch", "--bulk", "migrate flows"],
        format!("{other}\n").as_bytes(),
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    assert_eq!(text(&wrote.stderr), "");
    assert_eq!(
        scenario.head().unwrap().message,
        "board put --batch /tasks/b\n\nBoard-Bulk: migrate flows"
    );
}

#[test]
fn put_file_writes_stdin_as_given_and_a_batch_of_a_record_and_files_makes_one_commit() {
    let scenario = board();
    scenario.identified().write(
        ".board/types/lr/task/v1.schema.json",
        Item::File(board_scenario::generated::TASK_SCHEMA),
    );
    let wrote = board_with(
        scenario.workdir(),
        None,
        &["put", "/notes/plan.md", "--file"],
        b"# Plan\n",
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    let head = scenario.head().unwrap();
    assert_eq!(
        text(&wrote.stdout),
        format!(
            "wrote /notes/plan.md {}\ncommitted {}\n",
            scenario.blob("# Plan\n"),
            head.id
        )
    );
    assert_eq!(
        text(&board_in(scenario.workdir(), &["get", "/notes/plan.md"]).stdout),
        "# Plan\n"
    );
    let lines = concat!(
        r#"{"path": "/reports/r1", "record": {"$type": "lr/task/v1", "title": "r1", "see": "/reports/r1/notes.md"}}"#,
        "\n",
        r##"{"path": "/reports/r1/notes.md", "text": "# Notes\n"}"##,
        "\n",
        r#"{"path": "/reports/r1/data.csv", "text": "a,b\n"}"#,
        "\n",
        r#"{"path": "/reports/r1/log.txt", "text": "ok\n"}"#,
        "\n",
    );
    let batch = board_with(
        scenario.workdir(),
        None,
        &["put", "--batch"],
        lines.as_bytes(),
    );
    assert_eq!(batch.code, 0, "{}", text(&batch.stderr));
    let head = scenario.head().unwrap();
    assert_eq!(head.message, "board put --batch (1 lr/task/v1, 3 files)");
    assert_eq!(head.parents.len(), 1);
    for (path, bytes) in [
        ("/reports/r1/notes.md", "# Notes\n"),
        ("/reports/r1/data.csv", "a,b\n"),
        ("/reports/r1/log.txt", "ok\n"),
    ] {
        let got = board_in(scenario.workdir(), &["get", path]);
        assert_eq!(text(&got.stdout), bytes, "{path}");
    }
    let refs = board_in(scenario.workdir(), &["refs", "/reports/r1"]);
    assert_eq!(text(&refs.stdout), "from /see /reports/r1/notes.md ok\n");
    let both = board_with(scenario.workdir(), None, &["put", "--batch", "--file"], b"");
    assert_eq!(both.code, 2);
}

#[test]
fn put_needs_a_path_or_batch_and_not_both() {
    let scenario = board();
    for arguments in [
        &["put"][..],
        &["put", "/tasks/a", "--batch"],
        &["put", "--batch", "--expect", "none"],
    ] {
        let output = board_with(scenario.workdir(), None, arguments, b"");
        assert_eq!(output.code, 2, "{arguments:?}");
    }
    assert_eq!(
        board_with(scenario.workdir(), None, &["put", "--batch"], b"").code,
        0
    );
}

#[test]
fn put_new_names_the_record_in_its_folder_and_prints_the_path_it_chose() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let record = br#"{"$type": "lr/project/v1"}"#;
    let wrote = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "/projects/"],
        record,
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    let printed = text(&wrote.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    let words: Vec<&str> = lines[0].split(' ').collect();
    assert_eq!((words[0], words.len()), ("wrote", 3), "{printed}");
    let name = words[1].strip_prefix("/projects/").unwrap();
    let (minute, suffix) = name.split_once('-').unwrap();
    assert_eq!(
        (minute.len(), &minute[8..9], &minute[13..]),
        (14, "T", "Z"),
        "{name}"
    );
    assert!(
        minute.bytes().filter(u8::is_ascii_digit).count() == 12,
        "{name}"
    );
    assert!(
        suffix.len() == 4
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    assert_eq!(lines.len(), 1, "{printed}");
    assert!(
        scenario
            .workdir()
            .join(format!("projects/{name}.json"))
            .exists()
    );
    let report = json(&board_with(
        &scenario.workdir().join("projects"),
        None,
        &["put", "--new", "./", "--json"],
        record,
    ));
    let display = report["data"]["writes"][0]["display"].as_str().unwrap();
    assert!(display.starts_with("/projects/2"), "{display}");
    assert_eq!(report["data"]["writes"][0]["previous"], Value::Null);
}

#[test]
fn put_new_refuses_a_folder_without_its_slash_naming_the_fix_and_its_twin_is_admitted() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let record = br#"{"$type": "lr/project/v1"}"#;
    let refused = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "/projects"],
        record,
    );
    assert_eq!(refused.code, 1);
    assert_eq!(
        text(&refused.stderr),
        "error: --new takes a folder, and /projects does not end in /\n\
         \x20 help:  add the trailing slash: `board put --new /projects/`\n\
         \x20 code:  board::put::not_a_folder\n"
    );
    let document = json(&board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "/projects", "--json"],
        record,
    ));
    assert_eq!(document["code"], "board::put::not_a_folder");
    assert_eq!(document["fields"]["path"], "/projects");
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "/projects/"],
        record,
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn put_new_takes_one_folder_and_no_expect_batch_or_file() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let record = br#"{"$type": "lr/project/v1"}"#;
    for arguments in [
        &["put", "--new", "/projects/", "/projects/a"][..],
        &["put", "--new", "/projects/", "--expect", "none"],
        &["put", "--new", "/projects/", "--batch"],
        &["put", "--new", "/projects/", "--file"],
    ] {
        let output = board_with(scenario.workdir(), None, arguments, record);
        assert_eq!(output.code, 2, "{arguments:?}");
        let json_arguments = [arguments, &["--json"]].concat();
        let document = json(&board_with(
            scenario.workdir(),
            None,
            &json_arguments,
            record,
        ));
        assert_eq!(document["code"], "board::cli::usage", "{arguments:?}");
    }
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "/projects/"],
        record,
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

/// A board whose `lr/question/v1` declares the folder `put --new` writes in.
fn questions() -> Scenario {
    let scenario = board();
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
        )
        .write(
            ".board/types/lr/question/v1.schema.json",
            Item::File(r#"{"type": "object", "x-board-folder": "/projects/{project}/questions/"}"#),
        );
    scenario
}

const QUESTION: &[u8] = br#"{"$type": "lr/question/v1"}"#;

#[test]
fn put_new_with_no_folder_writes_in_the_folder_the_type_declares_filled_from_var() {
    let scenario = questions();
    let wrote = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "--var", "project=board"],
        QUESTION,
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    let printed = text(&wrote.stdout);
    assert!(
        printed.starts_with("wrote /projects/board/questions/2"),
        "{printed}"
    );
}

#[test]
fn put_new_refuses_an_unfilled_placeholder_naming_the_var_and_its_twin_is_admitted() {
    let scenario = questions();
    let refused = board_with(scenario.workdir(), None, &["put", "--new"], QUESTION);
    assert_eq!(refused.code, 1);
    assert_eq!(
        text(&refused.stderr),
        "error: lr/question/v1 files records under /projects/{project}/questions/, and no --var gives {project}\n\
         \x20 help:  add `--var=project=<value>`\n\
         \x20 code:  board::put::folder_unfilled\n"
    );
    let document = json(&board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "--json"],
        QUESTION,
    ));
    assert_eq!(document["fields"]["var"], "project");
    assert_eq!(document["fields"]["type"], "lr/question/v1");
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "--var", "project=board"],
        QUESTION,
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn put_new_refuses_a_type_that_declares_no_folder_and_its_twin_naming_one_is_admitted() {
    let scenario = questions();
    let record = br#"{"$type": "lr/project/v1"}"#;
    let refused = board_with(scenario.workdir(), None, &["put", "--new"], record);
    assert_eq!(refused.code, 1);
    assert_eq!(
        text(&refused.stderr),
        "error: lr/project/v1 declares no folder, so `put --new` needs one\n\
         \x20 help:  name a folder that ends in `/`, such as `board put --new /tasks/`\n\
         \x20 code:  board::put::no_folder\n"
    );
    let document = json(&board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "--json"],
        record,
    ));
    assert_eq!(document["fields"]["type"], "lr/project/v1");
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "/projects/"],
        record,
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn put_new_warns_of_a_var_that_names_no_placeholder_and_refuses_it_strictly_and_its_twin_without_it_is_admitted()
 {
    let scenario = questions();
    let warned = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "--var", "project=board", "--var", "team=a"],
        QUESTION,
    );
    assert_eq!(warned.code, 0, "{}", text(&warned.stderr));
    assert_eq!(
        text(&warned.stderr),
        "warning: board::put::var_unused: --var team names no placeholder of the folder /projects/{project}/questions/\n"
    );
    let arguments = [
        "put",
        "--new",
        "--strict",
        "--var",
        "project=board",
        "--var",
        "team=a",
    ];
    let refused = board_with(scenario.workdir(), None, &arguments, QUESTION);
    assert_eq!(refused.code, 1);
    assert_eq!(
        text(&refused.stderr),
        "error: --var team names no placeholder of the folder /projects/{project}/questions/\n\
         \x20 help:  drop `--var=team`; the message names the folder's placeholders\n\
         \x20 code:  board::put::var_unused\n"
    );
    let admitted = board_with(scenario.workdir(), None, &arguments[..5], QUESTION);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn var_needs_new_with_no_folder_and_a_value_without_a_slash() {
    let scenario = questions();
    for arguments in [
        &["put", "/projects/a", "--var", "project=board"][..],
        &["put", "--new", "/projects/", "--var", "project=board"],
        &["put", "--new", "--var", "project=a/b"],
        &["put", "--new", "--var", "project"],
    ] {
        let json_arguments = [arguments, &["--json"]].concat();
        let document = json(&board_with(
            scenario.workdir(),
            None,
            &json_arguments,
            QUESTION,
        ));
        assert_eq!(document["code"], "board::cli::usage", "{arguments:?}");
    }
    let alone = &["put", "--var", "project=board", "--json"];
    let document = json(&board_with(scenario.workdir(), None, alone, QUESTION));
    let message = document["message"].as_str().unwrap();
    assert!(message.contains("--new"), "{message}");
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "--new", "--var", "project=a"],
        QUESTION,
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn mount_update_reports_the_move_and_then_that_it_is_there() {
    let library = Scenario::new();
    let old = library.commit(&[("a.md", "one")]);
    let new = library.commit(&[("a.md", "two")]);
    let scenario = board();
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
        )
        .write("lib.json", Item::File(&mount_of(&library.path(), old)));
    let moved = board_in(scenario.workdir(), &["mount", "update", "/lib"]);
    assert_eq!(moved.code, 0, "{}", text(&moved.stderr));
    assert_eq!(
        text(&moved.stdout),
        format!("updated /lib {old} -> {new}\n")
    );
    let again = json(&board_in(
        scenario.workdir(),
        &["mount", "update", "/lib", "--json"],
    ));
    assert_eq!(again["schema"], "board/mount-update-report/v2");
    assert_eq!(again["data"]["old"], new.to_string());
    assert_eq!(again["data"]["new"], new.to_string());
    assert_eq!(again["data"]["wrote"], false);
}

#[test]
fn mount_update_of_a_missing_path_says_nothing_is_there_and_of_a_mount_runs() {
    let library = Scenario::new();
    let commit = library.commit(&[("a.md", "one")]);
    let scenario = board();
    scenario.write("lib.json", Item::File(&mount_of(&library.path(), commit)));
    let missing = board_in(scenario.workdir(), &["mount", "update", "/nope"]);
    assert_eq!(missing.code, 1);
    assert!(
        text(&missing.stderr).starts_with("error: /nope cannot be written: nothing is at /nope\n"),
        "{}",
        text(&missing.stderr)
    );
    let mounted = board_in(scenario.workdir(), &["mount", "update", "/lib"]);
    assert_eq!(mounted.code, 0, "{}", text(&mounted.stderr));
}

/// A board that does not commit its puts.
fn uncommitting() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    scenario
}

/// The mount record at `file` in `scenario`'s working tree.
fn pointer_at(scenario: &Scenario, file: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(scenario.workdir().join(file)).unwrap()).unwrap()
}

#[test]
fn mount_add_follows_the_checked_out_branch_and_get_reads_through_the_mount_it_wrote() {
    let library = Scenario::new();
    let old = library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    let added = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    assert_eq!(
        text(&added.stdout),
        format!(
            "mounted /lib: {}, following main, at {old}\n",
            library.path()
        )
    );
    assert_eq!(
        pointer_at(&scenario, "lib.json"),
        json!({"$type": "board/mount/v1", "repo": library.path(), "follow": "main", "commit": old.to_string()})
    );
    let got = board_in(scenario.workdir(), &["get", "/lib/a.md"]);
    assert_eq!(text(&got.stdout), "one");
    let new = library.commit(&[("a.md", "two")]);
    let moved = board_in(scenario.workdir(), &["mount", "update", "/lib"]);
    assert_eq!(
        text(&moved.stdout),
        format!("updated /lib {old} -> {new}\n")
    );
}

#[test]
fn mount_add_json_is_puts_report_and_a_committing_board_names_its_commit() {
    let library = Scenario::new();
    let commit = library.commit(&[("a.md", "one")]);
    let scenario = committing();
    let path = library.path();
    let added = board_in(scenario.workdir(), &["mount", "add", "/lib", &path]);
    let head = scenario.head().unwrap().id;
    assert_eq!(
        text(&added.stdout),
        format!("mounted /lib: {path}, following main, at {commit}\ncommit {head}\n")
    );
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let report = json(&board_in(
        scenario.workdir(),
        &["--json", "mount", "add", "/other", &library.path()],
    ));
    assert_eq!(report["schema"], "board/put-report/v3");
    assert_eq!(
        report["data"]["commit"],
        scenario.head().unwrap().id.to_string()
    );
}

/// Asserts that `refused` failed with `code`, the error line `error` and
/// the help line `hint`.
fn refused_with(refused: &Output, code: &str, error: &str, hint: &str) {
    let stderr = text(&refused.stderr);
    assert_eq!(refused.code, 1, "{stderr}");
    assert!(stderr.starts_with(&format!("error: {error}\n")), "{stderr}");
    assert!(stderr.contains(&format!("\n  code:  {code}\n")), "{stderr}");
    assert!(stderr.contains(&format!("\n  help:  {hint}\n")), "{stderr}");
}

/// Runs in `directory` each command between backticks in `refused`'s help
/// line, with `/old` for `<new path>`, and asserts that each one succeeds.
/// An `echo '<json>' | board ...` command sends the JSON on stdin.
fn run_hinted(directory: &Path, refused: &Output) {
    let stderr = text(&refused.stderr);
    let hint = stderr.split("\n  help:  ").nth(1).unwrap();
    let hint = hint.lines().next().unwrap();
    for command in hint.split('`').skip(1).step_by(2) {
        let command = command.replace("<new path>", "/old");
        let (stdin, command) = match command.strip_prefix("echo '") {
            Some(rest) => {
                let (json, command) = rest.split_once("' | ").unwrap();
                (json.as_bytes().to_vec(), command.to_owned())
            }
            None => (Vec::new(), command),
        };
        let arguments: Vec<&str> = command
            .strip_prefix("board ")
            .unwrap()
            .split_whitespace()
            .map(|argument| argument.trim_matches('\''))
            .collect();
        let ran = board_with(directory, None, &arguments, &stdin);
        assert_eq!(ran.code, 0, "{command}: {}", text(&ran.stderr));
    }
}

#[test]
fn mount_add_where_a_record_is_refuses_writes_nothing_and_names_the_commands_that_move_it_aside() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    let record = r#"{"$type": "lr/project/v1"}"#;
    scenario.write("lib.json", Item::File(record));
    let blob = scenario.blob(record);
    let refused = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    refused_with(
        &refused,
        "board::put::stale",
        "/lib already holds a record, and mount add writes only where nothing is",
        &format!(
            "mount at another path, or move the record aside and run mount add again: copy it and, once the copy succeeds, remove it with `board get /lib | board put <new path> --expect none && board rm /lib --expect {blob}`"
        ),
    );
    assert_eq!(
        pointer_at(&scenario, "lib.json"),
        json!({"$type": "lr/project/v1"})
    );
    let admitted = board_in(
        scenario.workdir(),
        &["mount", "add", "/vendor/lib", &library.path()],
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn mount_add_where_a_mount_is_refuses_writes_nothing_and_its_hint_remounts_the_same_clone_elsewhere()
 {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let other = Scenario::new();
    other.commit(&[("b.md", "two")]);
    let scenario = uncommitting();
    let added = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    let before = pointer_at(&scenario, "lib.json");
    let blob = scenario.blob_of(&std::fs::read(scenario.workdir().join("lib.json")).unwrap());
    let refused = board_in(scenario.workdir(), &["mount", "add", "/lib", &other.path()]);
    let repo = library.path();
    refused_with(
        &refused,
        "board::put::stale",
        &format!(
            "/lib already holds a mount of {repo}, and mount add writes only where nothing is"
        ),
        &format!(
            "mount at another path, or move the mount aside and run mount add again: `board rm /lib --expect {blob}` removes it and leaves its clone, then `board mount add <new path> {repo}` mounts the clone there"
        ),
    );
    assert_eq!(pointer_at(&scenario, "lib.json"), before);
    // A path beneath a mount is not taken, so put's own refusal stands.
    let beneath = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib/sub", &other.path()],
    );
    let stderr = text(&beneath.stderr);
    assert!(
        stderr.contains("\n  code:  board::put::through_mount\n"),
        "{stderr}"
    );
    assert!(stderr.contains("`board mount update /lib`"), "{stderr}");
    assert!(!stderr.contains("mount add writes only"), "{stderr}");
    run_hinted(scenario.workdir(), &refused);
    assert_eq!(pointer_at(&scenario, "old.json")["repo"], json!(repo));
    assert_eq!(pointer_at(&scenario, "old.json")["follow"], json!("main"));
    let admitted = board_in(scenario.workdir(), &["mount", "add", "/lib", &other.path()]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
    assert_eq!(
        pointer_at(&scenario, "lib.json")["repo"],
        json!(other.path())
    );
}

#[test]
fn mount_add_where_a_mount_follows_a_ref_other_than_the_clones_branch_names_it_in_the_hint() {
    let library = Scenario::new();
    let old = library.commit(&[("a.md", "one")]);
    library.commit(&[("a.md", "two")]);
    library.write(".git/HEAD", Item::File(&format!("{old}\n")));
    let scenario = uncommitting();
    let added = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path(), "--follow", "main"],
    );
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    let refused = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path(), "--follow", "main"],
    );
    let stderr = text(&refused.stderr);
    let remount = format!(
        "`board mount add <new path> {} --follow=main`",
        library.path()
    );
    assert!(stderr.contains(&remount), "{stderr}");
    run_hinted(scenario.workdir(), &refused);
    assert_eq!(pointer_at(&scenario, "old.json")["follow"], json!("main"));
}

#[test]
fn mount_add_where_a_link_is_names_the_links_own_blob_whatever_it_leads_to() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    scenario.write("x.json", Item::File(r#"{"$type": "lr/project/v1"}"#));
    scenario.write("dir/a.json", Item::File(r#"{"$type": "lr/project/v1"}"#));
    // A link to a record, a link to nothing and a link to a directory.
    for to in ["/x", "/gone", "/dir"] {
        let link = format!(r#"{{"$type": "board/mount/v1", "path": "{to}"}}"#);
        scenario.write("ln.json", Item::File(&link));
        let blob = scenario.blob(&link);
        let refused = board_in(
            scenario.workdir(),
            &["mount", "add", "/ln", &library.path()],
        );
        refused_with(
            &refused,
            "board::put::stale",
            &format!(
                "/ln already holds a link to {to}, and mount add writes only where nothing is"
            ),
            &format!(
                r#"mount at another path, or move the link aside and run mount add again: `board rm /ln --expect {blob}` removes the link and leaves {to}, then `echo '{{"$type":"board/mount/v1","path":"{to}"}}' | board put <new path> --expect none` links {to} there"#
            ),
        );
        assert_eq!(
            std::fs::read_to_string(scenario.workdir().join("ln.json")).unwrap(),
            link
        );
        run_hinted(scenario.workdir(), &refused);
        assert_eq!(pointer_at(&scenario, "old.json")["path"], json!(to));
        let admitted = board_in(
            scenario.workdir(),
            &["mount", "add", "/ln", &library.path()],
        );
        assert_eq!(admitted.code, 0, "{to}: {}", text(&admitted.stderr));
        for path in ["/ln", "/old"] {
            let removed = board_in(scenario.workdir(), &["rm", path]);
            assert_eq!(removed.code, 0, "{path}: {}", text(&removed.stderr));
        }
    }
    assert_eq!(
        pointer_at(&scenario, "x.json"),
        json!({"$type": "lr/project/v1"})
    );
    assert_eq!(
        pointer_at(&scenario, "dir/a.json"),
        json!({"$type": "lr/project/v1"})
    );
}

#[test]
fn mount_add_where_a_directory_is_refuses_writes_nothing_and_names_what_clears_it() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    scenario.write("lib/a.json", Item::File(r#"{"$type": "lr/project/v1"}"#));
    let refused = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    refused_with(
        &refused,
        "board::path::shadowed",
        "/lib would share its name with another entry beside it, and mount add writes only where nothing is",
        "mount at another path, or clear /lib and run mount add again: `board ls /` shows what already has its name, and `board rm -r /lib` removes a directory, since no command moves one",
    );
    assert!(!scenario.workdir().join("lib.json").exists());
    assert_eq!(
        pointer_at(&scenario, "lib/a.json"),
        json!({"$type": "lr/project/v1"})
    );
    let removed = board_in(scenario.workdir(), &["rm", "-r", "/lib"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    let admitted = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn mount_add_beneath_a_shadowed_directory_keeps_puts_hint_and_beside_it_writes() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    // A file `a` beside `a.json` leaves /a naming two entries.
    scenario.write("a", Item::File("x"));
    scenario.write("a.json", Item::File(r#"{"$type": "lr/project/v1"}"#));
    let refused = board_in(
        scenario.workdir(),
        &["mount", "add", "/a/lib", &library.path()],
    );
    let stderr = text(&refused.stderr);
    assert_eq!(refused.code, 1, "{stderr}");
    assert!(
        stderr.contains("\n  code:  board::path::shadowed\n"),
        "{stderr}"
    );
    assert!(!stderr.contains("mount add writes only"), "{stderr}");
    let admitted = board_in(
        scenario.workdir(),
        &["mount", "add", "/b/lib", &library.path()],
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn mount_add_of_a_directory_without_a_repository_is_repo_missing_and_of_a_clone_writes() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    let empty = tempfile::tempdir().unwrap();
    let missing = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", empty.path().to_str().unwrap()],
    );
    assert_eq!(missing.code, 1);
    let stderr = text(&missing.stderr);
    assert!(
        stderr.contains("\n  code:  board::mount::repo_missing\n"),
        "{stderr}"
    );
    assert!(stderr.contains("clone"), "{stderr}");
    assert!(!scenario.workdir().join("lib.json").exists());
    let admitted = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn mount_add_of_a_detached_head_needs_follow_and_with_it_writes_the_commit_follow_names() {
    let library = Scenario::new();
    let old = library.commit(&[("a.md", "one")]);
    let new = library.commit(&[("a.md", "two")]);
    library.write(".git/HEAD", Item::File(&format!("{old}\n")));
    let scenario = uncommitting();
    let detached = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    assert_eq!(detached.code, 2);
    let stderr = text(&detached.stderr);
    assert!(
        stderr.contains("\n  code:  board::cli::usage\n"),
        "{stderr}"
    );
    assert!(stderr.contains(&library.path()), "{stderr}");
    assert!(stderr.contains("--follow"), "{stderr}");
    assert!(!scenario.workdir().join("lib.json").exists());
    let followed = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path(), "--follow", "main"],
    );
    assert_eq!(followed.code, 0, "{}", text(&followed.stderr));
    assert_eq!(pointer_at(&scenario, "lib.json")["commit"], new.to_string());
}

#[test]
fn mount_add_of_a_ref_that_names_no_commit_is_follow_missing_and_of_one_that_does_writes() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    let run = |follow: &str| {
        board_in(
            scenario.workdir(),
            &["mount", "add", "/lib", &library.path(), "--follow", follow],
        )
    };
    let missing = run("nowhere");
    assert_eq!(missing.code, 1);
    let stderr = text(&missing.stderr);
    assert!(
        stderr.contains("\n  code:  board::mount::follow_missing\n"),
        "{stderr}"
    );
    assert_eq!(run("main").code, 0);
}

#[test]
fn mount_add_reads_a_relative_repo_against_the_directory_the_run_started_in() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    let clone = std::path::PathBuf::from(library.path());
    let (parent, name) = (clone.parent().unwrap(), clone.file_name().unwrap());
    let board = scenario.path();
    let added = board_in(
        parent,
        &["-C", &board, "mount", "add", "/lib", name.to_str().unwrap()],
    );
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    assert_eq!(pointer_at(&scenario, "lib.json")["repo"], library.path());
    let climbed = format!("../{}", name.to_str().unwrap());
    let added = board_in(
        library.workdir(),
        &["-C", &board, "mount", "add", "/again", &climbed],
    );
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    assert_eq!(pointer_at(&scenario, "again.json")["repo"], library.path());
}

#[test]
fn mount_add_of_a_url_is_remote_unsupported_and_writes_nothing_and_of_a_clone_writes() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    for url in [
        "https://github.com/example-org/team-board",
        "git@github.com:example-org/team-board",
    ] {
        let refused = board_in(scenario.workdir(), &["mount", "add", "/lib", url]);
        assert_eq!(refused.code, 1, "{url}");
        let stderr = text(&refused.stderr);
        assert!(
            stderr.contains("\n  code:  board::mount::remote_unsupported\n"),
            "{stderr}"
        );
        assert!(!scenario.workdir().join("lib.json").exists());
    }
    let admitted = board_in(
        scenario.workdir(),
        &["mount", "add", "/lib", &library.path()],
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn mount_add_run_by_a_plugin_is_refused_as_its_put_would_be_and_run_by_the_person_writes() {
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let scenario = uncommitting();
    let environment = board_plugin::Environment {
        plugin: Some("tasks".parse().unwrap()),
        ..board_plugin::Environment::default()
    };
    let arguments = ["mount", "add", "/lib", &library.path()];
    let refused = board_environment(scenario.workdir(), None, None, environment, &arguments, b"");
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("put the link or mount /lib"), "{stderr}");
    assert!(!scenario.workdir().join("lib.json").exists());
    let admitted = board_in(scenario.workdir(), &arguments);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn mount_add_stores_repo_as_given_whether_a_shell_expanded_its_home_or_not_and_reads_through_it() {
    let team = Scenario::new();
    let commit = team.commit(&[("a.md", "one")]);
    let home = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(team.workdir(), home.path().join("team-board")).unwrap();
    let scenario = uncommitting();
    let run = |arguments: &[&str]| {
        let context = Context {
            home: Some(home.path().to_path_buf()),
            ..context_in(scenario.workdir())
        };
        let arguments = std::iter::once(BINARY_NAME)
            .chain(arguments.iter().copied())
            .map(OsString::from);
        run(arguments, &context, &mut &b""[..], &mut Ran::default())
    };
    let added = run(&["mount", "add", "/team", "~/team-board"]);
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    assert_eq!(
        text(&added.stdout),
        format!("mounted /team: ~/team-board, following main, at {commit}\n")
    );
    assert_eq!(pointer_at(&scenario, "team.json")["repo"], "~/team-board");
    assert_eq!(text(&run(&["get", "/team/a.md"]).stdout), "one");
    let followed = run(&["mount", "add", "/other", "~/team-board", "--follow", "main"]);
    assert_eq!(followed.code, 0, "{}", text(&followed.stderr));
    // A shell expands an unquoted ~/team-board before Board reads it, and
    // Board stores the absolute path it is given.
    let expanded = home.path().join("team-board");
    let expanded = expanded.to_str().unwrap();
    let added = run(&["mount", "add", "/expanded", expanded]);
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    assert_eq!(pointer_at(&scenario, "expanded.json")["repo"], expanded);
}

/// Runs `board` in `directory` with Board's built-in plugins.
fn board_built_in(directory: &Path, arguments: &[&str]) -> Output {
    let context = Context {
        environment: board_plugin::Environment {
            path: Some("/usr/bin:/bin".into()),
            ..board_plugin::Environment::default()
        },
        built_in: board_plugins::BUILT_IN,
        ..context_in(directory)
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &b""[..], &mut Ran::default())
}

/// A board that commits each put as a test identity.
fn committing() -> Scenario {
    let scenario = board();
    scenario.identified();
    scenario
}

/// Runs `board` in `directory` with `built_in` as the plugins built into Board.
pub(crate) fn ran_in_built(
    directory: &Path,
    data: Option<&Scenario>,
    cache: Option<&Path>,
    environment: board_plugin::Environment,
    arguments: &[&str],
    stdin: &[u8],
    built_in: board_ops::BuiltIn,
) -> (Output, Ran) {
    let context = Context {
        start: directory.to_path_buf(),
        home: None,
        cache: cache.map(Path::to_path_buf),
        plugins: data.map(|data| data.workdir().join("plugins")),
        boards: None,
        environment,
        terminal: false,
        shows_person: false,
        built_in,
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    let mut ran = Ran::default();
    let output = run(arguments, &context, &mut &stdin[..], &mut ran);
    (output, ran)
}

/// Runs `board` in `directory` with the binary's built-in plugins and those
/// installed in `data`, if any, and returns what the run recorded.
pub(crate) fn built_in(
    directory: &Path,
    data: Option<&Scenario>,
    arguments: &[&str],
) -> (Output, Ran) {
    let environment = board_plugin::Environment {
        path: Some("/usr/bin:/bin".into()),
        ..board_plugin::Environment::default()
    };
    ran_in_built(
        directory,
        data,
        None,
        environment,
        arguments,
        b"",
        board_plugins::BUILT_IN,
    )
}

mod aliases;
mod board_id;
mod check_mounted;
mod cli;
mod consistency;
mod conventions;
mod credential;
mod describe;
mod directory;
mod flags;
mod foreign;
mod get;
mod help;
mod hints;
mod history;
mod known;
mod left_out;
mod not_found;
mod plain;
mod plugin_starlark;
mod plugins;
mod put_warning;
mod query;
mod recoveries;
mod refs;
mod refused;
mod relative;
mod removing;
mod repo;
mod runs_program;
mod search;
#[cfg(unix)]
mod shells;
mod shipped_code;
mod sync;
mod types;

#[test]
fn the_note_on_building_the_index_groups_the_tracked_count_in_threes() {
    let printed: Vec<String> = [999, 7_000, 55_194, 1_000_000]
        .into_iter()
        .map(board_cli::report::grouped)
        .collect();
    assert_eq!(printed, ["999", "7,000", "55,194", "1,000,000"]);
}
