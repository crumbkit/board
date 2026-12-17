//! That a check never passes in silence over a finding past the cap or an
//! enabled plugin whose manifest Board refuses.

use super::*;

/// `count` findings of `probe` at `path`, numbered from 0.
fn many(path: &str, count: usize) -> Vec<Value> {
    (0..count)
        .map(|n| json!({"path": path, "code": "probe::task::late", "says": format!("{n}")}))
        .collect()
}

impl Fixture {
    /// Installs `probe`, whose check returns `findings`, however many.
    fn returning(&self, findings: &[Value]) -> &Self {
        let result =
            json!({"$type": "board/call-result/v1", "output": {"findings": findings}}).to_string();
        // The output is too long for one argument to printf.
        self.data.write("many.json", Item::File(&result));
        let file = self.data.workdir().join("many.json");
        self.install("probe", &format!("cat '{}'\n", file.display()), None)
    }

    /// The path of the file at `path` in the plugins directory.
    fn plugin_file(&self, path: &str) -> String {
        let file = self.data.workdir().join("plugins").join(path);
        file.display().to_string()
    }

    /// The manifest installed for `name`.
    fn manifest(&self, name: &str) -> Value {
        let file = self.plugin_file(&format!("{name}/plugin.json"));
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    /// Writes `text` as `name`'s `plugin.json`.
    fn rewrite(&self, name: &str, text: &str) {
        let path = format!("plugins/{name}/plugin.json");
        self.data.write(&path, Item::File(text));
    }
}

#[test]
fn a_finding_in_the_path_is_listed_after_1000_outside_it_and_the_check_notes_none_dropped() {
    let fixture = Fixture::new(&["probe"]);
    let mut findings = many("/aa", 1000);
    findings.extend(many("/tasks/a", 1));
    fixture.returning(&findings);
    let report = fixture.check(Some("/tasks"));
    assert_eq!(
        found(&report),
        [("probe", "probe::task::late", "/tasks/a", false)]
    );
    assert!(report.problems(), "the finding makes check fail");
    assert_eq!(report.dropped, [], "none in the path is dropped");
    assert!(!fixture.check(Some("/projects")).problems());
}

#[test]
fn a_path_with_more_than_1000_findings_lists_its_first_1000_and_counts_only_its_own_dropped() {
    let fixture = Fixture::new(&["probe"]);
    let mut findings = many("/aa", 500);
    findings.extend(many("/tasks/a", 1002));
    findings.extend(many("/zz", 7));
    fixture.returning(&findings);
    let report = fixture.check(Some("/tasks"));
    assert_eq!(report.findings.len(), 1000);
    assert!(report.findings.iter().all(|found| found.path == "/tasks/a"));
    assert_eq!(report.findings[999].says, "999");
    assert_eq!(report.dropped, [("probe".to_owned(), 2)]);
    assert!(report.problems());
}

#[test]
fn a_check_of_one_path_changes_neither_the_next_path_s_findings_nor_the_kept_ones() {
    let fixture = Fixture::new(&["probe"]);
    let mut findings = many("/aa", 1000);
    findings.extend(many("/tasks/a", 1));
    fixture.returning(&findings);
    (fixture.board).write("aa/note.md", Item::File("# note"));
    // The kept findings hold none of /tasks, which is past the cap.
    let whole = fixture.check(None);
    assert!(whole.findings.iter().all(|found| found.path == "/aa"));
    assert_eq!(whole.dropped, [("probe".to_owned(), 1)]);
    assert_eq!(fixture.check(Some("/tasks")).findings.len(), 1);
    assert_eq!(fixture.check(Some("/aa")).findings.len(), 1000);
    let calls = fixture.calls("probe");
    let warm = fixture.check(None);
    assert_eq!(
        warm.findings, whole.findings,
        "as the whole check left them"
    );
    assert_eq!(warm.dropped, whole.dropped);
    assert_eq!(fixture.calls("probe"), calls);
}

/// Asserts that a check, whole or of one path, gives one failed item for
/// `probe`, at `probe`'s manifest, whose reason holds `why`, and that a
/// board that does not enable `probe` says nothing of it.
#[track_caller]
fn assert_refused(fixture: &Fixture, why: &str) {
    let manifest = fixture.plugin_file("probe/plugin.json");
    for scope in [None, Some("/projects")] {
        let report = fixture.check(scope);
        let refused = [(
            "probe",
            Code::PluginBadManifest.as_str(),
            manifest.as_str(),
            true,
        )];
        assert_eq!(found(&report), refused, "{scope:?}");
        assert_eq!(report.plugins_failed(), 1);
        assert!(report.problems(), "the refused manifest makes check fail");
        let says = &report.findings[0].says;
        assert!(
            says.starts_with("plugin probe has a bad manifest: ") && says.contains(why),
            "{says}"
        );
        assert!(report.findings[0].hint.is_some());
    }
    let disabled = r#"{"$type": "board/config/v1", "plugins": []}"#;
    (fixture.board).write(".board/board.json", Item::File(disabled));
    let report = fixture.check(None);
    assert_eq!(report.findings, [], "a plugin no board enables is silent");
    assert!(!report.problems());
}

/// A board enabling `probe`, whose check reports one finding and which
/// keeps it, so a kept finding cannot hide the refusal.
fn kept() -> Fixture {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    assert_eq!(found(&fixture.check(None))[0].1, "probe::task::late");
    fixture
}

#[test]
fn an_enabled_plugin_whose_manifest_is_cut_off_is_one_failed_item() {
    let fixture = kept();
    let text = fixture.manifest("probe").to_string();
    fixture.rewrite("probe", &text[..text.len() / 2]);
    assert_refused(&fixture, "the manifest is not strict JSON");
}

#[test]
fn an_enabled_plugin_whose_manifest_has_a_newer_board_s_field_is_one_failed_item() {
    let fixture = kept();
    let mut manifest = fixture.manifest("probe");
    manifest["from_a_newer_board"] = json!(true);
    fixture.rewrite("probe", &manifest.to_string());
    assert_refused(&fixture, "from_a_newer_board");
}

#[test]
fn an_enabled_plugin_whose_check_lost_its_read_only_hint_is_one_failed_item() {
    let fixture = kept();
    let mut manifest = fixture.manifest("probe");
    manifest["capabilities"][0]["annotations"] = json!({});
    fixture.rewrite("probe", &manifest.to_string());
    assert_refused(&fixture, "readOnlyHint");
}

#[test]
fn an_enabled_plugin_without_a_schema_it_ships_is_one_failed_item_and_with_it_runs() {
    let fixture = kept();
    let mut manifest = fixture.manifest("probe");
    manifest["types"] = json!(["probe/note/v1"]);
    fixture.rewrite("probe", &manifest.to_string());
    let schema = "plugins/probe/types/probe/note/v1.schema.json";
    (fixture.data).write(schema, Item::File(r#"{"type": "object"}"#));
    assert_eq!(found(&fixture.check(None))[0].1, "probe::task::late");
    fixture.data.write(schema, Item::Deleted);
    assert_refused(&fixture, "is missing or cannot be read");
}

#[test]
fn an_enabled_plugin_s_directory_without_a_manifest_is_one_failed_item() {
    let fixture = kept();
    (fixture.data).write("plugins/probe/plugin.json", Item::Deleted);
    assert_refused(&fixture, "holds no readable plugin.json");
}

#[test]
fn an_enabled_plugin_in_a_directory_of_another_name_is_one_failed_item_unless_its_own_is_there_too()
{
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&late()), None);
    let manifest = fixture.manifest("probe").to_string();
    fixture.rewrite("Probe-old", &manifest);
    // A copy beside the working plugin changes nothing.
    assert_eq!(found(&fixture.check(None))[0].1, "probe::task::late");
    fixture.data.write("plugins/probe", Item::Deleted);
    let report = fixture.check(None);
    let path = fixture.plugin_file("Probe-old/plugin.json");
    assert_eq!(
        found(&report),
        [(
            "probe",
            Code::PluginBadManifest.as_str(),
            path.as_str(),
            true
        )]
    );
    assert!(
        report.findings[0].says.contains("its directory is"),
        "{}",
        report.findings[0].says
    );
}

#[test]
fn a_refused_manifest_stops_no_other_plugin_s_check() {
    let fixture = Fixture::new(&["broken", "probe"]);
    fixture
        .install("broken", &answering(&late()), None)
        .install("probe", &answering(&late()), None);
    fixture.rewrite("broken", "{");
    let report = fixture.check(None);
    let codes: Vec<&str> = (found(&report).iter()).map(|found| found.1).collect();
    assert_eq!(codes, ["board::plugin::bad_manifest", "probe::task::late"]);
    assert_eq!(report.plugins_failed(), 1);
}

#[test]
fn a_plugin_whose_name_another_takes_as_a_former_name_fails_though_its_findings_are_kept() {
    let fixture = Fixture::new(&["probe"]);
    fixture.install("probe", &answering(&json!({"findings": []})), None);
    assert!(!fixture.check(None).problems());
    fixture.install("other", &answering(&json!({"findings": []})), None);
    let mut manifest = fixture.manifest("other");
    manifest["former_names"] = json!(["probe"]);
    fixture.rewrite("other", &manifest.to_string());
    let report = fixture.check(None);
    assert_eq!(report.plugins_failed(), 1);
    let path = fixture.plugin_file("probe/plugin.json");
    let failed = ("probe", "board::plugin::ambiguous", path.as_str(), true);
    assert_eq!(found(&report), [failed]);
}
