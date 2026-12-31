#![allow(clippy::disallowed_methods, reason = "BASE-5: test code")]

use std::ffi::OsString;
use std::sync::Arc;

use board_model::RefusalCode::Board;
use board_model::{CapabilityName, Code, RecordType, RefusalCode};
use board_plugin::{CallReport, Environment, Manifest, Target};
use board_scenario::{Item, Scenario};
use board_validate::Schema;
use serde_json::{Map, Value, json};

use crate::host::{Host, Plugin, PluginError};
use crate::tests::open;
use crate::{CallFailed, Plugins};

/// Takes a number and answers it.
const INPUT_SCHEMA: &str =
    r#"{"type": "object", "required": ["n"], "properties": {"n": {"type": "integer"}}}"#;
/// Answers a count.
const OUTPUT_SCHEMA: &str =
    r#"{"type": "object", "required": ["count"], "properties": {"count": {"type": "integer"}}}"#;

type Handler =
    Arc<dyn Fn(&dyn Host, &CapabilityName, Value) -> Result<Value, PluginError> + Sync + Send>;

struct Stub {
    manifest: Value,
    schemas: Vec<(RecordType, Value)>,
    handler: Handler,
}

impl Plugin for Stub {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(self.manifest.clone(), Schema::compile).unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        self.schemas.clone()
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        (self.handler)(host, capability, input)
    }
}

struct Fixture {
    board: Scenario,
    plugins: Vec<&'static dyn Plugin>,
}

impl Fixture {
    fn new(enabled: &[&str]) -> Self {
        let board = Scenario::new();
        board.identified();
        board.write(
            ".board/board.json",
            Item::File(&json!({"$type": "board/config/v1", "plugins": enabled}).to_string()),
        );
        Self {
            board,
            plugins: Vec::new(),
        }
    }

    fn add(
        &mut self,
        name: &str,
        capabilities: &[&str],
        extra_cap: Option<&Value>,
        schemas: Vec<(&str, Value)>,
        handler: impl Fn(&dyn Host, &CapabilityName, Value) -> Result<Value, PluginError>
        + Sync
        + Send
        + 'static,
    ) -> &mut Self {
        let types: Vec<&str> = schemas.iter().map(|(t, _)| *t).collect();
        let capabilities: Vec<Value> = capabilities
            .iter()
            .map(|capability| {
                let mut cap = json!({
                    "name": capability,
                    "description": "",
                    "inputSchema": serde_json::from_str::<Value>(INPUT_SCHEMA).unwrap(),
                    "outputSchema": serde_json::from_str::<Value>(OUTPUT_SCHEMA).unwrap(),
                });
                if let Some(extra) = extra_cap {
                    cap.as_object_mut()
                        .unwrap()
                        .extend(extra.as_object().unwrap().clone());
                }
                cap
            })
            .collect();
        let manifest = json!({
            "$type": "board/plugin-manifest/v1",
            "name": name,
            "version": "0.1.0",
            "description": "",
            "types": types,
            "capabilities": capabilities,
        });
        let schemas = schemas
            .into_iter()
            .map(|(t, s)| (t.parse().unwrap(), s))
            .collect();
        let stub: &'static dyn Plugin = Box::leak(Box::new(Stub {
            manifest,
            schemas,
            handler: Arc::new(handler),
        }));
        self.plugins.push(stub);
        self
    }

    fn tasks(
        handler: impl Fn(&dyn Host, &CapabilityName, Value) -> Result<Value, PluginError>
        + Sync
        + Send
        + 'static,
    ) -> Self {
        let mut fixture = Self::new(&["tasks"]);
        fixture.add("tasks", &["due"], None, vec![], handler);
        fixture
    }

    fn call_with(
        &self,
        target: &str,
        input: &str,
        environment: &Environment,
    ) -> Result<CallReport, CallFailed> {
        let target = match target.strip_prefix("--capability ") {
            Some(capability) => Target::Capability(capability.parse().unwrap()),
            None => target.parse().unwrap(),
        };
        let plugins = Plugins {
            environment: environment.clone(),
            ..Plugins::default()
        };
        let mut board = open(&self.board);
        let built: &'static [&'static dyn Plugin] =
            Box::leak(self.plugins.clone().into_boxed_slice());
        board.build_in(built);
        board.call(&target, input.as_bytes(), &plugins)
    }

    fn call(&self, target: &str, input: &str) -> Result<CallReport, CallFailed> {
        self.call_with(target, input, &Environment::default())
    }

    fn refused(&self, target: &str, input: &str) -> RefusalCode {
        self.call(target, input).unwrap_err().refusal().code
    }
}

const OK_TWO: fn(&dyn Host, &CapabilityName, Value) -> Result<Value, PluginError> =
    |_, _, _| Ok(json!({"count": 2}));

#[test]
fn a_call_by_capability_runs_the_one_enabled_plugin_that_offers_it() {
    let mut fixture = Fixture::new(&["tasks"]);
    fixture.add("tasks", &["due"], None, vec![], OK_TWO).add(
        "notes",
        &["due"],
        None,
        vec![],
        OK_TWO,
    );
    let report = fixture.call("--capability due", r#"{"n": 1}"#).unwrap();
    assert_eq!(report.plugin.as_str(), "tasks");
    assert_eq!(report.output, json!({"count": 2}));
}

#[test]
fn a_capability_two_enabled_plugins_offer_is_ambiguous() {
    let mut fixture = Fixture::new(&["notes", "tasks"]);
    fixture.add("notes", &["due"], None, vec![], OK_TWO).add(
        "tasks",
        &["due"],
        None,
        vec![],
        OK_TWO,
    );
    assert_eq!(
        fixture.refused("--capability due", r#"{"n": 1}"#),
        Board(Code::PluginAmbiguous)
    );
    assert!(fixture.call("tasks.due", r#"{"n": 1}"#).is_ok());
}

#[test]
fn a_plugin_the_board_does_not_enable_is_not_called() {
    let mut fixture = Fixture::new(&[]);
    fixture.add("tasks", &["due"], None, vec![], OK_TWO);
    assert_eq!(
        fixture.refused("tasks.due", r#"{"n": 1}"#),
        Board(Code::PluginNotEnabled)
    );
    assert_eq!(
        fixture.refused("--capability due", r#"{"n": 1}"#),
        Board(Code::PluginNotEnabled)
    );
}

#[test]
fn a_plugin_or_capability_that_is_not_installed_is_refused() {
    let fixture = Fixture::tasks(OK_TWO);
    assert_eq!(
        fixture.refused("other.due", r#"{"n": 1}"#),
        Board(Code::PluginNotInstalled)
    );
    assert_eq!(
        fixture.refused("tasks.other", r#"{"n": 1}"#),
        Board(Code::PluginNoCapability)
    );
    assert_eq!(
        fixture.refused("--capability other", r#"{"n": 1}"#),
        Board(Code::PluginNoCapability)
    );
}

#[test]
fn a_refusal_names_the_missing_plugin_or_capability_and_what_is_offered() {
    let fixture = Fixture::tasks(OK_TWO);
    let refusal = fixture.call("other.due", "{}").unwrap_err().refusal();
    assert_eq!(refusal.fields["plugin"], "other");
    let refusal = fixture.call("tasks.other", "{}").unwrap_err().refusal();
    assert_eq!(refusal.fields["offered"], json!(["due"]));
    let refusal = fixture
        .call("--capability dew", "{}")
        .unwrap_err()
        .refusal();
    assert_eq!(refusal.fields["nearest"], "due");
}

#[test]
fn input_the_schema_refuses_is_reported_at_its_pointer() {
    let fixture = Fixture::tasks(OK_TWO);
    let refusal = fixture
        .call("tasks.due", r#"{"n": "one"}"#)
        .unwrap_err()
        .refusal();
    assert_eq!(refusal.code, Board(Code::PluginBadInput));
    assert_eq!(refusal.fields["pointer"], "/n");
}

#[test]
fn a_schema_a_newer_board_stamped_is_called_with_its_warning() {
    let mut fixture = Fixture::new(&["tasks"]);
    fixture.add(
        "tasks",
        &["due"],
        None,
        vec![("tasks/task/v1", json!({"type": "object"}))],
        OK_TWO,
    );
    fixture.board.write(
        ".board/types/tasks/task/v1.schema.json",
        Item::File(r#"{"type": "object", "required": ["x"], "x-board-release": "99.0.0"}"#),
    );
    let report = fixture.call("tasks.due", r#"{"n": 1}"#).unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|line| line.starts_with("board::plugin::schema_newer:")),
        "{:?}",
        report.warnings
    );
}

#[test]
fn a_plugins_own_error_is_reported_with_its_code_and_fields() {
    let fixture = Fixture::tasks(|_, _, _| {
        let mut fields = Map::new();
        fields.insert("date".to_owned(), json!("yesterday"));
        Err(PluginError {
            code: "tasks::date::bad".to_owned(),
            message: "no such date".to_owned(),
            fields,
            hint: Some("give YYYY-MM-DD".to_owned()),
        })
    });
    let refusal = fixture
        .call("tasks.due", r#"{"n": 1}"#)
        .unwrap_err()
        .refusal();
    assert_eq!(refusal.code.as_str(), "tasks::date::bad");
    assert_eq!(refusal.fields["date"], "yesterday");
    assert_eq!(refusal.fields["plugin"], "tasks");
    assert_eq!(refusal.hint.as_deref(), Some("give YYYY-MM-DD"));
}

#[test]
fn an_answer_board_cannot_accept_is_bad_output() {
    let wrong_output = Fixture::tasks(|_, _, _| Ok(json!({"count": "two"})));
    assert_eq!(
        wrong_output.refused("tasks.due", r#"{"n": 1}"#),
        Board(Code::PluginBadOutput)
    );
    let foreign_code = Fixture::tasks(|_, _, _| {
        Err(PluginError {
            code: "other::task::bad".to_owned(),
            message: "wrong prefix".to_owned(),
            fields: Map::new(),
            hint: None,
        })
    });
    assert_eq!(
        foreign_code.refused("tasks.due", r#"{"n": 1}"#),
        Board(Code::PluginBadOutput)
    );
}

#[test]
fn a_call_nested_eight_deep_is_refused() {
    let fixture = Fixture::tasks(OK_TWO);
    for (depth, ok) in [("7", true), ("8", false)] {
        let env = Environment {
            depth: Some(OsString::from(depth)),
            ..Environment::default()
        };
        let result = fixture.call_with("tasks.due", r#"{"n": 1}"#, &env);
        assert_eq!(result.is_ok(), ok, "{depth}");
        if !ok {
            assert_eq!(
                result.unwrap_err().refusal().code,
                Board(Code::PluginTooDeep)
            );
        }
    }
}

#[test]
fn a_capability_also_sees_the_variables_its_manifest_names_and_no_others() {
    let mut fixture = Fixture::new(&["tasks"]);
    fixture.add(
        "tasks",
        &["due"],
        Some(&json!({"env": ["TASKS_TOKEN"]})),
        vec![],
        |host, _, _| {
            let env = &host.settings().environment;
            let seen = env.get("TASKS_TOKEN").is_some();
            let secret = env.get("OTHER_SECRET").is_some();
            Ok(json!({"count": i64::from(seen && !secret)}))
        },
    );
    let env = Environment {
        inherited: [
            (OsString::from("TASKS_TOKEN"), OsString::from("yes")),
            (OsString::from("OTHER_SECRET"), OsString::from("no")),
        ]
        .into_iter()
        .collect(),
        ..Environment::default()
    };
    let report = fixture.call_with("tasks.due", r#"{"n": 1}"#, &env).unwrap();
    assert_eq!(report.output, json!({"count": 1}));
}
