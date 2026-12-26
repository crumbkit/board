//! Board refreshes a built-in plugin's schemas in a board when no stored
//! record needs the older copy.

use std::sync::Mutex;

use board_model::{CapabilityName, Code, LogicalPath, RecordType, RefusalCode};
use board_plugin::{CallReport, Manifest, Target};
use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use crate::host::{Host, Plugin, PluginError};
use crate::plugins::refresh_hint;
use crate::put::{Expect, PutError, PutReport};
use crate::tests::open;
use crate::{Board, CallFailed, Plugins};

const NOTE: &str = "notes/note/v1";
const LOG: &str = "notes/log/v1";
const NOTE_COPY: &str = ".board/types/notes/note/v1.schema.json";
const LOG_COPY: &str = ".board/types/notes/log/v1.schema.json";

/// The board's older copy of the note schema: a title, when given, is a
/// string.
const OLD: &str = r#"{"type": "object", "properties": {"title": {"type": "string"}}}"#;
/// The shipped note schema, which adds `due`, a string when given.
const ADDS_DUE: &str =
    r#"{"type": "object", "properties": {"title": {"type": "string"}, "due": {"type": "string"}}}"#;
/// A log schema the board holds as the plugin ships it.
const LOG_SCHEMA: &str = r#"{"type": "object"}"#;

/// A built-in plugin `notes` shipping each `(type, schema)` it holds, with
/// one capability `c` that answers `{}`.
struct Notes(&'static [(&'static str, &'static str)]);

impl Plugin for Notes {
    fn manifest(&self) -> Manifest {
        let types: Vec<&str> = self.0.iter().map(|(name, _)| *name).collect();
        Manifest::built_in(
            json!({
                "$type": "board/plugin-manifest/v1",
                "name": "notes",
                "version": "0.1.0",
                "description": "",
                "types": types,
                "capabilities": [{
                    "name": "c",
                    "description": "",
                    "inputSchema": {"type": "object"},
                    "outputSchema": {"type": "object"},
                }],
            }),
            board_validate::Schema::compile,
        )
        .unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        (self.0.iter())
            .map(|(name, schema)| (name.parse().unwrap(), serde_json::from_str(schema).unwrap()))
            .collect()
    }

    fn call(&self, _: &dyn Host, _: &CapabilityName, _: Value) -> Result<Value, PluginError> {
        Ok(json!({}))
    }
}

static SHIPS_DUE: [&dyn Plugin; 1] = [&Notes(&[(NOTE, ADDS_DUE)])];
static SHIPS_TWO: [&dyn Plugin; 1] = [&Notes(&[(NOTE, ADDS_DUE), (LOG, LOG_SCHEMA)])];

/// A board that enables notes and commits its puts, holding `files`.
fn enabling(files: &[(&str, &str)]) -> Scenario {
    let scenario = Scenario::board();
    let config = r#"{"$type": "board/config/v1", "plugins": ["notes"]}"#;
    scenario
        .write(".board/board.json", Item::File(config))
        .identified();
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario
}

/// The board in `scenario` with `plugins` built in.
fn built(scenario: &Scenario, plugins: &'static [&'static dyn Plugin]) -> Board {
    let mut board = open(scenario);
    board.build_in(plugins);
    board
}

fn call(
    scenario: &Scenario,
    plugins: &'static [&'static dyn Plugin],
) -> Result<CallReport, CallFailed> {
    let target: Target = "notes.c".parse().unwrap();
    built(scenario, plugins).call(&target, b"{}", &Plugins::default())
}

fn put(
    scenario: &Scenario,
    plugins: &'static [&'static dyn Plugin],
    at: &str,
    record: &str,
) -> Result<PutReport, PutError> {
    let path: LogicalPath = at.parse().unwrap();
    built(scenario, plugins).put(&path, Expect::Any, record.as_bytes())
}

/// [`built`], with puts that refuse what Board would otherwise write with
/// a warning.
fn strictly(scenario: &Scenario, plugins: &'static [&'static dyn Plugin]) -> Board {
    let mut board = built(scenario, plugins);
    board.put_strictly();
    board
}

fn read(scenario: &Scenario, at: &str) -> Value {
    serde_json::from_slice(&std::fs::read(scenario.workdir().join(at)).unwrap()).unwrap()
}

/// `schema` without its release stamp.
fn unstamped(mut schema: Value) -> Value {
    schema.as_object_mut().unwrap().remove("x-board-release");
    schema
}

fn shipped(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn a_call_whose_shipped_schema_adds_an_optional_field_refreshes_the_copy_in_one_commit_and_runs() {
    let scenario = enabling(&[
        (NOTE_COPY, OLD),
        (
            "notes/a.json",
            r#"{"$type": "notes/note/v1", "title": "a"}"#,
        ),
    ]);
    let report = call(&scenario, &SHIPS_DUE).unwrap();
    assert_eq!(report.output, json!({}));
    assert_eq!(report.warnings, Vec::<String>::new());
    let head = scenario.head().unwrap();
    assert_eq!(
        head.message,
        "Refresh the notes plugin's schemas\n\nBoard-Bulk: schema refresh notes"
    );
    assert_eq!(head.files.keys().collect::<Vec<_>>(), [NOTE_COPY]);
    let written = read(&scenario, NOTE_COPY);
    assert!(written["x-board-release"].is_string(), "{written}");
    assert_eq!(unstamped(written), shipped(ADDS_DUE));
}

#[test]
fn a_call_whose_copy_is_current_writes_nothing_and_runs() {
    let scenario = enabling(&[(NOTE_COPY, ADDS_DUE)]);
    let report = call(&scenario, &SHIPS_DUE).unwrap();
    assert_eq!(report.output, json!({}));
    assert!(scenario.head().is_none());
}

#[test]
fn a_call_whose_copy_is_missing_writes_it_and_runs() {
    let scenario = enabling(&[]);
    call(&scenario, &SHIPS_DUE).unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(head.files.keys().collect::<Vec<_>>(), [NOTE_COPY]);
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(ADDS_DUE));
}

#[test]
fn a_call_made_during_a_check_refuses_a_stale_or_missing_copy_and_writes_nothing() {
    let mut plugins = Plugins::default();
    plugins.environment.check = Some("1".into());
    let target: Target = "notes.c".parse().unwrap();
    for (files, code) in [
        (&[(NOTE_COPY, OLD)][..], Code::PluginSchemaDiffers),
        (&[][..], Code::PluginSchemaMissing),
    ] {
        let scenario = enabling(files);
        let failed = (built(&scenario, &SHIPS_DUE).call(&target, b"{}", &plugins)).unwrap_err();
        assert!(matches!(failed, CallFailed::Schema { .. }), "{failed:?}");
        let refusal = failed.refusal();
        assert_eq!(refusal.code, RefusalCode::Board(code));
        assert_eq!(refusal.fields["schema"], json!(NOTE_COPY));
        assert_eq!(
            refusal.hint.as_deref(),
            Some(
                "run any `board call` of the notes plugin with valid input outside `board check` \
                 and `board plugin findings` to replace the board's copies of the notes plugin's \
                 schemas, then run the check again"
            )
        );
        assert!(
            scenario.head().is_none(),
            "{code:?}: the call made no commit"
        );
        let held = std::fs::read_to_string(scenario.workdir().join(NOTE_COPY)).ok();
        assert_eq!(held.as_deref(), files.first().map(|(_, text)| *text));
    }
}

/// A built-in plugin `probe` whose check calls `notes.c` through its host
/// and records whether Board refused the call and with which code.
struct Probe(&'static Mutex<Vec<Result<(), RefusalCode>>>);

impl Plugin for Probe {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(
            json!({
                "$type": "board/plugin-manifest/v1",
                "name": "probe",
                "version": "0.1.0",
                "description": "",
                "capabilities": [{
                    "name": "findings",
                    "description": "",
                    "inputSchema": {"type": "object"},
                    "outputSchema": {"type": "object"},
                    "annotations": {"readOnlyHint": true},
                }],
                "check": {"capability": "findings", "codes": {}, "types": []},
            }),
            board_validate::Schema::compile,
        )
        .unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        Vec::new()
    }

    fn call(&self, host: &dyn Host, _: &CapabilityName, _: Value) -> Result<Value, PluginError> {
        let target: Target = "notes.c".parse().unwrap();
        let called = host.call(&target, &json!({}));
        self.0
            .lock()
            .unwrap()
            .push(called.map(|_| ()).map_err(|refusal| refusal.code));
        Ok(json!({"findings": []}))
    }
}

static PROBED: Mutex<Vec<Result<(), RefusalCode>>> = Mutex::new(Vec::new());
static PROBE: Probe = Probe(&PROBED);
static PROBES_NOTES: [&dyn Plugin; 2] = [&Notes(&[(NOTE, ADDS_DUE)]), &PROBE];

/// `board check` itself tells the calls it makes that they run during a
/// check: a built-in plugin's check that calls another built-in plugin
/// gets that call refused beside its stale copy, and nothing is written.
/// The same call made outside a check replaces the copy. This test alone
/// uses [`PROBED`].
#[test]
fn a_call_that_a_built_in_plugin_s_check_makes_refuses_a_stale_copy_and_one_outside_a_check_refreshes_it()
 {
    let scenario = Scenario::board();
    let config = r#"{"$type": "board/config/v1", "plugins": ["notes", "probe"]}"#;
    scenario
        .write(".board/board.json", Item::File(config))
        .write(NOTE_COPY, Item::File(OLD))
        .identified();
    let board = built(&scenario, &PROBES_NOTES);
    board.check_with(None, &Plugins::default()).unwrap();
    assert_eq!(
        std::mem::take(&mut *PROBED.lock().unwrap()),
        [Err(RefusalCode::Board(Code::PluginSchemaDiffers))]
    );
    assert!(scenario.head().is_none(), "the check made no commit");
    assert_eq!(
        std::fs::read_to_string(scenario.workdir().join(NOTE_COPY)).unwrap(),
        OLD
    );
    let target: Target = "probe.findings".parse().unwrap();
    board.call(&target, b"{}", &Plugins::default()).unwrap();
    assert_eq!(std::mem::take(&mut *PROBED.lock().unwrap()), [Ok(())]);
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(ADDS_DUE));
}

/// The hint names the first capability that reads and takes no input,
/// passing over one that needs input and one that may write.
#[test]
fn the_refresh_hint_names_a_capability_that_reads_and_takes_no_input() {
    let capability = |name: &str, read_only: bool, input: Value| {
        json!({
            "name": name,
            "description": "",
            "inputSchema": input,
            "outputSchema": {"type": "object"},
            "annotations": {"readOnlyHint": read_only},
        })
    };
    let manifest = Manifest::built_in(
        json!({
            "$type": "board/plugin-manifest/v1",
            "name": "notes",
            "version": "0.1.0",
            "description": "",
            "capabilities": [
                capability("show", true, json!({"type": "object", "required": ["path"]})),
                capability("add", false, json!({"type": "object"})),
                capability("list", true, json!({"type": "object"})),
            ],
        }),
        board_validate::Schema::compile,
    )
    .unwrap();
    assert_eq!(
        refresh_hint(&manifest),
        "run `board call notes.list` outside `board check` and `board plugin findings` to replace \
         the board's copies of the notes plugin's schemas, then run the check again"
    );
}

#[test]
fn a_record_the_shipped_schema_refuses_blocks_the_refresh_and_is_named() {
    let scenario = enabling(&[
        (NOTE_COPY, OLD),
        (LOG_COPY, r#"{"type": "object", "title": "old"}"#),
        (
            "notes/a.json",
            r#"{"$type": "notes/note/v1", "title": "a"}"#,
        ),
        ("notes/b.json", r#"{"$type": "notes/note/v1", "due": 5}"#),
    ]);
    let failed = call(&scenario, &SHIPS_TWO).unwrap_err();
    let CallFailed::Needed(needed) = &failed else {
        panic!("{failed:?}");
    };
    assert_eq!(
        needed.needed_by,
        ["/notes/b".parse::<LogicalPath>().unwrap()]
    );
    assert_eq!(needed.needed, 1);
    let refusal = failed.refusal();
    assert_eq!(refusal.code, RefusalCode::Board(Code::PluginSchemaDiffers));
    assert_eq!(refusal.fields["needed_by"], json!(["/notes/b"]));
    assert_eq!(refusal.fields["needed"], json!(1));
    assert_eq!(refusal.fields["schema"], json!(NOTE_COPY));
    let hint = refusal.hint.unwrap();
    assert!(
        hint.contains("edit each record in `fields.needed_by`"),
        "{hint}"
    );
    assert!(!hint.contains("migrate"), "{hint}");
    assert_eq!(
        failed.to_string(),
        "the notes plugin ships notes/note/v1 built into Board, and the board's copy at \
         .board/types/notes/note/v1.schema.json was not replaced, because 1 record in the board needs it"
    );
    assert!(
        scenario.head().is_none(),
        "no schema of the plugin is replaced"
    );
    assert_eq!(read(&scenario, NOTE_COPY), shipped(OLD));
}

/// The board's copy of the note schema: `parent` names a note or a log.
const PARENT_EITHER: &str = r#"{"type": "object", "properties": {"parent": {"type": "string", "format": "board-ref", "x-board-type": ["notes/note/v1", "notes/log/v1"]}}}"#;
/// The shipped note schema: `parent` names only a log.
const PARENT_LOG: &str = r#"{"type": "object", "properties": {"parent": {"type": "string", "format": "board-ref", "x-board-type": "notes/log/v1"}}}"#;
/// An older note schema in which `parent` is plain text.
const PARENT_TEXT: &str = r#"{"type": "object", "properties": {"parent": {"type": "string"}}}"#;
static SHIPS_PARENT_LOG: [&dyn Plugin; 1] = [&Notes(&[(NOTE, PARENT_LOG), (LOG, LOG_SCHEMA)])];

/// A board holding the note copy `copy`, the log schema as shipped, the
/// note `/notes/b`, the log `/notes/l`, and the note `/notes/a` whose
/// parent is `parent`.
fn parented(copy: &'static str, parent: &str) -> Scenario {
    let child = format!(r#"{{"$type": "notes/note/v1", "parent": "{parent}"}}"#);
    let scenario = enabling(&[
        (NOTE_COPY, copy),
        (LOG_COPY, LOG_SCHEMA),
        ("notes/b.json", r#"{"$type": "notes/note/v1"}"#),
        ("notes/l.json", r#"{"$type": "notes/log/v1"}"#),
    ]);
    scenario.write("notes/a.json", Item::File(&child));
    scenario
}

#[test]
fn a_record_whose_reference_the_shipped_schema_no_longer_accepts_blocks_the_refresh() {
    let scenario = parented(PARENT_EITHER, "/notes/b");
    let failed = call(&scenario, &SHIPS_PARENT_LOG).unwrap_err();
    let CallFailed::Needed(needed) = &failed else {
        panic!("{failed:?}");
    };
    assert_eq!(
        needed.needed_by,
        ["/notes/a".parse::<LogicalPath>().unwrap()]
    );
    assert!(scenario.head().is_none(), "no schema is replaced");
    assert_eq!(read(&scenario, NOTE_COPY), shipped(PARENT_EITHER));
}

#[test]
fn a_record_whose_reference_the_shipped_schema_still_accepts_does_not_block_the_refresh() {
    let scenario = parented(PARENT_EITHER, "/notes/l");
    call(&scenario, &SHIPS_PARENT_LOG).unwrap();
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(PARENT_LOG));
}

#[test]
fn a_record_whose_text_the_shipped_schema_makes_a_reference_to_the_wrong_type_blocks_the_refresh() {
    let scenario = parented(PARENT_TEXT, "/notes/b");
    let failed = call(&scenario, &SHIPS_PARENT_LOG).unwrap_err();
    assert!(matches!(failed, CallFailed::Needed(_)), "{failed:?}");
    let twin = parented(PARENT_TEXT, "/notes/l");
    call(&twin, &SHIPS_PARENT_LOG).unwrap();
    assert_eq!(unstamped(read(&twin, NOTE_COPY)), shipped(PARENT_LOG));
}

#[test]
fn a_reference_to_a_file_the_boards_types_make_a_log_does_not_block_the_refresh() {
    let scenario = parented(PARENT_TEXT, "/logs/l.md");
    let config = r#"{"$type": "board/config/v1", "plugins": ["notes"],
        "types": [{"paths": ["logs/*.md"], "type": "notes/log/v1"}]}"#;
    scenario.write(".board/board.json", Item::File(config));
    scenario.write("logs/l.md", Item::File("---\ntitle: A log\n---\n"));
    call(&scenario, &SHIPS_PARENT_LOG).unwrap();
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(PARENT_LOG));
}

#[test]
fn a_record_both_schemas_admit_does_not_block_the_refresh() {
    let scenario = enabling(&[
        (NOTE_COPY, OLD),
        (
            "notes/b.json",
            r#"{"$type": "notes/note/v1", "due": "soon"}"#,
        ),
    ]);
    call(&scenario, &SHIPS_DUE).unwrap();
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(ADDS_DUE));
}

#[test]
fn a_record_the_copy_already_refuses_does_not_block_the_refresh() {
    let scenario = enabling(&[
        (NOTE_COPY, OLD),
        (
            "notes/b.json",
            r#"{"$type": "notes/note/v1", "title": 5, "due": 5}"#,
        ),
    ]);
    call(&scenario, &SHIPS_DUE).unwrap();
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(ADDS_DUE));
}

#[test]
fn a_copy_a_newer_board_stamped_is_left_with_a_warning_and_the_plugins_stale_one_is_refreshed() {
    let newer = r#"{"type": "object", "x-board-release": "999.0.0"}"#;
    let scenario = enabling(&[
        (NOTE_COPY, newer),
        (LOG_COPY, r#"{"type": "object", "title": "old"}"#),
    ]);
    let report = call(&scenario, &SHIPS_TWO).unwrap();
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].starts_with("board::plugin::schema_newer"));
    assert_eq!(read(&scenario, NOTE_COPY), shipped(newer));
    assert_eq!(unstamped(read(&scenario, LOG_COPY)), shipped(LOG_SCHEMA));
    let head = scenario.head().unwrap();
    assert_eq!(head.files.keys().collect::<Vec<_>>(), [LOG_COPY]);
}

#[test]
fn two_concurrent_calls_write_one_refresh_commit() {
    let scenario = enabling(&[(NOTE_COPY, OLD)]);
    let root = scenario.workdir().to_path_buf();
    let threads: Vec<_> = (0..2)
        .map(|_| {
            let root = root.clone();
            std::thread::spawn(move || {
                let mut board = Board::open(&root, None).unwrap();
                board.build_in(&SHIPS_DUE);
                let target: Target = "notes.c".parse().unwrap();
                board.call(&target, b"{}", &Plugins::default()).map(|_| ())
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    let refreshes = (scenario.history().into_iter())
        .filter(|(_, subject)| subject == "Refresh the notes plugin's schemas")
        .count();
    assert_eq!(refreshes, 1);
}

/// A batch that writes the note `/notes/a` on line 1 and removes
/// `/notes/gone.md` on line 2, expecting the blob `expect` there.
fn writes_and_removes(expect: &str) -> String {
    let removal = json!({"path": "/notes/gone.md", "expect": expect, "remove": true});
    format!(
        "{}\n{removal}\n",
        json!({"path": "/notes/a", "record": {"$type": "notes/note/v1", "due": "soon"}})
    )
}

#[test]
fn a_batch_whose_removal_is_stale_names_the_removals_line_and_writes_no_schema() {
    let scenario = enabling(&[(NOTE_COPY, OLD), ("notes/gone.md", "gone\n")]);
    let stale = "0123456789012345678901234567890123456789";
    let refused = (built(&scenario, &SHIPS_DUE))
        .put_batch(&mut writes_and_removes(stale).as_bytes())
        .unwrap_err();
    let PutError::Batch { refusals, .. } = &refused else {
        panic!("{refused}");
    };
    let lines: Vec<(usize, Code)> = (refusals.iter())
        .map(|refusal| (refusal.line, refusal.code))
        .collect();
    assert_eq!(lines, [(2, Code::PutStale)]);
    assert!(scenario.head().is_none());
    assert_eq!(read(&scenario, NOTE_COPY), shipped(OLD));
}

#[test]
fn a_batch_of_a_shipped_type_and_a_removal_writes_the_refreshed_schema_in_its_commit() {
    let scenario = enabling(&[(NOTE_COPY, OLD), ("notes/gone.md", "gone\n")]);
    let gone = scenario.blob("gone\n");
    (built(&scenario, &SHIPS_DUE))
        .put_batch(&mut writes_and_removes(&gone.to_string()).as_bytes())
        .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        [NOTE_COPY, "notes/a.json"]
    );
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(ADDS_DUE));
}

#[test]
fn a_put_of_a_shipped_type_refreshes_the_copy_in_the_puts_commit_and_is_checked_strictly_against_the_shipped_schema()
 {
    let scenario = enabling(&[(NOTE_COPY, OLD)]);
    let refused = strictly(&scenario, &SHIPS_DUE)
        .put(
            &"/notes/a".parse().unwrap(),
            Expect::Any,
            br#"{"$type": "notes/note/v1", "due": 5}"#,
        )
        .unwrap_err();
    assert_eq!(refused.code(), Code::RecordInvalid, "{refused}");
    assert!(scenario.head().is_none());
    assert_eq!(read(&scenario, NOTE_COPY), shipped(OLD));

    put(
        &scenario,
        &SHIPS_DUE,
        "/notes/a",
        r#"{"$type": "notes/note/v1", "due": "soon"}"#,
    )
    .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(head.message, "board put /notes/a");
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        [NOTE_COPY, "notes/a.json"]
    );
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(ADDS_DUE));
}

#[test]
fn a_put_of_a_shipped_type_the_board_lacks_writes_the_schema_beside_the_record() {
    let scenario = enabling(&[]);
    put(
        &scenario,
        &SHIPS_DUE,
        "/notes/a",
        r#"{"$type": "notes/note/v1"}"#,
    )
    .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        [NOTE_COPY, "notes/a.json"]
    );
}

#[test]
fn a_put_while_a_record_needs_the_older_copy_goes_on_against_it_and_writes_no_schema() {
    let scenario = enabling(&[
        (NOTE_COPY, OLD),
        ("notes/b.json", r#"{"$type": "notes/note/v1", "due": 5}"#),
    ]);
    put(
        &scenario,
        &SHIPS_DUE,
        "/notes/a",
        r#"{"$type": "notes/note/v1", "due": 6}"#,
    )
    .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(head.files.keys().collect::<Vec<_>>(), ["notes/a.json"]);
    assert_eq!(read(&scenario, NOTE_COPY), shipped(OLD));
}

#[test]
fn a_put_of_a_type_no_enabled_plugin_ships_writes_no_schema() {
    let scenario = enabling(&[
        (NOTE_COPY, OLD),
        (".board/types/lr/thing/v1.schema.json", LOG_SCHEMA),
    ]);
    put(
        &scenario,
        &SHIPS_DUE,
        "/things/a",
        r#"{"$type": "lr/thing/v1"}"#,
    )
    .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(head.files.keys().collect::<Vec<_>>(), ["things/a.json"]);
    assert_eq!(read(&scenario, NOTE_COPY), shipped(OLD));
}

/// A board that mounts at `/vendor` a library enabling notes whose note
/// copy is stale, with the library and the pinned commit.
fn mounting_stale() -> (Scenario, Scenario, board_model::ObjectId) {
    mounting_stale_with(&[])
}

/// [`mounting_stale`], with `more` files in the library's commit.
fn mounting_stale_with(more: &[(&str, &str)]) -> (Scenario, Scenario, board_model::ObjectId) {
    let library = Scenario::new();
    let mut files = vec![
        (
            ".board/board.json",
            r#"{"$type": "board/config/v1", "plugins": ["notes"]}"#,
        ),
        (NOTE_COPY, OLD),
    ];
    files.extend_from_slice(more);
    for &(at, text) in &files {
        library.write(at, Item::File(text));
    }
    let commit = library.commit(&files);
    library.track(commit).identified();
    let scenario = Scenario::board();
    scenario.identified();
    scenario.write(
        "vendor.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    (scenario, library, commit)
}

/// The task schema as the tasks plugin ships it, so a warned put files
/// its task.
const TASK_V3: &str = include_str!("../../../../plugins/tasks/types/tasks/task/v3.schema.json");

#[test]
fn a_batch_through_a_mount_that_warns_reports_what_board_0_2_0_reports_for_its_records_and_each_warnings_task()
 {
    let (scenario, library, _) =
        mounting_stale_with(&[(".board/types/tasks/task/v3.schema.json", TASK_V3)]);
    let batch = format!(
        "{}\n{}\n",
        json!({"path": "/vendor/notes/a", "record": {"$type": NOTE, "due": "soon"}}),
        json!({"path": "/vendor/notes/b", "record": {"$type": NOTE, "due": 5}}),
    );
    let report = (built(&scenario, &SHIPS_DUE))
        .put_batch(&mut batch.as_bytes())
        .unwrap();
    // The `wrote` lines and `--json`'s writes are each one per write in
    // the report, in its order.
    let shown: Vec<String> = (report.writes.iter())
        .map(|written| written.display.to_string())
        .collect();
    let tasks: Vec<String> = (report.writes.iter())
        .flat_map(|written| &written.warnings)
        .filter_map(|warning| warning.task.as_ref().map(ToString::to_string))
        .collect();
    assert_eq!(tasks.len(), 1, "{shown:?}");
    // Board 0.2.0 reports the records of a batch through a mount and not
    // the schemas the mounted board refreshed; the only line added is the
    // task the warning names.
    assert_eq!(
        shown,
        ["/vendor/notes/a", "/vendor/notes/b", tasks[0].as_str()]
    );
    let mounted = library.head().unwrap();
    let written: Value = serde_json::from_slice(&mounted.files[NOTE_COPY]).unwrap();
    assert_eq!(unstamped(written), shipped(ADDS_DUE));
}

#[test]
fn a_put_through_a_mount_refreshes_the_mounted_board_in_its_commit_and_moves_the_pin_once() {
    let (scenario, library, commit) = mounting_stale();
    let record = r#"{"$type": "notes/note/v1", "due": "soon"}"#;
    put(&scenario, &SHIPS_DUE, "/vendor/notes/a", record).unwrap();
    let mounted = library.head().unwrap();
    assert_eq!(mounted.message, "board put /notes/a");
    assert_eq!(mounted.parents, [commit]);
    let written: Value = serde_json::from_slice(&mounted.files[NOTE_COPY]).unwrap();
    assert_eq!(unstamped(written), shipped(ADDS_DUE));
    assert!(mounted.files.contains_key("notes/a.json"));
    let root = scenario.head().unwrap();
    assert_eq!(root.parents, [], "the root commits the pin once");
    let pin: Value = serde_json::from_slice(&root.files["vendor.json"]).unwrap();
    assert_eq!(pin["commit"], json!(mounted.id.to_string()));
}

/// The board's copy of the note schema: `due`, when given, is an integer.
const DUE_NUMBER: &str = r#"{"type": "object", "properties": {"due": {"type": "integer"}}}"#;
/// A stale copy of the log schema, which the plugin ships as [`LOG_SCHEMA`].
const OLD_LOG: &str = r#"{"type": "object", "properties": {}}"#;

/// A batch of a log record and the note `/notes/a` due `due`, after the
/// note schema the board holds when `schema` is true.
fn with_schema_line(schema: bool, due: &str) -> String {
    let line = |value: Value| format!("{value}\n");
    let mut batch = String::new();
    if schema {
        batch += &line(json!({
            "path": "/.board/types/notes/note/v1.schema",
            "record": shipped(DUE_NUMBER),
        }));
    }
    batch += &line(json!({"path": "/logs/a", "record": {"$type": "notes/log/v1"}}));
    batch += &line(json!({
        "path": "/notes/a",
        "record": {"$type": "notes/note/v1", "due": shipped(due)},
    }));
    batch
}

#[test]
fn a_batch_with_a_schema_line_of_a_shipped_type_refreshes_none_of_the_plugins_schemas_and_checks_records_against_the_boards_copies()
 {
    let scenario = enabling(&[(NOTE_COPY, DUE_NUMBER), (LOG_COPY, OLD_LOG)]);
    let refused = strictly(&scenario, &SHIPS_TWO)
        .put_batch(&mut with_schema_line(true, r#""soon""#).as_bytes())
        .unwrap_err();
    let PutError::Batch { refusals, .. } = &refused else {
        panic!("{refused}");
    };
    let lines: Vec<(usize, Code)> = (refusals.iter())
        .map(|refusal| (refusal.line, refusal.code))
        .collect();
    assert_eq!(lines, [(3, Code::RecordInvalid)]);
    assert!(scenario.head().is_none());
    assert_eq!(read(&scenario, NOTE_COPY), shipped(DUE_NUMBER));
    assert_eq!(read(&scenario, LOG_COPY), shipped(OLD_LOG));
}

#[test]
fn a_batch_with_a_schema_line_of_a_shipped_type_writes_records_its_copies_admit_and_no_schema() {
    let scenario = enabling(&[(NOTE_COPY, DUE_NUMBER), (LOG_COPY, OLD_LOG)]);
    (built(&scenario, &SHIPS_TWO))
        .put_batch(&mut with_schema_line(true, "5").as_bytes())
        .unwrap();
    let head = scenario.head().unwrap();
    // The schema line commits the board's uncommitted copy as it is.
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        [NOTE_COPY, "logs/a.json", "notes/a.json"]
    );
    assert_eq!(read(&scenario, NOTE_COPY), shipped(DUE_NUMBER));
    assert_eq!(read(&scenario, LOG_COPY), shipped(OLD_LOG));
}

#[test]
fn a_batch_without_a_schema_line_refreshes_every_stale_schema_of_the_plugin_in_its_commit() {
    let scenario = enabling(&[(NOTE_COPY, DUE_NUMBER), (LOG_COPY, OLD_LOG)]);
    (built(&scenario, &SHIPS_TWO))
        .put_batch(&mut with_schema_line(false, r#""soon""#).as_bytes())
        .unwrap();
    let head = scenario.head().unwrap();
    assert_eq!(
        head.files.keys().collect::<Vec<_>>(),
        [LOG_COPY, NOTE_COPY, "logs/a.json", "notes/a.json"]
    );
    assert_eq!(unstamped(read(&scenario, NOTE_COPY)), shipped(ADDS_DUE));
    assert_eq!(unstamped(read(&scenario, LOG_COPY)), shipped(LOG_SCHEMA));
}

#[test]
fn a_batch_through_a_mount_refreshes_the_mounted_board_in_its_commit_and_reports_only_its_records()
{
    let (scenario, library, commit) = mounting_stale();
    let record = json!({"$type": "notes/note/v1", "due": "soon"});
    let batch = format!(
        "{}\n{}\n",
        json!({"path": "/vendor/notes/a", "record": record}),
        json!({"path": "/vendor/notes/b", "record": record}),
    );
    let report = (built(&scenario, &SHIPS_DUE))
        .put_batch(&mut batch.as_bytes())
        .unwrap();
    let shown: Vec<String> = (report.writes.iter())
        .map(|written| written.display.to_string())
        .collect();
    assert_eq!(shown, ["/vendor/notes/a", "/vendor/notes/b"]);
    let mounted = library.head().unwrap();
    assert_eq!(mounted.parents, [commit]);
    assert_eq!(
        mounted.files.keys().collect::<Vec<_>>(),
        [
            ".board/board.json",
            NOTE_COPY,
            "notes/a.json",
            "notes/b.json"
        ]
    );
    let written: Value = serde_json::from_slice(&mounted.files[NOTE_COPY]).unwrap();
    assert_eq!(unstamped(written), shipped(ADDS_DUE));
    let root = scenario.head().unwrap();
    assert_eq!(root.parents, [], "the root commits the pin once");
    let pin: Value = serde_json::from_slice(&root.files["vendor.json"]).unwrap();
    assert_eq!(pin["commit"], json!(mounted.id.to_string()));
}
