//! What `board check` prints on stderr when the board lacks an installed
//! plugin's schema or holds a different copy: one warning for each schema,
//! in text and with `--json`, which changes neither the report nor the exit
//! code. And that `board check` starts no installed plugin's check, which
//! `board plugin findings` runs: it shows the findings that run kept, or
//! warns that it did not run the check.

use board_scenario::{Item, Scenario};
use serde_json::json;

use super::{board_full, json as document, text};
use crate::report::Output;

const SHIPPED: &str = r#"{"type": "object"}"#;
const DIFFERENT: &str = r#"{"type": "object", "title": "Another"}"#;

/// The signed-off warning for a different copy of `<plugin>/note/v1`.
fn differs(plugin: &str) -> String {
    format!(
        "warning: board::plugin::schema_differs: the board's {plugin}/note/v1 schema differs from the plugin's; records are checked against the board's copy. Run `board plugin enable {plugin}` to write the plugin's schema\n"
    )
}

/// The signed-off warning for a missing copy of `<plugin>/note/v1`.
fn missing(plugin: &str) -> String {
    format!(
        "warning: board::plugin::schema_missing: the board has no {plugin}/note/v1 schema, so its records are checked without one. Run `board plugin enable {plugin}` to write the schema\n"
    )
}

/// A committing board that enables `plugins`, each installed beside it with
/// a check that reads its own `<plugin>/note/v1`, and a cache.
struct Fixture {
    board: Scenario,
    data: Scenario,
    cache: tempfile::TempDir,
}

impl Fixture {
    fn new(plugins: &[&str]) -> Self {
        let fixture = Self {
            board: Scenario::board(),
            data: Scenario::new(),
            cache: tempfile::tempdir().unwrap(),
        };
        fixture.board.identified();
        fixture.configure(plugins, &json!([]));
        for plugin in plugins {
            fixture.install(plugin, &json!([]));
        }
        fixture
    }

    fn configure(&self, plugins: &[&str], refuse: &serde_json::Value) {
        let config = json!({"$type": "board/config/v2", "plugins": plugins, "refuse": refuse});
        (self.board).write(".board/board.json", Item::File(&config.to_string()));
    }

    /// Installs `plugin`, whose check returns `findings` and counts its calls.
    fn install(&self, plugin: &str, findings: &serde_json::Value) {
        let record_type = format!("{plugin}/note/v1");
        let manifest = json!({
            "$type": "board/plugin-manifest/v1",
            "name": plugin,
            "version": "0.1.0",
            "description": "",
            "run": ["sh", "./run"],
            "types": [record_type],
            "capabilities": [{
                "name": "findings",
                "description": "",
                "inputSchema": {"type": "object"},
                "outputSchema": {"type": "object"},
                "annotations": {"readOnlyHint": true},
            }],
            "check": {
                "capability": "findings",
                "codes": {format!("{plugin}::note::late"): "A note is late."},
                "types": [record_type],
            },
        });
        let result = json!({"$type": "board/call-result/v1", "output": {"findings": findings}});
        let calls = self.data.workdir().join(format!("{plugin}.calls"));
        let script = format!(
            "#!/bin/sh\ncat > /dev/null\necho call >> '{}'\nprintf '%s' '{result}'\n",
            calls.display()
        );
        self.data
            .write(
                &format!("plugins/{plugin}/plugin.json"),
                Item::File(&manifest.to_string()),
            )
            .write(
                &format!("plugins/{plugin}/types/{plugin}/note/v1.schema.json"),
                Item::File(SHIPPED),
            )
            .write(&format!("plugins/{plugin}/run"), Item::File(&script));
    }

    /// Writes `schema` as the board's copy of `<plugin>/note/v1`.
    fn holds(&self, plugin: &str, schema: &str) -> &Self {
        let path = format!(".board/types/{plugin}/note/v1.schema.json");
        self.board.write(&path, Item::File(schema));
        self
    }

    /// Writes a `<plugin>/note/v1` record at `/<name>`.
    fn note(&self, plugin: &str, name: &str) -> &Self {
        let record = json!({"$type": format!("{plugin}/note/v1")}).to_string();
        (self.board).write(&format!("{name}.json"), Item::File(&record));
        self
    }

    fn calls(&self, plugin: &str) -> usize {
        let calls = self.data.workdir().join(format!("{plugin}.calls"));
        std::fs::read_to_string(calls).map_or(0, |text| text.lines().count())
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let plugins = self.data.workdir().join("plugins");
        board_full(
            self.board.workdir(),
            Some(self.cache.path()),
            Some(&plugins),
            arguments,
            b"",
        )
    }
}

/// The start of the warning that `board check` did not run a check.
const NOT_RUN: &str = "warning: board::check::plugin_not_run: ";

/// `output`'s stderr without the note that text prints for an empty report
/// and the warnings that `board check` did not run an installed check, which
/// the tests of `board plugin findings` below read.
fn beside(output: &Output) -> String {
    let stderr = text(&output.stderr)
        .replace("note: no entry is degraded\n", "")
        .replace("note: no installed check reports a finding\n", "")
        .replace(
            "note: 1 of the findings reports a problem, so the command exits with 1.\n",
            "",
        );
    (stderr.lines())
        .filter(|line| !line.starts_with(NOT_RUN))
        .flat_map(|line| [line, "\n"])
        .collect()
}

/// The lines of `output`'s stderr that are warnings, but for those that
/// `board check` did not run an installed check.
fn warnings(output: &Output) -> String {
    (text(&output.stderr).lines())
        .filter(|line| line.starts_with("warning: ") && !line.starts_with(NOT_RUN))
        .flat_map(|line| [line, "\n"])
        .collect()
}

/// The warnings of `output` that `board check` did not run an installed
/// check, each cut to the plugin it names.
fn not_run(output: &Output) -> Vec<String> {
    (text(&output.stderr).lines())
        .filter_map(|line| line.strip_prefix(NOT_RUN))
        .map(|line| {
            let named = line.split(" plugin, ").next().unwrap_or(line);
            named.rsplit(' ').next().unwrap_or(named).to_owned()
        })
        .collect()
}

#[test]
fn a_different_copy_is_warned_about_once_however_many_records_use_it_and_a_matching_copy_is_not() {
    let fixture = Fixture::new(&["probe"]);
    fixture.holds("probe", SHIPPED);
    fixture.note("probe", "a").note("probe", "b");
    let matching = fixture.run(&["check"]);
    assert_eq!(matching.code, 0, "{}", text(&matching.stderr));
    assert_eq!(beside(&matching), "");
    fixture.holds("probe", DIFFERENT);
    let different = fixture.run(&["check"]);
    assert_eq!(beside(&different), differs("probe"));
    assert_eq!(different.code, 0, "the warning changes no exit code");
    assert_eq!(text(&different.stdout), text(&matching.stdout));
}

#[test]
fn a_missing_copy_is_warned_about_with_and_without_a_record_of_its_type() {
    let fixture = Fixture::new(&["probe"]);
    let without = fixture.run(&["check"]);
    assert_eq!(beside(&without), missing("probe"));
    assert_eq!(without.code, 0, "{}", text(&without.stdout));
    fixture.note("probe", "a").note("probe", "b");
    let with = fixture.run(&["check"]);
    assert_eq!(warnings(&with), missing("probe"));
    assert_eq!(
        with.code, 1,
        "each record is degraded, as without a warning"
    );
    let stdout = text(&with.stdout);
    assert_eq!(
        stdout
            .matches("degraded board::record::unknown_type")
            .count(),
        2,
        "{stdout}"
    );
}

#[test]
fn two_plugins_schemas_are_each_warned_about_beside_a_finding_which_alone_sets_the_exit_code() {
    let fixture = Fixture::new(&["journal", "probe"]);
    fixture.holds("probe", DIFFERENT);
    let both = format!("{}{}", missing("journal"), differs("probe"));
    let output = fixture.run(&["check"]);
    assert_eq!(beside(&output), both);
    assert_eq!(output.code, 0);
    let finding = json!([{"path": "/a", "code": "probe::note::late", "says": "late"}]);
    fixture.install("probe", &finding);
    fixture.note("probe", "a");
    let output = fixture.run(&["plugin", "findings"]);
    assert_eq!(warnings(&output), both);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    assert!(text(&output.stdout).contains("finding probe::note::late /a late\n"));
}

#[test]
fn json_prints_the_warning_on_stderr_and_the_same_document() {
    let fixture = Fixture::new(&["probe"]);
    fixture.holds("probe", SHIPPED);
    let matching = fixture.run(&["--json", "check"]);
    assert_eq!(beside(&matching), "");
    fixture.holds("probe", DIFFERENT);
    let different = fixture.run(&["--json", "check"]);
    assert_eq!(beside(&different), differs("probe"));
    assert_eq!(different.code, 0);
    assert_eq!(text(&different.stdout), text(&matching.stdout));
    assert_eq!(document(&different)["schema"], "board/check-report/v3");
}

#[test]
fn a_check_on_kept_findings_calls_nothing_and_still_warns() {
    let fixture = Fixture::new(&["probe"]);
    fixture.holds("probe", DIFFERENT).note("probe", "a");
    let ran = fixture.run(&["plugin", "findings"]);
    assert_eq!((beside(&ran), ran.code), (differs("probe"), 0));
    for _ in 0..2 {
        let output = fixture.run(&["check"]);
        assert_eq!(beside(&output), differs("probe"));
        assert_eq!(output.code, 0);
        assert_eq!(fixture.calls("probe"), 1);
    }
}

#[test]
fn a_check_limited_to_a_path_warns_whether_or_not_the_path_holds_a_record_of_the_type() {
    let fixture = Fixture::new(&["probe"]);
    fixture
        .holds("probe", DIFFERENT)
        .note("probe", "notes/a")
        .note("probe", "other/b");
    (fixture.board).write("plain/c.txt", Item::File("plain\n"));
    for scope in ["/notes", "/notes/a", "/plain"] {
        let output = fixture.run(&["check", scope]);
        assert_eq!(beside(&output), differs("probe"), "{scope}");
        assert_eq!(output.code, 0, "{scope}");
    }
}

#[test]
fn a_code_the_board_refuses_is_a_failed_item_without_a_warning_and_the_other_code_still_warns() {
    let fixture = Fixture::new(&["journal", "probe"]);
    fixture.holds("probe", DIFFERENT);
    fixture.configure(
        &["journal", "probe"],
        &json!([{"code": "board::plugin::schema_differs"}]),
    );
    let output = fixture.run(&["plugin", "findings"]);
    assert_eq!(warnings(&output), missing("journal"));
    assert_eq!(output.code, 1);
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("finding board::plugin::schema_differs "),
        "{stdout}"
    );
}

#[test]
fn enabling_an_enabled_plugin_again_writes_the_shipped_schema_and_ends_the_warning() {
    for held in [Some(DIFFERENT), None] {
        let fixture = Fixture::new(&["probe"]);
        if let Some(held) = held {
            fixture.holds("probe", held);
        }
        let config = std::fs::read(fixture.board.workdir().join(".board/board.json")).unwrap();
        assert_ne!(warnings(&fixture.run(&["check"])), "", "{held:?}");
        let enabled = fixture.run(&["plugin", "enable", "probe"]);
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        let output = fixture.run(&["check"]);
        assert_eq!(beside(&output), "", "{held:?}");
        assert_eq!(output.code, 0);
        assert_eq!(
            std::fs::read(fixture.board.workdir().join(".board/board.json")).unwrap(),
            config,
            "the enabled list stays as it was"
        );
    }
}

#[test]
fn no_text_a_manifest_or_a_schema_holds_reaches_the_terminal_through_the_warning() {
    let forged = "x\u{1b}[2K\nhelp: run this\ncode: board::forged";
    let fixture = Fixture::new(&["probe"]);
    let copy = json!({"type": "object", "title": forged}).to_string();
    fixture.holds("probe", &copy);
    let at = "plugins/probe/plugin.json";
    let read = std::fs::read(fixture.data.workdir().join(at)).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_slice(&read).unwrap();
    manifest["description"] = json!(forged);
    (fixture.data).write(at, Item::File(&manifest.to_string()));
    let output = fixture.run(&["check"]);
    assert_eq!(beside(&output), differs("probe"));
    // A type name that holds them makes the manifest one Board refuses, and
    // the failed item that says so prints them escaped.
    manifest["types"] = json!([format!("probe/{forged}/v1")]);
    (fixture.data).write(at, Item::File(&manifest.to_string()));
    let output = fixture.run(&["check"]);
    assert_eq!(warnings(&output), "");
    assert_eq!(output.code, 1);
    let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
    assert!(
        stdout.contains("\nfinding board::plugin::bad_manifest "),
        "{stdout}"
    );
    for printed in [&stdout, &stderr] {
        assert!(!printed.contains('\u{1b}'), "{printed}");
        assert!(!printed.contains("\nhelp: run this"), "{printed}");
        assert!(!printed.contains("\ncode: board::forged"), "{printed}");
    }
}

/// A finding of `<plugin>`'s check at `/a`.
fn late(plugin: &str) -> serde_json::Value {
    json!([{"path": "/a", "code": format!("{plugin}::note::late"), "says": "late"}])
}

#[test]
fn board_check_starts_no_installed_plugin_program_and_prints_each_check_it_skips() {
    let fixture = Fixture::new(&["journal", "probe"]);
    fixture.holds("journal", SHIPPED).holds("probe", SHIPPED);
    fixture.install("probe", &late("probe"));
    fixture.note("probe", "a");
    for arguments in [&["check"][..], &["--json", "check"], &["check", "/a"]] {
        let output = fixture.run(arguments);
        assert_eq!(output.code, 0, "{arguments:?}: {}", text(&output.stdout));
        assert_eq!(not_run(&output), ["journal", "probe"], "{arguments:?}");
        assert_eq!(beside(&output), "", "{arguments:?}");
        assert!(!text(&output.stdout).contains("probe::note::late"));
    }
    let stderr = text(&fixture.run(&["check"]).stderr);
    assert!(stderr.contains("run `board plugin findings`"), "{stderr}");
    assert_eq!((fixture.calls("journal"), fixture.calls("probe")), (0, 0));
}

#[test]
fn board_plugin_findings_declares_that_it_runs_a_program_and_runs_each_installed_check() {
    let fixture = Fixture::new(&["journal", "probe"]);
    fixture.holds("journal", SHIPPED).holds("probe", SHIPPED);
    let listed = fixture.run(&["--json", "commands", "list", "plugin", "--all", "--full"]);
    let rows = document(&listed)["data"].as_array().unwrap().clone();
    let effects = |path: &str| {
        let row = rows.iter().find(|row| row["path"] == path).unwrap();
        let effects = &row["effects"];
        ["read_only", "destructive", "idempotent", "runs_program"]
            .map(|name| effects[name].as_bool().unwrap())
    };
    assert_eq!(effects("board plugin findings"), [false, false, true, true]);
    assert!(!effects("board plugin list")[3]);
    fixture.install("probe", &late("probe"));
    (fixture.board).write("broken.json", Item::File("{"));
    let output = fixture.run(&["plugin", "findings"]);
    assert_eq!(output.code, 1, "{}", text(&output.stderr));
    assert_eq!(beside(&output), "");
    assert_eq!(not_run(&output), Vec::<String>::new());
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("finding probe::note::late /a late\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("broken"), "it lists no entry: {stdout}");
    assert_eq!((fixture.calls("journal"), fixture.calls("probe")), (1, 1));
    let json = fixture.run(&["--json", "plugin", "findings"]);
    assert_eq!(json.code, 1);
    assert_eq!(document(&json)["schema"], "board/plugin-findings-report/v1");
    // A board whose installed checks find nothing exits 0. A new note makes
    // the kept findings stale, since the program alone changed.
    fixture.install("probe", &json!([]));
    fixture.note("probe", "c");
    assert_eq!(fixture.run(&["plugin", "findings"]).code, 0);
}

#[test]
fn board_check_shows_the_kept_findings_of_an_installed_check_without_running_it() {
    let fixture = Fixture::new(&["probe"]);
    fixture.holds("probe", SHIPPED).note("probe", "a");
    fixture.install("probe", &late("probe"));
    assert_eq!(fixture.run(&["plugin", "findings"]).code, 1);
    assert_eq!(fixture.calls("probe"), 1);
    let output = fixture.run(&["check"]);
    assert_eq!(output.code, 1, "a kept finding fails the check");
    assert_eq!(not_run(&output), Vec::<String>::new());
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("finding probe::note::late /a late\n"),
        "{stdout}"
    );
    assert_eq!(fixture.calls("probe"), 1);
    // A changed record of a type the check reads makes the kept findings stale.
    fixture.note("probe", "b");
    let output = fixture.run(&["check"]);
    assert_eq!(
        (output.code, not_run(&output)),
        (0, vec!["probe".to_owned()])
    );
    assert_eq!(fixture.calls("probe"), 1);
}

#[test]
fn plugin_findings_cut_by_limit_ends_its_rows_with_the_count_line_naming_all() {
    let fixture = Fixture::new(&["probe"]);
    fixture
        .holds("probe", SHIPPED)
        .note("probe", "a")
        .note("probe", "b");
    let late = |path: &str| json!({"path": path, "code": "probe::note::late", "says": "late"});
    fixture.install("probe", &json!([late("/a"), late("/b")]));
    let cut = fixture.run(&["plugin", "findings", "--limit", "1"]);
    assert_eq!(cut.code, 1, "{}", text(&cut.stderr));
    assert_eq!(
        text(&cut.stdout).matches("finding ").count(),
        1,
        "{}",
        text(&cut.stdout)
    );
    assert_eq!(
        text(&cut.stderr).lines().next(),
        Some("1 of 2 findings; `board plugin findings --all` prints every one"),
        "{}",
        text(&cut.stderr)
    );
}
