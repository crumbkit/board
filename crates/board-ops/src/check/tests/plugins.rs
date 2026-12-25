//! A plugin's own findings in `check`: which plugins are called, what a
//! failed check gives, the caps on what one returns, and the findings the
//! index keeps until an entry of a type the check reads changes.

use std::path::PathBuf;

use board_model::{Code, LogicalPath};
use board_plugin::Limits;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use crate::tests::{TASK_SCHEMA, board, open, task};
use crate::{CheckReport, Finding, Plugins};

mod silent;

/// A board with a task at `/tasks/a`, the plugins directory beside it, and
/// a cache.
struct Fixture {
    board: Scenario,
    data: Scenario,
    cache: tempfile::TempDir,
}

/// What a check plugin answers with: `output` as its call result.
fn answering(output: &Value) -> String {
    let result = json!({"$type": "board/call-result/v1", "output": output});
    format!("printf '%s' '{result}'\n")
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

impl Fixture {
    /// A board enabling `enabled`.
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
            data: Scenario::new(),
            cache: tempfile::tempdir().unwrap(),
        }
    }

    /// Installs `name`, whose check reads `lr/task/v1`, lists the code
    /// `<name>::task::late` and runs `script` after counting its call.
    fn install(&self, name: &str, script: &str, timeout: Option<u32>) -> &Self {
        let mut capability = json!({
            "name": "check",
            "description": "",
            "inputSchema": {"type": "object"},
            "outputSchema": {"type": "object"},
            "annotations": {"readOnlyHint": true},
        });
        if let Some(timeout) = timeout {
            capability["timeout"] = json!(timeout);
        }
        let manifest = json!({
            "$type": "board/plugin-manifest/v1",
            "name": name,
            "version": "0.1.0",
            "description": "",
            "run": ["sh", "./run"],
            "capabilities": [capability],
            "check": {
                "capability": "check",
                "codes": {format!("{name}::task::late"): "A task is late."},
                "types": ["lr/task/v1"],
            },
        });
        let calls = self.calls_file(name);
        let script = format!(
            "#!/bin/sh\ncat > /dev/null\necho call >> '{}'\n{script}",
            calls.display()
        );
        self.data
            .write(
                &format!("plugins/{name}/plugin.json"),
                Item::File(&manifest.to_string()),
            )
            .write(&format!("plugins/{name}/run"), Item::File(&script));
        self
    }

    fn calls_file(&self, name: &str) -> PathBuf {
        self.data.workdir().join(format!("{name}.calls"))
    }

    /// How many times `name`'s check has been called.
    fn calls(&self, name: &str) -> usize {
        std::fs::read_to_string(self.calls_file(name)).map_or(0, |text| text.lines().count())
    }

    /// `plugin findings`, which runs each installed check.
    fn check(&self, scope: Option<&str>) -> CheckReport {
        self.checked(scope, true)
    }

    /// `plugin findings` when `installed`, else `check`.
    fn checked(&self, scope: Option<&str>, installed: bool) -> CheckReport {
        let directory = self.data.workdir().join("plugins");
        let plugins = Plugins {
            directory: Some(&directory),
            cache: Some(self.cache.path()),
            limits: Limits::default(),
            ..Plugins::default()
        };
        let scope: Option<LogicalPath> = scope.map(|scope| scope.parse().unwrap());
        let board = open(&self.board);
        let checked = if installed {
            board.check_installed(scope.as_ref(), &plugins)
        } else {
            board.check_with(scope.as_ref(), &plugins)
        };
        checked.unwrap()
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

#[test]
fn an_enabled_plugin_s_finding_is_listed_with_its_hint_and_a_path_filter_keeps_only_those_beneath_it()
 {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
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
    assert_eq!(report.plugins_failed(), 0);
    assert!(report.problems(), "a finding makes check fail");
    assert!(!report.degraded(), "no entry is degraded");
    assert_eq!(found(&fixture.check(Some("/tasks"))).len(), 1);
    assert_eq!(found(&fixture.check(Some("/tasks/a"))).len(), 1);
    assert_eq!(fixture.check(Some("/projects")).findings, []);
}

#[test]
fn an_installed_plugin_whose_schema_the_board_lacks_or_holds_differently_still_reports_unless_the_board_refuses_it()
 {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    let at = fixture.data.workdir().join("plugins/probe/plugin.json");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(at).unwrap()).unwrap();
    manifest["types"] = json!(["probe/note/v1"]);
    let schema = "types/probe/note/v1.schema.json";
    fixture
        .data
        .write(
            "plugins/probe/plugin.json",
            Item::File(&manifest.to_string()),
        )
        .write(
            &format!("plugins/probe/{schema}"),
            Item::File(r#"{"type": "object"}"#),
        );
    let config = |refuse: &Value| {
        let config = json!({"$type": "board/config/v2", "plugins": ["probe"], "refuse": refuse});
        (fixture.board).write(".board/board.json", Item::File(&config.to_string()));
    };
    for code in [Code::PluginSchemaMissing, Code::PluginSchemaDiffers] {
        config(&json!([]));
        let report = fixture.check(None);
        assert_eq!(
            found(&report),
            [("probe", "probe::task::late", "/tasks/a", false)],
            "{code:?}"
        );
        config(&json!([{"code": code.as_str()}]));
        // A scoped check reads no kept findings, so it calls the plugin.
        let report = fixture.check(Some("/tasks"));
        assert_eq!(report.plugins_failed(), 1, "{code:?}");
        assert_eq!(found(&report)[0].1, code.as_str());
        // The next code's copy: one that differs from the shipped schema.
        fixture.board.write(
            &format!(".board/{schema}"),
            Item::File(r#"{"type": "object", "title": "Another"}"#),
        );
    }
}

#[test]
fn a_plugin_the_root_board_does_not_enable_is_never_called_and_a_board_without_one_checks_clean() {
    let fixture = Fixture::new(&[]);
    fixture.install("probe", &answering(&late()), None);
    let report = fixture.check(None);
    assert_eq!(report.findings, []);
    assert!(!report.problems());
    assert_eq!(fixture.calls("probe"), 0);
}

#[test]
fn a_mounted_board_s_plugins_are_never_called() {
    let fixture = Fixture::new(&[]);
    fixture.install("probe", &answering(&late()), None);
    let library = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "plugins": ["probe"]}"#;
    let commit = library.commit(&[
        (".board/board.json", config),
        (".board/types/lr/task/v1.schema.json", TASK_SCHEMA),
        ("tasks/b.json", &task("")),
    ]);
    let mount = format!(
        r#"{{"$type": "board/mount/v1", "repo": "{}", "follow": "main", "commit": "{commit}"}}"#,
        library.path()
    );
    fixture.board.write("vendor.json", Item::File(&mount));
    let report = fixture.check(None);
    assert_eq!(report.findings, []);
    assert_eq!(fixture.calls("probe"), 0);
    // The same plugin enabled by the root board runs.
    fixture.board.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["probe"]}"#),
    );
    assert_eq!(found(&fixture.check(None)).len(), 1);
    assert_eq!(fixture.calls("probe"), 1);
}

#[test]
fn a_check_that_refuses_times_out_or_reports_an_undeclared_code_gives_one_failed_item_and_others_still_report()
 {
    let fixture = Fixture::new(&["good", "refusing", "slow", "stray", "unplaced"]);
    let refusal = r#"{"$type": "board/error/v1", "code": "refusing::check::broken", "message": "the check broke"}"#;
    let stray =
        json!({"findings": [{"path": "/tasks/a", "code": "stray::task::other", "says": "x"}]});
    let unplaced = json!({"findings": [{"code": "unplaced::task::late", "says": "x"}]});
    let good =
        json!({"findings": [{"path": "/tasks/a", "code": "good::task::late", "says": "late"}]});
    fixture
        .install("good", &answering(&good), None)
        .install(
            "refusing",
            &format!("printf '%s' '{refusal}'\nexit 1\n"),
            None,
        )
        .install("slow", "sleep 5\n", Some(1))
        .install("stray", &answering(&stray), None)
        .install("unplaced", &answering(&unplaced), None);
    let report = fixture.check(None);
    let manifest = |name: &str| {
        let file = fixture
            .data
            .workdir()
            .join("plugins")
            .join(name)
            .join("plugin.json");
        file.display().to_string()
    };
    let (refusing, slow, stray, unplaced) = (
        manifest("refusing"),
        manifest("slow"),
        manifest("stray"),
        manifest("unplaced"),
    );
    assert_eq!(
        found(&report),
        [
            ("good", "good::task::late", "/tasks/a", false),
            (
                "refusing",
                "refusing::check::broken",
                refusing.as_str(),
                true
            ),
            ("slow", Code::PluginTimeout.as_str(), slow.as_str(), true),
            (
                "stray",
                Code::PluginBadOutput.as_str(),
                stray.as_str(),
                true
            ),
            (
                "unplaced",
                Code::PluginBadOutput.as_str(),
                unplaced.as_str(),
                true
            ),
        ]
    );
    assert_eq!(report.plugins_failed(), 4);
    let says = |plugin: &str| {
        let finding = report.findings.iter().find(|f| f.plugin == plugin).unwrap();
        finding.says.clone()
    };
    assert!(
        says("stray").contains("stray::task::other"),
        "{}",
        says("stray")
    );
    assert!(says("unplaced").contains("path"), "{}", says("unplaced"));
    // A failed path filter keeps a failed check: its findings are unknown.
    assert_eq!(fixture.check(Some("/projects")).plugins_failed(), 4);
}

#[test]
fn a_finding_whose_path_is_not_a_board_path_is_bad_output() {
    let fixture = Fixture::new(&["probe"]);
    let output =
        json!({"findings": [{"path": "tasks/a", "code": "probe::task::late", "says": "x"}]});
    fixture.install("probe", &answering(&output), None);
    let report = fixture.check(None);
    assert_eq!(found(&report)[0].1, Code::PluginBadOutput.as_str());
    assert_eq!(report.plugins_failed(), 1);
}

#[test]
fn a_check_returning_more_than_1000_findings_keeps_the_first_1000_and_counts_the_rest() {
    let fixture = Fixture::new(&["probe"]);
    let many: Vec<Value> = (0..1003)
        .map(|n| json!({"path": "/tasks/a", "code": "probe::task::late", "says": format!("{n}")}))
        .collect();
    let output = json!({"findings": many});
    // The output is too long for one argument to printf.
    let result = json!({"$type": "board/call-result/v1", "output": output});
    fixture
        .data
        .write("many.json", Item::File(&result.to_string()));
    let file = fixture.data.workdir().join("many.json");
    fixture.install("probe", &format!("cat '{}'\n", file.display()), None);
    let report = fixture.check(None);
    assert_eq!(report.findings.len(), 1000);
    assert_eq!(report.findings[999].says, "999");
    assert_eq!(report.dropped, [("probe".to_owned(), 3)]);
    // The kept findings keep the count.
    assert_eq!(fixture.check(None).dropped, [("probe".to_owned(), 3)]);
    assert_eq!(fixture.calls("probe"), 1);
}

#[test]
fn a_warm_check_with_unchanged_records_makes_no_call_and_a_changed_record_of_a_read_type_makes_one()
{
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    assert_eq!(found(&fixture.check(None)).len(), 1);
    assert_eq!(fixture.calls("probe"), 1);
    assert_eq!(
        found(&fixture.check(None)).len(),
        1,
        "kept findings are listed"
    );
    assert_eq!(fixture.calls("probe"), 1);
    fixture.board.write("notes.md", Item::File("# notes"));
    fixture.check(None);
    assert_eq!(
        fixture.calls("probe"),
        1,
        "a file of no type the check reads"
    );
    fixture.board.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "b"}"#),
    );
    fixture.check(None);
    assert_eq!(fixture.calls("probe"), 2, "a changed task");
    fixture.board.write("tasks/c.json", Item::File(&task("")));
    fixture.check(None);
    assert_eq!(fixture.calls("probe"), 3, "a new task");
    fixture.check(Some("/tasks"));
    assert_eq!(fixture.calls("probe"), 4, "a scoped check calls every time");
    fixture.check(None);
    assert_eq!(fixture.calls("probe"), 4);
}

#[test]
fn an_installed_plugin_s_check_runs_its_own_program_beside_a_copy_the_board_holds() {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    let record = r#"{"$type": "board/plugin/v1", "summary": "Runs probe.", "customises": "probe"}"#;
    let code = "def check(input): return {\"findings\": []}\n";
    (fixture.board)
        .write("plugins/probe/plugin.json", Item::File(record))
        .write("plugins/probe/main.star", Item::File(code));
    let report = fixture.check(None);
    assert_eq!(
        found(&report),
        [("probe", "probe::task::late", "/tasks/a", false)]
    );
    assert_eq!(report.warnings, Vec::<String>::new());
    assert_eq!(fixture.calls("probe"), 1);
}

#[test]
fn a_check_whose_manifest_changes_under_the_same_version_is_called_again_and_an_unchanged_one_is_not()
 {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    fixture.check(None);
    fixture.check(None);
    assert_eq!(fixture.calls("probe"), 1);
    let at = fixture.data.workdir().join("plugins/probe/plugin.json");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(at).unwrap()).unwrap();
    manifest["check"]["codes"] = json!({"probe::task::overdue": "A task is late."});
    fixture.data.write(
        "plugins/probe/plugin.json",
        Item::File(&manifest.to_string()),
    );
    let report = fixture.check(None);
    assert_eq!(fixture.calls("probe"), 2);
    assert_eq!(
        found(&report)[0].1,
        Code::PluginBadOutput.as_str(),
        "the renamed code is no longer listed"
    );
}

#[test]
fn a_failed_check_is_not_kept_and_is_called_again() {
    let fixture = Fixture::new(&["probe"]);
    let refusal = r#"{"$type": "board/error/v1", "code": "probe::check::broken", "message": "m"}"#;
    fixture.install("probe", &format!("printf '%s' '{refusal}'\nexit 1\n"), None);
    fixture.check(None);
    fixture.check(None);
    assert_eq!(fixture.calls("probe"), 2);
}

#[test]
fn the_plain_check_calls_no_plugin() {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    let report = open(&fixture.board)
        .check(None, Some(fixture.cache.path()))
        .unwrap();
    assert_eq!(report.findings, []);
    assert_eq!(fixture.calls("probe"), 0);
}

#[test]
fn check_starts_no_installed_check_shows_its_kept_findings_and_warns_once_when_none_are_kept() {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    let report = fixture.checked(None, false);
    assert_eq!(fixture.calls("probe"), 0);
    assert_eq!(report.findings, []);
    assert!(
        !report.problems(),
        "a check it did not run sets no exit code"
    );
    let [warning] = report.warnings.as_slice() else {
        panic!("{:?}", report.warnings);
    };
    assert!(
        warning.starts_with("board::check::plugin_not_run: ") && warning.contains("probe"),
        "{warning}"
    );
    assert!(warning.contains("`board plugin findings`"), "{warning}");
    assert_eq!(found(&fixture.check(None)).len(), 1);
    assert_eq!(fixture.calls("probe"), 1);
    let report = fixture.checked(None, false);
    assert_eq!(
        found(&report),
        [("probe", "probe::task::late", "/tasks/a", false)]
    );
    assert_eq!(report.warnings, Vec::<String>::new());
    assert_eq!(fixture.calls("probe"), 1);
    // A scoped check keys no findings, so it shows none and warns again.
    let scoped = fixture.checked(Some("/tasks"), false);
    assert_eq!((scoped.findings.len(), scoped.warnings.len()), (0, 1));
    fixture.board.write("tasks/c.json", Item::File(&task("")));
    assert_eq!(fixture.checked(None, false).warnings.len(), 1, "a new task");
    assert_eq!(fixture.calls("probe"), 1);
}

#[test]
fn plugin_findings_lists_no_entry_and_check_still_lists_degraded_entries() {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&json!({"findings": []})), None);
    fixture.board.write("tasks/b.json", Item::File("{"));
    let installed = fixture.check(None);
    assert_eq!((installed.entries.len(), installed.problems()), (0, false));
    assert!(fixture.checked(None, false).degraded());
}
