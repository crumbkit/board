//! A built-in plugin is called as an installed one is: the same choice, the
//! same checks and the same codes, without a child process.

use std::ffi::OsString;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use board_model::{Code, ObjectId, PluginName, RefusalCode};
use board_plugin::{CallReport, Environment, Limits, Target};
use board_scenario::{Item, Scenario};
use serde_json::{Map, json};

use super::*;
use crate::Board;
use crate::query::MAX_LIMIT;
use crate::tests::open;
use crate::{CallFailed, Plugins};

/// Takes a number.
const INPUT_SCHEMA: &str =
    r#"{"type": "object", "required": ["n"], "properties": {"n": {"type": "integer"}}}"#;
/// Answers a count.
const OUTPUT_SCHEMA: &str =
    r#"{"type": "object", "required": ["count"], "properties": {"count": {"type": "integer"}}}"#;
/// The schema each fixture ships for its one type.
const ITEM_SCHEMA: &str = r#"{"type": "object"}"#;

/// How a fixture plugin answers every call.
type Answer = Box<dyn Fn(&dyn Host) -> Result<Value, PluginError> + Sync>;

/// A built-in plugin offering `due` and shipping `<name>/item/v1`, or not
/// shipping its schema when `ships` is false. `due` has the annotation
/// `readOnlyHint` when `read_only` is true.
struct Fixture {
    name: &'static str,
    ships: bool,
    read_only: bool,
    answer: Answer,
}

impl Fixture {
    /// This fixture, its `due` annotated `readOnlyHint`.
    fn read_only(self) -> Self {
        Self {
            read_only: true,
            ..self
        }
    }
}

impl Plugin for Fixture {
    fn manifest(&self) -> Manifest {
        let mut manifest = manifest(self.name);
        if self.read_only {
            manifest["capabilities"][0]["annotations"] = json!({"readOnlyHint": true});
        }
        Manifest::built_in(manifest).unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let shipped = (item(self.name), serde_json::from_str(ITEM_SCHEMA).unwrap());
        if self.ships { vec![shipped] } else { vec![] }
    }

    fn call(
        &self,
        host: &dyn Host,
        _capability: &CapabilityName,
        _input: Value,
    ) -> Result<Value, PluginError> {
        (self.answer)(host)
    }
}

fn item(plugin: &str) -> RecordType {
    format!("{plugin}/item/v1").parse().unwrap()
}

/// The manifest of the fixture named `name`, without `run`.
fn manifest(name: &str) -> Value {
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "version": "0.1.0",
        "description": "",
        "types": [item(name).as_str()],
        "capabilities": [{
            "name": "due",
            "description": "",
            "inputSchema": serde_json::from_str::<Value>(INPUT_SCHEMA).unwrap(),
            "outputSchema": serde_json::from_str::<Value>(OUTPUT_SCHEMA).unwrap(),
            "env": ["FIXTURE_GIVEN"],
        }],
    })
}

/// What a fixture answers: an output, or an error with this code.
#[derive(Clone, Copy, Debug)]
enum Reply {
    Output(&'static str),
    Error(&'static str),
}

impl Reply {
    fn answer(self) -> Answer {
        Box::new(move |_| match self {
            Self::Output(output) => Ok(serde_json::from_str(output).unwrap()),
            Self::Error(code) => Err(PluginError {
                code: code.to_owned(),
                message: "the task is late".to_owned(),
                fields: Map::new(),
                hint: None,
            }),
        })
    }

    /// The same answer from a process: a document on stdout, and an exit.
    fn script(self) -> String {
        let (stdout, exit) = match self {
            Self::Output(output) => (
                format!(r#"{{"$type": "board/call-result/v1", "output": {output}}}"#),
                0,
            ),
            Self::Error(code) => (
                format!(
                    r#"{{"$type": "board/error/v1", "code": "{code}", "message": "the task is late"}}"#
                ),
                1,
            ),
        };
        format!("#!/bin/sh\ncat > /dev/null\nprintf '%s' '{stdout}'\nexit {exit}\n")
    }
}

/// Where a case's plugins come from.
#[derive(Clone, Copy, Debug)]
enum Source {
    BuiltIn,
    Process,
}

/// How the board holds each plugin's shipped schema.
#[derive(Clone, Copy, Debug)]
enum Holds {
    Same,
    Missing,
    Differs,
}

/// One call: the plugins there are, each named with whether it ships its
/// schema, the board that enables some, and what is asked.
#[derive(Clone, Copy, Debug)]
struct Case {
    plugins: &'static [(&'static str, bool)],
    enabled: &'static [&'static str],
    holds: Holds,
    target: &'static str,
    input: &'static str,
    depth: &'static str,
    reply: Reply,
}

const BASE: Case = Case {
    plugins: &[("fixture", true)],
    enabled: &["fixture"],
    holds: Holds::Same,
    target: "fixture.due",
    input: r#"{"n": 1}"#,
    depth: "0",
    reply: Reply::Output(r#"{"count": 2}"#),
};

/// A board enabling `enabled` and holding each of `plugins`' schemas as
/// `holds` says.
fn board(plugins: &[(&str, bool)], enabled: &[&str], holds: Holds) -> Scenario {
    let board = Scenario::new();
    board.write(
        ".board/board.json",
        Item::File(&json!({"$type": "board/config/v1", "plugins": enabled}).to_string()),
    );
    for (name, _) in plugins {
        let held = match holds {
            Holds::Same => ITEM_SCHEMA,
            Holds::Differs => r#"{"type": "array"}"#,
            Holds::Missing => continue,
        };
        board.write(&item(name).schema_path(), Item::File(held));
    }
    board
}

/// Installs `name` in `data`'s plugins directory, answering `reply`.
fn install(data: &Scenario, name: &str, ships: bool, reply: Reply) {
    let mut manifest = manifest(name);
    manifest["run"] = json!(["sh", "./run"]);
    data.write(
        &format!("plugins/{name}/plugin.json"),
        Item::File(&manifest.to_string()),
    )
    .write(&format!("plugins/{name}/run"), Item::File(&reply.script()));
    if ships {
        data.write(
            &format!("plugins/{name}/types/{}.schema.json", item(name).as_str()),
            Item::File(ITEM_SCHEMA),
        );
    }
}

/// `plugins` built into one Board.
fn built(plugins: Vec<Fixture>) -> &'static [&'static dyn Plugin] {
    let plugins: Vec<&'static dyn Plugin> = plugins
        .into_iter()
        .map(|plugin| &*Box::leak(Box::new(plugin)) as &'static dyn Plugin)
        .collect();
    Box::leak(plugins.into_boxed_slice())
}

fn target(text: &str) -> Target {
    match text.strip_prefix("--capability ") {
        Some(capability) => Target::Capability(capability.parse().unwrap()),
        None => text.parse().unwrap(),
    }
}

fn environment(depth: &str) -> Environment {
    Environment {
        path: Some(OsString::from("/usr/bin:/bin")),
        depth: Some(OsString::from(depth)),
        ..Environment::default()
    }
}

impl Case {
    /// Makes this call with the plugins built in or installed.
    fn call(self, source: Source) -> Result<CallReport, CallFailed> {
        let scenario = board(self.plugins, self.enabled, self.holds);
        // A built-in plugin's call commits its schema refresh.
        scenario.identified();
        let data = Scenario::new();
        let mut fixtures = Vec::new();
        for &(name, ships) in self.plugins {
            match source {
                Source::BuiltIn => fixtures.push(Fixture {
                    name,
                    ships,
                    read_only: false,
                    answer: self.reply.answer(),
                }),
                Source::Process => install(&data, name, ships, self.reply),
            }
        }
        let mut board = open(&scenario);
        board.build_in(built(fixtures));
        let directory = data.workdir().join("plugins");
        let plugins = Plugins {
            directory: Some(&directory),
            environment: environment(self.depth),
            ..Plugins::default()
        };
        board.call(&target(self.target), self.input.as_bytes(), &plugins)
    }
}

/// Two plugins offering `due`.
const OTHER: &[(&str, bool)] = &[("fixture", true), ("other", true)];

/// Each refusal a call can give without starting a process: its code, the
/// refused call, and an admitted twin.
const CASES: [(&str, Case, Case); 15] = [
    (
        "board::plugin::too_deep",
        Case { depth: "8", ..BASE },
        Case { depth: "7", ..BASE },
    ),
    (
        "board::plugin::not_installed",
        Case {
            target: "missing.due",
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::no_capability",
        Case {
            target: "fixture.overdue",
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::no_capability",
        Case {
            target: "--capability overdue",
            ..BASE
        },
        Case {
            target: "--capability due",
            ..BASE
        },
    ),
    (
        "board::plugin::not_enabled",
        Case {
            enabled: &[],
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::ambiguous",
        Case {
            plugins: OTHER,
            enabled: &["fixture", "other"],
            target: "--capability due",
            ..BASE
        },
        Case {
            plugins: OTHER,
            target: "--capability due",
            ..BASE
        },
    ),
    (
        "board::plugin::schema_missing",
        Case {
            holds: Holds::Missing,
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::schema_differs",
        Case {
            holds: Holds::Differs,
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::bad_input",
        Case {
            input: r#"{"n": "one"}"#,
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::bad_input",
        Case {
            input: r#"{"n": 1"#,
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::bad_output",
        Case {
            reply: Reply::Output(r#"{"count": "two"}"#),
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::bad_output",
        Case {
            reply: Reply::Error("other::task::late"),
            ..BASE
        },
        BASE,
    ),
    (
        "fixture::task::late",
        Case {
            reply: Reply::Error("fixture::task::late"),
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::bad_manifest",
        Case {
            plugins: &[("fixture", false)],
            ..BASE
        },
        BASE,
    ),
    (
        "board::plugin::not_enabled",
        Case {
            plugins: OTHER,
            enabled: &["other"],
            target: "fixture.due",
            ..BASE
        },
        Case {
            plugins: OTHER,
            enabled: &["other", "fixture"],
            ..BASE
        },
    ),
];

#[test]
fn every_refusal_without_a_process_has_the_same_code_built_in_or_installed() {
    for source in [Source::BuiltIn, Source::Process] {
        for (code, refused, admitted) in CASES {
            // Board refreshes a built-in plugin's own schemas, and an
            // installed plugin's call runs beside a schema the board lacks
            // or holds otherwise, with a warning, so either call runs.
            let refreshed = [
                "board::plugin::schema_missing",
                "board::plugin::schema_differs",
            ];
            if refreshed.contains(&code) {
                let report = refused.call(source).unwrap_or_else(|error| {
                    panic!("{source:?} {refused:?}: {}", error.refusal().message)
                });
                assert_eq!(report.output, json!({"count": 2}), "{refused:?}");
                continue;
            }
            let refusal = refused.call(source).unwrap_err().refusal();
            assert_eq!(refusal.code.as_str(), code, "{source:?} {refused:?}");
            let report = admitted.call(source).unwrap_or_else(|error| {
                panic!("{source:?} {admitted:?}: {}", error.refusal().message)
            });
            assert_eq!(
                report.output,
                json!({"count": 2}),
                "{source:?} {admitted:?}"
            );
            assert_eq!(report.plugin.as_str(), "fixture");
        }
    }
}

/// The fixture named `name`, answering as `BASE` does.
fn fixture(name: &'static str) -> Fixture {
    answering(name, BASE.reply.answer())
}

fn answering(name: &'static str, answer: Answer) -> Fixture {
    Fixture {
        name,
        ships: true,
        read_only: false,
        answer,
    }
}

/// `board` with `plugins` built in, calling `fixture.due` as `BASE` does.
fn call_base(board: &Board, plugins: &Plugins<'_>) -> Result<CallReport, CallFailed> {
    board.call(&target(BASE.target), BASE.input.as_bytes(), plugins)
}

#[test]
fn a_built_in_capability_runs_in_board_with_no_child_process() {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![fixture("fixture")]));
    // No plugins directory, no PATH, and limits no process could meet.
    let plugins = Plugins {
        limits: Limits {
            time: Duration::ZERO,
            stdout: 0,
            stderr: 0,
        },
        ..Plugins::default()
    };
    let report = call_base(&board, &plugins).unwrap();
    assert_eq!(report.output, json!({"count": 2}));
    let trace = board.take_trace();
    assert_eq!(trace.work.get("started"), Some(&0));
    let phases: Vec<&str> = trace.phases.iter().map(|phase| phase.name).collect();
    assert!(phases.contains(&"plugin.call"), "{phases:?}");
    assert!(!phases.contains(&"plugin.reply"), "{phases:?}");
}

#[test]
fn a_plugin_both_built_in_and_installed_is_refused_and_one_installed_under_another_name_is_admitted()
 {
    for (installed, code) in [("fixture", Some(Code::PluginDuplicate)), ("other", None)] {
        let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
        let data = Scenario::new();
        install(&data, installed, true, BASE.reply);
        let mut board = open(&scenario);
        board.build_in(built(vec![fixture("fixture")]));
        let directory = data.workdir().join("plugins");
        let plugins = Plugins {
            directory: Some(&directory),
            environment: environment("0"),
            ..Plugins::default()
        };
        for asked in ["fixture.due", "--capability due"] {
            let called = board.call(&target(asked), BASE.input.as_bytes(), &plugins);
            assert_eq!(
                called.err().map(|error| error.refusal().code),
                code.map(RefusalCode::Board),
                "{installed} {asked}"
            );
        }
        let name: PluginName = "fixture".parse().unwrap();
        let enabled = board.plugin_enable(Some(&directory), None, &name, &[]);
        assert_eq!(enabled.err().map(|error| error.code()), code, "{installed}");
        let listed = board.plugin_list(Some(&directory)).unwrap();
        let entry = (listed.plugins.iter())
            .find(|entry| entry.name == "fixture")
            .unwrap();
        assert_eq!(entry.code(), code, "{installed}");
    }
}

#[test]
fn a_built_in_plugin_is_listed_found_and_enabled_as_an_installed_one_is() {
    let scenario = board(&[], &[], Holds::Same);
    scenario.identified();
    let plugins = built(vec![fixture("fixture")]);
    let mut board = open(&scenario);
    board.build_in(plugins);
    let listed = board.plugin_list(None).unwrap();
    let [entry] = &listed.plugins[..] else {
        panic!("{listed:?}")
    };
    assert_eq!((entry.name.as_str(), entry.enabled), ("fixture", false));
    assert_eq!((entry.code(), &entry.shadows), (None, &None));
    let due = "due".parse().unwrap();
    let found = board.plugin_find(None, Some(&due), &[]).unwrap();
    assert_eq!(found.plugins.len(), 1);
    assert_eq!(
        call_base(&board, &Plugins::default())
            .unwrap_err()
            .refusal()
            .code,
        RefusalCode::Board(Code::PluginNotEnabled)
    );

    let report = (board.plugin_enable(None, None, &"fixture".parse().unwrap(), &[])).unwrap();
    assert_eq!(
        report.put.writes.len(),
        2,
        "the schema and the configuration"
    );
    let mut board = open(&scenario);
    board.build_in(plugins);
    let listed = board.plugin_list(None).unwrap();
    assert!(listed.plugins[0].enabled);
    assert_eq!(listed.plugins[0].code(), None);
    assert!(call_base(&board, &Plugins::default()).is_ok());
}

#[test]
fn a_row_limit_is_one_to_the_most_a_query_returns() {
    assert_eq!(Limit::rows(0), None);
    assert_eq!(Limit::rows(1), Some(Limit(1)));
    assert_eq!(Limit::rows(MAX_LIMIT), Some(Limit(MAX_LIMIT)));
    assert_eq!(Limit::rows(MAX_LIMIT + 1), None);
}

#[test]
fn a_built_in_queries_the_board_within_its_row_limit() {
    let counted = |limit: Limit| {
        let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
        scenario.write("notes/a.md", Item::File("a\n"));
        let mut board = open(&scenario);
        board.build_in(built(vec![answering(
            "fixture",
            Box::new(move |host| {
                let report = host.query("SELECT logical FROM entries", limit).unwrap();
                Ok(json!({"count": report.rows.len(), "truncated": report.truncated}))
            }),
        )]));
        call_base(&board, &Plugins::default()).unwrap().output
    };
    assert_eq!(
        counted(Limit::rows(1).unwrap()),
        json!({"count": 1, "truncated": true})
    );
    let all = counted(Limit::ALL);
    assert!(all["count"].as_u64().unwrap() > 1, "{all}");
    assert_eq!(all["truncated"], false);
}

#[test]
fn a_built_in_reads_its_settings_from_the_host_in_place_of_its_environment() {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![answering(
        "fixture",
        Box::new(|host| {
            let settings = host.settings();
            let now = settings.now.duration_since(UNIX_EPOCH).unwrap();
            Ok(json!({
                "count": now.as_secs(),
                "day_start": settings.day_start,
                "caller": settings.caller,
                "utc_offset": settings.utc_offset,
            }))
        }),
    )]));
    let seconds = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let before = seconds();
    let set = Plugins {
        environment: Environment {
            day_start: Some(OsString::from("07:00")),
            caller: Some(OsString::from("/work/repo")),
            utc_offset: -36_000,
            ..Environment::default()
        },
        ..Plugins::default()
    };
    let output = call_base(&board, &set).unwrap().output;
    let now = output["count"].as_u64().unwrap();
    assert!((before..=seconds()).contains(&now), "{output}");
    assert_eq!(
        (
            &output["day_start"],
            &output["caller"],
            &output["utc_offset"]
        ),
        (&json!("07:00"), &json!("/work/repo"), &json!(-36_000))
    );
    let unset = call_base(&board, &Plugins::default()).unwrap().output;
    assert_eq!(
        (&unset["day_start"], &unset["caller"], &unset["utc_offset"]),
        (&Value::Null, &Value::Null, &json!(0))
    );
}

#[cfg(unix)]
#[test]
fn a_built_in_runs_a_process_with_its_capabilitys_declared_variables_and_its_own_name_and_no_others()
 {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![answering(
        "fixture",
        Box::new(|host| {
            let arguments = [
                "-c".to_owned(),
                "printf '%s' \"$FIXTURE_GIVEN-$FIXTURE_HIDDEN-$BOARD_PLUGIN-$BOARD_CALL_DEPTH\""
                    .to_owned(),
            ];
            let process = Run {
                program: "sh",
                arguments: &arguments,
                directory: None,
                input: b"",
                deadline: Duration::from_secs(5),
                added: &[],
            };
            let exited = host.run(&process).unwrap();
            Ok(json!({"count": exited.code, "seen": String::from_utf8(exited.stdout).unwrap()}))
        }),
    )]));
    let set = Plugins {
        environment: Environment {
            path: Some(OsString::from("/usr/bin:/bin")),
            inherited: [("FIXTURE_GIVEN", "yes"), ("FIXTURE_HIDDEN", "no")]
                .into_iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value)))
                .collect(),
            ..Environment::default()
        },
        ..Plugins::default()
    };
    let output = call_base(&board, &set).unwrap().output;
    // The process is identified as the built-in plugin, one call deeper.
    assert_eq!(output, json!({"count": 0, "seen": "yes--fixture-1"}));
}

/// `fixture` answering the query `sql` with how many rows it returned and
/// whether its index was in memory, or with the query's refusal.
fn querying(sql: &'static str) -> Fixture {
    answering(
        "fixture",
        Box::new(move |host| match host.query(sql, Limit::ALL) {
            Ok(report) => Ok(
                json!({"count": report.rows.len(), "memory": report.memory.is_some(), "rows": report.rows}),
            ),
            Err(error) => Err(PluginError::board_refused(
                "fixture",
                "query",
                &error.refusal(),
            )),
        }),
    )
}

#[test]
fn a_failing_host_query_reaches_the_call_as_the_plugins_board_refused_with_boards_code_and_its_twin_answers()
 {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let bad = "SELECT logical FROM nowhere";
    let expected = (open(&scenario).query(bad, 1, None, None))
        .unwrap_err()
        .refusal();
    for (sql, refused) in [(bad, true), ("SELECT logical FROM entries", false)] {
        let mut board = open(&scenario);
        board.build_in(built(vec![querying(sql)]));
        let called = call_base(&board, &Plugins::default());
        if !refused {
            assert!(called.unwrap().output["count"].as_u64().unwrap() > 0);
            continue;
        }
        let refusal = called.unwrap_err().refusal();
        assert_eq!(refusal.code.as_str(), "fixture::board::refused");
        assert_eq!(refusal.fields["code"], json!(expected.code.as_str()));
        let start = format!("`board query` refused with {}: ", expected.code.as_str());
        assert!(refusal.message.starts_with(&start), "{}", refusal.message);
    }
}

#[test]
fn a_built_ins_queries_use_the_callers_index_cache_and_answer_as_a_cold_index_does() {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    scenario.write("notes/a.md", Item::File("a\n"));
    let cache = tempfile::tempdir().unwrap();
    let call = |cache: Option<&std::path::Path>| {
        let mut board = open(&scenario);
        board.build_in(built(vec![querying("SELECT logical FROM entries")]));
        let plugins = Plugins {
            cache,
            ..Plugins::default()
        };
        let output = call_base(&board, &plugins).unwrap().output;
        (output, board.take_trace().work.get("parsed").copied())
    };
    let (cold, _) = call(None);
    assert_eq!(
        cold["memory"], true,
        "without a cache the index is in memory"
    );
    let (first, parsed_first) = call(Some(cache.path()));
    assert!(
        parsed_first.unwrap_or(0) > 0,
        "the first cached call builds the index"
    );
    let (warm, parsed) = call(Some(cache.path()));
    assert_eq!(parsed.unwrap_or(0), 0, "a warm index parses no blob again");
    assert_eq!(
        (&first["memory"], &warm["memory"]),
        (&json!(false), &json!(false))
    );
    for answer in [&first, &warm] {
        assert_eq!(
            (&answer["count"], &answer["rows"]),
            (&cold["count"], &cold["rows"])
        );
    }
    assert!(cold["count"].as_u64().unwrap() > 0);
}

#[test]
fn plugin_find_leaves_out_a_built_in_plugin_installed_again_and_finds_one_installed_under_another_name()
 {
    for (installed, found) in [("fixture", 0), ("other", 2)] {
        let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
        let data = Scenario::new();
        install(&data, installed, true, BASE.reply);
        let mut board = open(&scenario);
        board.build_in(built(vec![fixture("fixture")]));
        let directory = data.workdir().join("plugins");
        let due = "due".parse().unwrap();
        let report = (board.plugin_find(Some(&directory), Some(&due), &[])).unwrap();
        assert_eq!(report.plugins.len(), found, "{installed}");
    }
}

#[test]
fn a_board_refused_error_carries_the_refusals_hint_and_one_without_a_hint_says_how_to_see_it() {
    let mut refusal = Refusal::new(
        Code::PathMalformed,
        "the path is bad",
        &board_model::Fields::default(),
    );
    let code = refusal.code.as_str().to_owned();
    let message = format!("`board query` refused with {code}: the path is bad");
    refusal.hint = Some("give another path".to_owned());
    let hinted = PluginError::board_refused("fixture", "query", &refusal);
    assert_eq!(hinted.code, "fixture::board::refused");
    assert_eq!(hinted.message, message);
    assert_eq!(hinted.hint.as_deref(), Some("give another path"));
    let remedy = format!(
        "fix what {code} names, then run `board query` on its own to see Board's refusal and its help"
    );
    for none in [None, Some(String::new())] {
        refusal.hint = none;
        let bare = PluginError::board_refused("fixture", "query", &refusal);
        assert_eq!(bare.message, message);
        assert_eq!(bare.hint.as_deref(), Some(remedy.as_str()));
    }
}

#[test]
fn a_built_ins_error_with_a_hint_is_refused_with_that_hint_and_its_twin_without_one_has_none() {
    for hint in [Some("check again"), None] {
        let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
        let mut board = open(&scenario);
        let answer: Answer = Box::new(move |_| {
            Err(PluginError {
                code: "fixture::task::late".to_owned(),
                message: "the task is late".to_owned(),
                fields: Map::new(),
                hint: hint.map(str::to_owned),
            })
        });
        board.build_in(built(vec![answering("fixture", answer)]));
        let refusal = call_base(&board, &Plugins::default())
            .unwrap_err()
            .refusal();
        assert_eq!(refusal.code.as_str(), "fixture::task::late");
        assert_eq!(refusal.hint.as_deref(), hint);
    }
}

#[test]
fn built_in_plugins_debug_as_their_names() {
    let plugins = built(vec![
        answering("first", BASE.reply.answer()),
        answering("second", BASE.reply.answer()),
    ]);
    assert_eq!(
        format!("{:?}", BuiltIn(plugins)),
        r#"[PluginName("first"), PluginName("second")]"#
    );
}

/// `fixture` answering with what `refs` and `get_each` give for
/// `/notes/a.md` and `/gone`: each path's display path, bytes or code.
fn resolving() -> Fixture {
    answering(
        "fixture",
        Box::new(|host| {
            let paths: Vec<LogicalPath> = ["/notes/a.md", "/gone"]
                .iter()
                .map(|path| path.parse().unwrap())
                .collect();
            let answered = |result: Result<String, Code>| match result {
                Ok(display) => json!(display),
                Err(code) => json!(code.as_str()),
            };
            let refs: Vec<Value> = (host.refs(&paths, Absent::Refuse, &[]).unwrap().into_iter())
                .map(|report| {
                    answered(
                        report
                            .map(|report| report.display.to_string())
                            .map_err(|error| error.code()),
                    )
                })
                .collect();
            let located = host.refs(&paths[1..], Absent::Locate, &[]).unwrap();
            let missing = located[0].as_ref().unwrap().missing.as_ref().unwrap();
            let read: Vec<Value> = (host.get_each(&paths).unwrap().into_iter())
                .map(|report| {
                    answered(
                        report
                            .map(|report| String::from_utf8(report.bytes).unwrap())
                            .map_err(|error| error.code()),
                    )
                })
                .collect();
            Ok(
                json!({"count": 0, "refs": refs, "missing": missing.display.to_string(), "read": read}),
            )
        }),
    )
}

#[test]
fn a_built_in_resolves_and_reads_paths_as_refs_and_get_do_and_a_missing_path_is_refused_or_located()
{
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    scenario.write("notes/a.md", Item::File("a\n"));
    let mut board = open(&scenario);
    board.build_in(built(vec![resolving()]));
    let output = call_base(&board, &Plugins::default()).unwrap().output;
    assert_eq!(
        output["refs"],
        json!(["/notes/a.md", "board::path::not_found"])
    );
    assert_eq!(output["missing"], json!("/gone"));
    assert_eq!(output["read"], json!(["a\n", "board::path::not_found"]));
}

/// A host whose only setting that matters is the caller's directory.
struct Caller(Settings);

impl Caller {
    fn at(caller: Option<&std::path::Path>) -> Self {
        Self(Settings {
            now: UNIX_EPOCH,
            day_start: None,
            utc_offset: 0,
            caller: caller.map(std::path::Path::to_path_buf),
            environment: Variables::default(),
            cache_home: None,
        })
    }
}

impl Host for Caller {
    fn query(&self, _: &str, _: Limit) -> Result<QueryReport, QueryError> {
        unreachable!("caller_remote reads no query")
    }
    fn refs(
        &self,
        _: &[LogicalPath],
        _: Absent,
        _: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        unreachable!("caller_remote reads no refs")
    }
    fn get_each(&self, _: &[LogicalPath]) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        unreachable!("caller_remote reads no paths")
    }
    fn put(&self, _: &[Value]) -> Result<PutReport, PutError> {
        unreachable!("caller_remote writes nothing")
    }
    fn call(&self, _: &Target, _: &Value) -> Result<CallReport, Box<Refusal>> {
        unreachable!("caller_remote calls no plugin")
    }
    fn board(&self, _: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>> {
        unreachable!("caller_remote opens no board")
    }
    fn sync(&self, _: bool, _: std::time::Duration) -> Result<crate::Synced, crate::SyncError> {
        unreachable!("this host syncs nothing")
    }
    fn mount_update(
        &self,
        _: &board_model::LogicalPath,
        _: std::time::Duration,
    ) -> Result<crate::MountUpdateReport, crate::MountError> {
        unreachable!("this host updates no mount")
    }
    fn settings(&self) -> &Settings {
        &self.0
    }
}

#[test]
fn the_callers_remote_is_its_repositorys_origin_and_none_outside_a_repository_or_without_a_caller()
{
    let outside = tempfile::tempdir().unwrap();
    let remote = |caller: Option<&std::path::Path>| Caller::at(caller).caller_remote();
    assert_eq!(remote(None), Origin::Outside);
    assert_eq!(remote(Some(outside.path())), Origin::Outside);
    let repository = Scenario::new();
    let config = "[remote \"origin\"]\n\turl = git@github.com:acme/x.git\n";
    repository.write(".git/config", Item::Appended(config));
    let url = Origin::Url("git@github.com:acme/x.git".to_owned());
    assert_eq!(remote(Some(repository.workdir())), url);
}

#[test]
fn a_caller_repository_without_origin_says_why_as_git_would_and_its_twin_with_one_gives_it() {
    let (bare, originated) = (Scenario::new(), Scenario::new());
    let config = "[remote \"origin\"]\n\turl = https://github.com/acme/x\n";
    originated.write(".git/config", Item::Appended(config));
    let remote = |at: &Scenario| Caller::at(Some(at.workdir())).caller_remote();
    let why = format!(
        "git gave no origin for {}: error: No such remote 'origin'",
        bare.workdir().display()
    );
    assert_eq!(remote(&bare), Origin::Unread(why));
    let url = Origin::Url("https://github.com/acme/x".to_owned());
    assert_eq!(remote(&originated), url);
}

#[test]
fn a_clones_origin_is_read_at_the_clone_itself_and_a_directory_inside_another_repository_has_none()
{
    let repository = Scenario::new();
    let config = "[remote \"origin\"]\n\turl = https://github.com/acme/x\n";
    repository.write(".git/config", Item::Appended(config));
    repository.write("inner/a.txt", Item::File("a"));
    let origin = |directory: &std::path::Path| Caller::at(None).clone_origin(directory);
    assert_eq!(
        origin(repository.workdir()),
        Origin::Url("https://github.com/acme/x".to_owned())
    );
    assert_eq!(origin(&repository.workdir().join("inner")), Origin::Outside);
    assert_eq!(
        Caller::at(Some(&repository.workdir().join("inner"))).caller_remote(),
        Origin::Url("https://github.com/acme/x".to_owned())
    );
}

#[test]
fn the_caller_is_in_the_board_at_its_root_and_below_and_not_outside_it_in_a_nested_repository_or_without_a_caller()
 {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    scenario.write("below/a.txt", Item::File("a"));
    let nested = Scenario::within(&scenario);
    let outside = tempfile::tempdir().unwrap();
    let mut board = open(&scenario);
    board.build_in(built(vec![answering(
        "fixture",
        Box::new(|host| Ok(json!({"count": i64::from(host.caller_in_board())}))),
    )]));
    let in_board = |caller: Option<&std::path::Path>| {
        let plugins = Plugins {
            environment: Environment {
                caller: caller.map(|caller| caller.as_os_str().to_owned()),
                ..Environment::default()
            },
            ..Plugins::default()
        };
        call_base(&board, &plugins).unwrap().output["count"].clone()
    };
    assert_eq!(in_board(Some(scenario.workdir())), json!(1));
    assert_eq!(in_board(Some(&scenario.workdir().join("below"))), json!(1));
    assert_eq!(in_board(Some(outside.path())), json!(0));
    assert_eq!(in_board(Some(nested.workdir())), json!(0));
    assert_eq!(in_board(None), json!(0));
    assert!(!Caller::at(Some(scenario.workdir())).caller_in_board());
}

#[test]
fn a_cache_place_is_plain_names_under_the_cache_home_and_none_without_one() {
    let mut settings = Settings {
        now: UNIX_EPOCH,
        day_start: None,
        utc_offset: 0,
        caller: None,
        environment: Variables::default(),
        cache_home: Some(std::path::PathBuf::from("/cache")),
    };
    assert_eq!(
        cache_place(&settings, "board-rules/judged"),
        Some(std::path::PathBuf::from("/cache/board-rules/judged"))
    );
    for place in ["", "/abs", "a/../b", "a//b", "./a", "a/"] {
        assert_eq!(cache_place(&settings, place), None, "{place}");
    }
    settings.cache_home = None;
    assert_eq!(cache_place(&settings, "board-rules/judged"), None);
}

mod call;
mod memo;
mod put;
mod query;
mod run;
mod sync;
mod typing;

/// A board enabling `outer` and `inner`, whose puts do not commit, that
/// mounts at `/m` a library pinned where `x.json` holds 1, and the library
/// commit after it, where `x.json` holds 2.
fn checked_out() -> (Scenario, Scenario, ObjectId) {
    let names = ["outer", "inner"];
    let scenario = board(&[("outer", true), ("inner", true)], &names, Holds::Same);
    let config = json!({"$type": "board/config/v1", "plugins": names, "commit_on_put": false});
    scenario.write(".board/board.json", Item::File(&config.to_string()));
    let library = Scenario::new();
    let pinned = library.commit(&[("x.json", "1")]);
    let head = library.commit(&[("x.json", "2")]);
    let pointer = board_scenario::seed::mount_of(&library.path(), pinned);
    scenario.write("m.json", Item::File(&pointer));
    (scenario, library, head)
}

/// `outer.due` answering with what `inner.due` answers, which is what
/// `/m/x` holds and whether a put of `inner`'s item was admitted or the
/// code of its refusal.
fn nesting() -> Vec<Fixture> {
    let outer = answering(
        "outer",
        Box::new(|host| {
            let report = host.call(&target("inner.due"), &json!({"n": 1})).unwrap();
            Ok(report.output)
        }),
    );
    let inner = answering(
        "inner",
        Box::new(|host| {
            let path: LogicalPath = "/m/x".parse().unwrap();
            let read = host.get_each(&[path]).unwrap().remove(0).unwrap();
            let line =
                json!({"path": "/items/a", "expect": "none", "record": {"$type": "inner/item/v1"}});
            let put = match host.put(&[line]) {
                Ok(_) => "admitted".to_owned(),
                Err(error) => error.code().as_str().to_owned(),
            };
            Ok(json!({"count": 0, "x": String::from_utf8(read.bytes).unwrap(), "put": put}))
        }),
    );
    vec![outer, inner]
}

#[test]
fn a_nested_call_under_a_checkout_reads_the_checkout_and_refuses_a_write_and_its_twin_reads_the_pin_and_writes()
 {
    for (checkout, x, put) in [(true, "2", "board::cli::usage"), (false, "1", "admitted")] {
        let (scenario, _library, head) = checked_out();
        let mut board = open(&scenario);
        board.build_in(built(nesting()));
        if checkout {
            board.read_checkout(board_tree::Checkout {
                pointer: "m.json".to_owned(),
                commit: head,
            });
        }
        let report = board.call(&target("outer.due"), br#"{"n": 1}"#, &Plugins::default());
        let output = report.unwrap().output;
        assert_eq!(
            (&output["x"], &output["put"]),
            (&json!(x), &json!(put)),
            "{checkout}"
        );
    }
}

fn warning() -> Refusal {
    Refusal::new(
        Code::MountRepoMissing,
        "/m cannot be opened",
        &Fields::default(),
    )
}

/// Calls the fixture answering `answer`, in a board of its own.
fn warned(answer: Answer) -> Result<CallReport, CallFailed> {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![answering("fixture", answer)]));
    call_base(&board, &Plugins::default())
}

#[test]
fn a_warning_given_twice_is_reported_once_and_two_different_ones_each_once() {
    let once = warned(Box::new(|host| {
        host.warn(&warning());
        host.warn(&warning());
        Ok(json!({"count": 0}))
    }));
    assert_eq!(once.unwrap().warnings.len(), 1);
    let twice = warned(Box::new(|host| {
        host.warn(&warning());
        host.warn(&Refusal::new(
            Code::RefDangling,
            "/l dangles",
            &Fields::default(),
        ));
        Ok(json!({"count": 0}))
    }));
    assert_eq!(twice.unwrap().warnings.len(), 2);
}

/// A put's report holds each warning of each write, and those that mask
/// to the same text are still two warnings.
#[test]
fn a_put_warning_given_twice_is_reported_twice() {
    let written = warned(Box::new(|host| {
        host.warn_written(&warning());
        host.warn_written(&warning());
        Ok(json!({"count": 0}))
    }));
    assert_eq!(written.unwrap().warnings.len(), 2);
}

/// A call that calls `inner` twice, each call giving the same walk
/// warning and the same put warning, reports the walk warning once and the
/// put warning once for each call, as each was given.
#[test]
fn a_walk_warning_two_nested_calls_give_is_reported_once_and_their_put_warnings_each_once() {
    let outer = answering(
        "outer",
        Box::new(|host| {
            for _ in 0..2 {
                host.call(&target("inner.due"), &json!({"n": 1})).unwrap();
            }
            Ok(json!({"count": 0}))
        }),
    );
    let inner = answering(
        "inner",
        Box::new(|host| {
            host.warn(&warning());
            host.warn_written(&Refusal::new(Code::RecordInvalid, "*", &Fields::default()));
            Ok(json!({"count": 0}))
        }),
    );
    let names = ["outer", "inner"];
    let scenario = board(&[("outer", true), ("inner", true)], &names, Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![outer, inner]));
    let report = board.call(&target("outer.due"), br#"{"n": 1}"#, &Plugins::default());
    let warnings = report.unwrap().warnings;
    let given = |code: &str| {
        (warnings.iter())
            .filter(|line| line.starts_with(code))
            .count()
    };
    assert_eq!(
        (
            given("board::mount::repo_missing"),
            given("board::record::invalid")
        ),
        (1, 2),
        "{warnings:?}"
    );
}

/// `top` calls `middle` once, and `middle` calls `leaf` twice, each call
/// of `leaf` giving the same walk warning and the same put warning. The
/// walk warning is reported once. The put warning is reported twice, once
/// for each of the two puts, so `middle` must pass both on to `top` as put
/// warnings and not as walk warnings, which `top` would merge into one.
#[test]
fn a_call_nested_two_levels_deep_reports_its_walk_warning_once_and_each_put_warning() {
    let top = answering(
        "top",
        Box::new(|host| {
            host.call(&target("middle.due"), &json!({"n": 1})).unwrap();
            Ok(json!({"count": 0}))
        }),
    );
    let middle = answering(
        "middle",
        Box::new(|host| {
            for _ in 0..2 {
                host.call(&target("leaf.due"), &json!({"n": 1})).unwrap();
            }
            Ok(json!({"count": 0}))
        }),
    );
    let leaf = answering(
        "leaf",
        Box::new(|host| {
            host.warn(&warning());
            host.warn_written(&Refusal::new(Code::RecordInvalid, "*", &Fields::default()));
            Ok(json!({"count": 0}))
        }),
    );
    let names = ["top", "middle", "leaf"];
    let plugins = [("top", true), ("middle", true), ("leaf", true)];
    let scenario = board(&plugins, &names, Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![top, middle, leaf]));
    let report = board.call(&target("top.due"), br#"{"n": 1}"#, &Plugins::default());
    let warnings = report.unwrap().warnings;
    let given = |code: &str| {
        (warnings.iter())
            .filter(|line| line.starts_with(code))
            .count()
    };
    assert_eq!(
        (
            given("board::mount::repo_missing"),
            given("board::record::invalid")
        ),
        (1, 2),
        "{warnings:?}"
    );
}

#[test]
fn a_call_that_is_refused_keeps_its_warnings_and_one_that_answers_reports_them() {
    let refused = warned(Box::new(|host| {
        host.warn(&warning());
        Err(PluginError {
            code: "fixture::call::refused".to_owned(),
            message: "no".to_owned(),
            fields: serde_json::Map::new(),
            hint: None,
        })
    }));
    let stderr = (refused.unwrap_err().refusal().stderr)
        .expect("a refused built-in call carries the stderr Board printed for it");
    assert!(
        String::from_utf8(stderr.into_vec())
            .unwrap()
            .contains("warning: board::mount::repo_missing")
    );
    let answered = warned(Box::new(|host| {
        host.warn(&warning());
        Ok(json!({"count": 0}))
    }));
    assert!(answered.unwrap().warnings[0].contains("/m cannot be opened"));
}

#[test]
fn a_warning_given_on_a_board_the_host_opened_reaches_the_call() {
    let elsewhere = Scenario::board();
    let directory = elsewhere.workdir().to_path_buf();
    let report = warned(Box::new(move |host| {
        let opened = host
            .board(&Elsewhere::Directory(directory.clone()))
            .unwrap();
        opened.warn(&warning());
        Ok(json!({"count": 0}))
    }));
    assert_eq!(report.unwrap().warnings.len(), 1);
}

#[test]
fn a_built_in_reads_its_boards_id_and_another_boards_and_none_where_a_board_holds_none() {
    let held = "01h8xgjwbwbkphmq0aqfj1kzy6";
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let config = json!({"$type": "board/config/v1", "plugins": ["fixture"], "min_board": {"board_id": held}});
    scenario.write(".board/board.json", Item::File(&config.to_string()));
    let other = board(&[], &[], Holds::Same);
    let root = other.workdir().to_path_buf();
    let mut board = open(&scenario);
    board.build_in(built(vec![answering(
        "fixture",
        Box::new(move |host| {
            let own = host.board_id().map(|id| id.to_string());
            let other = host.board_id_at(&root).map(|id| id.to_string());
            Ok(json!({"count": 0, "own": own, "other": other}))
        }),
    )]));
    assert_eq!(
        call_base(&board, &Plugins::default()).unwrap().output,
        json!({"count": 0, "own": held, "other": null})
    );
}
