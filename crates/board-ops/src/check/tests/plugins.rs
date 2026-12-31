//! A plugin's own findings in `check`: which plugins are called, what a
//! failed check gives, the caps on what one returns, and the findings the
//! index keeps until an entry of a type the check reads changes.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use board_model::{CapabilityName, Code, LogicalPath, RecordType};
use board_plugin::Manifest;
use board_scenario::{Item, Scenario};
use board_validate::Schema;
use serde_json::{Map, Value, json};

use crate::host::{Host, Plugin, PluginError};
use crate::tests::{board, open, task};
use crate::{CheckReport, Finding, Plugins};

type Handler =
    Arc<dyn Fn(&dyn Host, &CapabilityName, Value) -> Result<Value, PluginError> + Sync + Send>;

struct Stub {
    manifest: Value,
    calls: Arc<AtomicUsize>,
    handler: Handler,
}

impl Plugin for Stub {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(self.manifest.clone(), Schema::compile).unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        Vec::new()
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        (self.handler)(host, capability, input)
    }
}

/// The findings `probe` reports by default: one about `/tasks/a`.
fn late() -> Value {
    json!({"findings": [{
        "path": "/tasks/a",
        "code": "probe::task::late",
        "says": "task a is late",
        "hint": "close it",
    }]})
}

/// A board with a task at `/tasks/a`, built-in check plugins, and a cache.
struct Fixture {
    board: Scenario,
    plugins: Vec<(&'static str, &'static dyn Plugin, Arc<AtomicUsize>)>,
    cache: tempfile::TempDir,
}

impl Fixture {
    fn new(enabled: &[&str]) -> Self {
        let board = board();
        board
            .write(
                ".board/board.json",
                Item::File(&json!({"$type": "board/config/v1", "plugins": enabled}).to_string()),
            )
            .write("tasks/a.json", Item::File(&task("")));
        Self {
            board,
            plugins: Vec::new(),
            cache: tempfile::tempdir().unwrap(),
        }
    }

    fn add_with_former(
        &mut self,
        name: &'static str,
        former: &[&str],
        handler: impl Fn(&dyn Host, &CapabilityName, Value) -> Result<Value, PluginError>
        + Sync
        + Send
        + 'static,
    ) -> &mut Self {
        let manifest = json!({
            "$type": "board/plugin-manifest/v1",
            "name": name,
            "version": "0.1.0",
            "description": "",
            "former_names": former,
            "capabilities": [{
                "name": "check",
                "description": "",
                "inputSchema": {"type": "object"},
                "outputSchema": {"type": "object"},
                "annotations": {"readOnlyHint": true},
            }],
            "check": {
                "capability": "check",
                "codes": {format!("{name}::task::late"): "A task is late."},
                "types": ["lr/task/v1"],
            },
        });
        let calls = Arc::new(AtomicUsize::new(0));
        let stub: &'static dyn Plugin = Box::leak(Box::new(Stub {
            manifest,
            calls: Arc::clone(&calls),
            handler: Arc::new(handler),
        }));
        self.plugins.push((name, stub, calls));
        self
    }

    fn add(
        &mut self,
        name: &'static str,
        handler: impl Fn(&dyn Host, &CapabilityName, Value) -> Result<Value, PluginError>
        + Sync
        + Send
        + 'static,
    ) -> &mut Self {
        self.add_with_former(name, &[], handler)
    }

    fn calls(&self, name: &str) -> usize {
        self.plugins
            .iter()
            .find(|(n, _, _)| *n == name)
            .map_or(0, |(_, _, count)| count.load(Ordering::SeqCst))
    }

    fn check(&self, scope: Option<&str>) -> CheckReport {
        let plugins = Plugins {
            cache: Some(self.cache.path()),
            ..Plugins::default()
        };
        let scope: Option<LogicalPath> = scope.map(|scope| scope.parse().unwrap());
        let mut board = open(&self.board);
        let built: Vec<&'static dyn Plugin> = self.plugins.iter().map(|(_, p, _)| *p).collect();
        board.build_in(Box::leak(built.into_boxed_slice()));
        board.check_with(scope.as_ref(), &plugins).unwrap()
    }
}

fn found(report: &CheckReport) -> Vec<(&str, &str, &str, bool)> {
    (report.findings.iter())
        .map(|finding| {
            let Finding {
                plugin,
                code,
                path,
                failed,
                ..
            } = finding;
            (plugin.as_str(), code.as_str(), path.as_str(), *failed)
        })
        .collect()
}

fn many(path: &str, count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| {
            json!({
                "path": format!("{path}/{at}"),
                "code": "probe::task::late",
                "says": format!("finding {at}"),
            })
        })
        .collect()
}

#[test]
fn an_enabled_plugin_s_finding_is_listed_with_its_hint_and_a_path_filter_keeps_only_those_beneath_it()
 {
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| Ok(late()));
    let report = fixture.check(None);
    assert_eq!(
        report.findings,
        [Finding {
            plugin: "probe".to_owned(),
            code: "probe::task::late".to_owned(),
            path: "/tasks/a".to_owned(),
            says: "task a is late".to_owned(),
            hint: Some("close it".to_owned()),
            failed: false,
        }]
    );
    assert_eq!(fixture.check(Some("/tasks")).findings.len(), 1);
    assert_eq!(fixture.check(Some("/projects")).findings, Vec::new());
}

#[test]
fn a_plugin_the_root_board_does_not_enable_is_never_called_and_a_board_without_one_checks_clean() {
    let mut fixture = Fixture::new(&[]);
    fixture.add("probe", |_, _, _| Ok(late()));
    let report = fixture.check(None);
    assert_eq!(report.findings, Vec::new());
    assert_eq!(fixture.calls("probe"), 0);
}

#[test]
fn a_mounted_board_s_plugins_are_never_called() {
    let mounted = board();
    mounted.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["probe"]}"#),
    );
    let head = mounted.commit(&[("tasks/m.json", &task(""))]);
    let mut fixture = Fixture::new(&[]);
    fixture.add("probe", |_, _, _| Ok(late()));
    fixture.board.write(
        "mounts/m.json",
        Item::File(
            &json!({
                "$type": "board/mount/v1",
                "repo": mounted.workdir().to_str().unwrap(),
                "commit": head.to_string(),
            })
            .to_string(),
        ),
    );
    let report = fixture.check(None);
    assert_eq!(report.findings, Vec::new());
    assert_eq!(fixture.calls("probe"), 0);
}

#[test]
fn a_check_that_refuses_or_reports_an_undeclared_code_gives_one_failed_item_and_others_still_report()
 {
    let mut fixture = Fixture::new(&["bad", "good", "refusing"]);
    fixture
        .add("bad", |_, _, _| {
            Ok(json!({"findings": [{
                "path": "/tasks/a",
                "code": "bad::task::other",
                "says": "undeclared",
            }]}))
        })
        .add("good", |_, _, _| {
            Ok(json!({"findings": [{
                "path": "/tasks/a",
                "code": "good::task::late",
                "says": "ok",
            }]}))
        })
        .add("refusing", |_, _, _| {
            Err(PluginError {
                code: "refusing::check::failed".to_owned(),
                message: "cannot check".to_owned(),
                fields: Map::new(),
                hint: Some("try again".to_owned()),
            })
        });
    let report = fixture.check(None);
    assert_eq!(
        found(&report),
        [
            (
                "bad",
                Code::PluginBadOutput.as_str(),
                "plugins/bad/plugin.json",
                true,
            ),
            ("good", "good::task::late", "/tasks/a", false),
            (
                "refusing",
                "refusing::check::failed",
                "plugins/refusing/plugin.json",
                true,
            ),
        ]
    );
}

#[test]
fn a_finding_whose_path_is_not_a_board_path_is_bad_output() {
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| {
        Ok(json!({"findings": [{
            "path": "tasks/a",
            "code": "probe::task::late",
            "says": "relative",
        }]}))
    });
    let report = fixture.check(None);
    assert_eq!(found(&report)[0].1, Code::PluginBadOutput.as_str());
    assert!(report.findings[0].failed);
}

#[test]
fn a_check_returning_more_than_16_mib_is_too_large() {
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| {
        Ok(json!({"findings": [{
            "path": "/tasks/a",
            "code": "probe::task::late",
            "says": "x".repeat(16 * 1024 * 1024 + 100),
        }]}))
    });
    let report = fixture.check(None);
    assert_eq!(found(&report)[0].1, Code::PluginTooLarge.as_str());
    assert!(report.findings[0].failed);
}

#[test]
fn a_check_returning_more_than_1000_findings_keeps_the_first_1000_and_counts_the_rest() {
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| {
        Ok(json!({"findings": many("/tasks", 1005)}))
    });
    let report = fixture.check(None);
    assert_eq!(report.findings.len(), 1000);
    assert_eq!(report.dropped, [("probe".to_owned(), 5)]);
    // A finding inside a scope is kept even after 1000 outside it.
    let mut scoped = Fixture::new(&["probe"]);
    scoped.add("probe", |_, _, _| {
        let mut items = many("/other", 1005);
        items.push(json!({
            "path": "/tasks/a",
            "code": "probe::task::late",
            "says": "in scope",
        }));
        Ok(json!({"findings": items}))
    });
    let report = scoped.check(Some("/tasks"));
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.dropped, Vec::new());
}

#[test]
fn a_warm_check_with_unchanged_records_makes_no_call_and_a_changed_record_of_a_read_type_makes_one()
{
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| Ok(late()));
    assert_eq!(fixture.check(None).findings.len(), 1);
    assert_eq!(fixture.calls("probe"), 1);
    assert_eq!(fixture.check(None).findings.len(), 1);
    assert_eq!(fixture.calls("probe"), 1, "warm cache hit");
    // A scoped check does not replace the kept findings.
    assert_eq!(fixture.check(Some("/projects")).findings, Vec::new());
    assert_eq!(fixture.calls("probe"), 2);
    assert_eq!(fixture.check(None).findings.len(), 1);
    assert_eq!(fixture.calls("probe"), 2, "kept findings intact");
    // Changing a record of a read type invalidates the cache.
    fixture.board.write("tasks/b.json", Item::File(&task("")));
    assert_eq!(fixture.check(None).findings.len(), 1);
    assert_eq!(fixture.calls("probe"), 3);
}

#[test]
fn a_failed_check_is_not_kept_and_is_called_again() {
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| {
        Err(PluginError {
            code: "probe::check::failed".to_owned(),
            message: "boom".to_owned(),
            fields: Map::new(),
            hint: None,
        })
    });
    assert!(fixture.check(None).findings[0].failed);
    assert!(fixture.check(None).findings[0].failed);
    assert_eq!(fixture.calls("probe"), 2);
}

#[test]
fn the_plain_check_calls_no_plugin() {
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| Ok(late()));
    let mut board = open(&fixture.board);
    let built: Vec<&'static dyn Plugin> = fixture.plugins.iter().map(|(_, p, _)| *p).collect();
    board.build_in(Box::leak(built.into_boxed_slice()));
    let report = board.check(None, None).unwrap();
    assert_eq!(report.findings, Vec::new());
    assert_eq!(fixture.calls("probe"), 0);
}

#[test]
fn a_plugin_whose_name_another_takes_as_a_former_name_fails_though_its_findings_are_kept() {
    let mut fixture = Fixture::new(&["probe"]);
    fixture.add("probe", |_, _, _| Ok(late()));
    assert_eq!(fixture.check(None).findings.len(), 1);
    fixture.add_with_former("newer", &["probe"], |_, _, _| Ok(json!({"findings": []})));
    let report = fixture.check(None);
    assert_eq!(found(&report)[0].1, Code::PluginAmbiguous.as_str());
    assert!(report.findings[0].failed);
}
