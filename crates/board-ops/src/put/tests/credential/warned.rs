//! A warning shows each span gitleaks finds a credential in as `*`, as a
//! refusal of the same write does: the warning of a put and of a batch
//! line, the entry of the task the write files, and an unused `--var`
//! name. Each row of the shared table of credential shapes is a value
//! HEAD already holds in a field its schema says is an integer, so the
//! scan lets the write through and only the warning could show it.

use board_model::{Refusal, canonical_json, parse_json};
use board_scenario::credentials::{gitlab_trigger, shapes};
use board_scenario::{Item, Scenario};
use board_tree::LOCK_WAIT;
use serde_json::{Value, json};

use super::{CONFIG, board, path, scanned};
use crate::put::{Expect, Vars, Warning};

mod endings;
mod moved;

/// A type whose `n` is an integer, filed under `/notes/`.
const COUNTED: &str =
    r#"{"type": "object", "properties": {"n": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

/// The schema Board files warned writes' tasks with.
const TASK_V3: &str =
    include_str!("../../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

const TASK: &str = "tasks/board-record-invalid-lr-count-v1.md";

/// A board whose HEAD holds `/notes/a` with `value` in its integer field,
/// and that record's bytes.
fn holding(value: &str) -> (Scenario, String) {
    let scenario = board();
    let record = json!({"$type": "lr/count/v1", "n": value}).to_string();
    let held =
        String::from_utf8(canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes())
            .unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", COUNTED),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        ("notes/a.json", &held),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    (scenario, held)
}

/// Every text a warning shows: its message and each string in its fields.
fn texts(warning: &Warning) -> Vec<String> {
    let fields = Refusal::new(warning.code, "", &warning.fields).fields;
    let mut texts = vec![warning.message.clone()];
    strings(&Value::Object(fields), &mut texts);
    texts
}

fn strings(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::String(text) => into.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, into)),
        Value::Object(map) => map.values().for_each(|item| strings(item, into)),
        _ => {}
    }
}

/// Whether `warning` shows `value` only as `*`.
fn masked(value: &str, warning: &Warning) -> bool {
    let texts = texts(warning);
    texts.iter().all(|text| !text.contains(value)) && texts[0].contains('*')
}

#[test]
fn every_warning_and_task_entry_shows_each_credential_shape_as_a_star() {
    for (shape, value) in shapes() {
        let (scenario, held) = holding(&value);
        let board = scanned(&scenario);
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert!(masked(&value, warning), "{shape}: {warning:?}");
        assert!(!refused.to_string().contains(&value), "{shape}: {refused}");
        let task = std::fs::read_to_string(scenario.workdir().join(TASK))
            .unwrap_or_else(|error| panic!("{shape}: the task is filed: {error}"));
        assert!(!task.contains(&value), "{shape}: {task}");
        assert!(task.contains("- `/notes/a`: "), "{shape}: {task}");
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        assert!(
            masked(&value, &report.writes[0].warnings[0]),
            "{shape}: {report:?}"
        );
        let vars: Vars = [(value.clone(), "x".to_owned())].into_iter().collect();
        let report = (board.put_declared_waiting(&vars, br#"{"$type": "lr/count/v1"}"#, LOCK_WAIT))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        assert!(
            masked(&value, &report.writes[0].warnings[0]),
            "{shape}: {report:?}"
        );
    }
}

/// A board whose HEAD holds `/notes/a`, a record of a type named after
/// `token` that has no schema, and the task schema; with that record's
/// task too when `with_task`.
fn typed_after(token: &str, with_task: bool) -> (Scenario, String) {
    let scenario = board();
    let held = format!(r#"{{"$type":"{token}/x/v1","n":1}}"#);
    let held =
        String::from_utf8(canonical_json(&parse_json(held.as_bytes()).unwrap()).into_bytes())
            .unwrap();
    let mut files: Vec<(String, String)> = vec![
        (".board/board.json".to_owned(), CONFIG.to_owned()),
        (
            ".board/types/tasks/task/v3.schema.json".to_owned(),
            TASK_V3.to_owned(),
        ),
        ("notes/a.json".to_owned(), held.clone()),
    ];
    for (at, text) in &files {
        scenario.write(at, Item::File(text));
    }
    if with_task {
        // An unscanned board files the task, which HEAD then holds.
        let report =
            (crate::tests::open(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes()))
                .unwrap();
        let task = report.writes[0].warnings[0].task.clone().unwrap();
        let file = task.trim_start_matches('/').to_owned();
        let text = std::fs::read_to_string(scenario.workdir().join(&file)).unwrap();
        files.push((file, text));
    }
    let borrowed: Vec<(&str, &str)> = (files.iter())
        .map(|(at, text)| (at.as_str(), text.as_str()))
        .collect();
    scenario.commit(&borrowed);
    (scenario, held)
}

#[test]
fn a_warnings_task_path_shows_a_credential_in_the_record_type_as_a_star() {
    let token = gitlab_trigger();
    let (scenario, held) = typed_after(&token, true);
    let report = (scanned(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap();
    let warning = &report.writes[0].warnings[0];
    let task = warning.task.as_ref().map(ToString::to_string).unwrap();
    assert!(!task.contains(&token), "{task}");
    assert!(task.contains('*'), "{task}");
    assert!(
        task.starts_with("/tasks/board-record-unknown-type-"),
        "{task}"
    );
    // The task's own write is reported by the same path.
    let written = &report.writes[1];
    assert_eq!(written.display.to_string(), task);
    assert!(!written.location.path.contains(&token), "{written:?}");
}

#[test]
fn a_put_whose_new_task_path_would_hold_a_credential_from_the_record_type_is_refused_as_board_0_2_0_refuses_it()
 {
    let token = gitlab_trigger();
    let (scenario, held) = typed_after(&token, false);
    let refused =
        (scanned(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
    // Board 0.2.0 refuses this put with board::record::unknown_type, and the
    // same put with --strict gives the same refusal.
    assert_eq!(refused.code(), board_model::Code::RecordUnknownType);
    let mut strict = scanned(&scenario);
    strict.put_strictly();
    let strictly = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
    assert_eq!(refused.to_string(), strictly.to_string());
    assert_eq!(refused.refusal(), strictly.refusal());
    assert_eq!(
        refused.to_string(),
        "the record for /notes/a is refused: no schema for *x/v1 at .board/types/*x/v1.schema.json"
    );
    assert!(
        !scenario.workdir().join("tasks").exists(),
        "nothing is written"
    );
}

#[test]
fn a_batch_line_whose_new_task_path_would_hold_a_credential_from_its_type_is_refused_as_board_0_2_0_refuses_it()
 {
    let token = gitlab_trigger();
    let (scenario, held) = typed_after(&token, false);
    let record: Value = parse_json(held.as_bytes()).unwrap();
    let lines = format!(
        "{}\n{}\n",
        json!({"path": "/notes/b", "record": {"$type": "lr/other/v1"}}),
        json!({"path": "/notes/a", "record": record}),
    );
    let refused = (scanned(&scenario).put_batch(&mut lines.as_bytes())).unwrap_err();
    let shown = format!("{refused} {:?}", refused.fields());
    assert!(!shown.contains(&token), "{shown}");
    let refusals = refused.fields().refusals;
    assert_eq!(refusals.len(), 1, "{shown}");
    assert_eq!(refusals[0].line, 2, "{shown}");
    assert_eq!(
        refusals[0].code,
        board_model::Code::RecordUnknownType,
        "{shown}"
    );
    assert!(
        !scenario.workdir().join("tasks").exists(),
        "nothing is written"
    );
}

/// A type whose every field is an integer.
const INTEGERS: &str = r#"{"type": "object", "properties": {"$type": {"type": "string"}}, "additionalProperties": {"type": "integer"}}"#;

#[test]
fn a_key_a_json_pointer_escapes_is_shown_as_a_star_in_a_warning_its_task_and_a_strict_refusal() {
    let (_, webhook) = (shapes().into_iter())
        .find(|(shape, _)| *shape == "a Slack incoming webhook")
        .unwrap();
    let tail = webhook.rsplit('/').next().unwrap().to_owned();
    let scenario = board();
    let mut record = serde_json::Map::new();
    record.insert("$type".to_owned(), json!("lr/count/v1"));
    record.insert(webhook.clone(), json!("x"));
    let held = String::from_utf8(canonical_json(&Value::Object(record)).into_bytes()).unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", INTEGERS),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let mut strict = scanned(&scenario);
    strict.put_strictly();
    let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
    // The faults a strict refusal lists repeat the caller's own input, which
    // the command line's scan of a failed run's output reads.
    let fields = board_model::Fields {
        faults: Vec::new(),
        ..refused.fields()
    };
    let shown = format!("{refused} {fields:?}");
    assert!(!shown.contains(&tail), "{shown}");
    let report = (scanned(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap();
    let warning = &report.writes[0].warnings[0];
    for text in texts(warning) {
        assert!(!text.contains(&tail), "{text}");
    }
    let task = warning.task.clone().unwrap();
    let stored =
        std::fs::read_to_string(scenario.workdir().join(task.trim_start_matches('/'))).unwrap();
    assert!(!stored.contains(&tail), "{stored}");
    assert!(stored.contains("- `/notes/a`: "), "{stored}");
}

/// A type whose `see` is a reference.
const SEEING: &str =
    r#"{"type": "object", "properties": {"see": {"type": "string", "format": "board-ref"}}}"#;

#[test]
fn a_degraded_write_and_a_softly_named_removal_show_a_credential_head_holds_as_a_star() {
    let token = super::secret();
    let scenario = board();
    let note = format!("notes/{token}.md");
    let held = json!({"$type": "lr/see/v1", "see": format!("/gone/{token}")});
    let held = String::from_utf8(canonical_json(&held).into_bytes()).unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/see/v1.schema.json", SEEING),
        ("notes/a.json", held.as_str()),
        ("notes/b.json", r#"{"$type":"lr/see/v1"}"#),
        (note.as_str(), "See [b](/notes/b)."),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let board = scanned(&scenario);
    // A record whose reference HEAD already holds, and which leads nowhere.
    let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap();
    let (_, detail) = report.writes[0].degraded.clone().unwrap();
    let shown = format!("{detail:?}");
    assert!(!shown.contains(&token) && shown.contains('*'), "{shown}");
    // A file HEAD holds at a path that holds the token links to the record
    // removed.
    let removing = crate::put::Removing::File(Expect::Any);
    let referrers = crate::put::Referrers::Check(None);
    let report = (board.remove_waiting(
        &path("/notes/b"),
        removing,
        crate::put::Unmatched::Refuse,
        referrers,
        None,
        LOCK_WAIT,
    ))
    .unwrap();
    let shown = format!("{:?}", report.referenced_softly);
    assert!(!shown.contains(&token) && shown.contains('*'), "{shown}");
}

/// What a warning adds after its task's path when the task holds edits no
/// commit holds, word for word as the owner approved it.
const NOT_UPDATED: &str = "was not updated because it has uncommitted edits; commit or discard them, then run the put again";

/// A board that commits its puts, scanned by the real gitleaks, whose HEAD
/// holds the task a warned put of an invalid `lr/count/v1` record filed,
/// and that task's text.
fn committed_task() -> (Scenario, String) {
    let scenario = Scenario::new();
    scenario.identified();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": true}"#;
    let files = [
        (".board/board.json", config),
        (".board/types/lr/count/v1.schema.json", COUNTED),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let invalid = r#"{"$type": "lr/count/v1", "n": "x"}"#;
    (scanned(&scenario).put(&path("/notes/a"), Expect::Any, invalid.as_bytes())).unwrap();
    let held = scenario.head().unwrap().files[TASK].clone();
    (scenario, String::from_utf8(held).unwrap())
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test deletes a task as a person would, without Board"
)]
fn deleted(file: &std::path::Path) {
    std::fs::remove_file(file).unwrap();
}

#[test]
fn a_warned_put_leaves_a_task_holding_uncommitted_edits_as_the_person_left_it_and_commits_none_of_them()
 {
    let token = super::secret();
    for case in ["a note", "a deletion", "a credential"] {
        let (scenario, committed) = committed_task();
        let file = scenario.workdir().join(TASK);
        match case {
            "a note" => {
                let noted = format!("{committed}A note not yet committed.\n");
                scenario.write(TASK, Item::File(&noted));
            }
            "a deletion" => deleted(&file),
            _ => {
                let noted = format!("{committed}The probe's token: {token}\n");
                scenario.write(TASK, Item::File(&noted));
            }
        }
        let working = std::fs::read(&file).ok();
        let invalid = r#"{"$type": "lr/count/v1", "n": "y"}"#;
        let report = (scanned(&scenario).put(&path("/notes/b"), Expect::Any, invalid.as_bytes()))
            .unwrap_or_else(|error| panic!("{case}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert_eq!(warning.task, None, "{case}");
        let said = format!("; the task /{TASK} {NOT_UPDATED}");
        assert!(
            warning.message.ends_with(&said),
            "{case}: {}",
            warning.message
        );
        assert!(!warning.message.contains(&token), "{case}");
        assert_eq!(
            std::fs::read(&file).ok(),
            working,
            "{case}: the working tree keeps the person's bytes"
        );
        let head = scenario.head().unwrap().files;
        assert!(head.contains_key("notes/b.json"), "{case}");
        assert_eq!(
            head.get(TASK).map(Vec::as_slice),
            Some(committed.as_bytes()),
            "{case}: the commit holds the task as it was committed"
        );
        assert!(
            !(head.values()).any(|bytes| String::from_utf8_lossy(bytes).contains(&token)),
            "{case}"
        );
    }
}

/// The absolute path of `name` on the PATH these tests run with.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the programs a person runs beside Board, as their shell would"
)]
fn on_path(name: &str) -> String {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|program| program.is_file())
        .unwrap_or_else(|| panic!("the tests need {name} on PATH"));
    found.to_string_lossy().into_owned()
}

/// What git prints for `args` in `scenario`'s working tree.
#[expect(
    clippy::disallowed_methods,
    reason = "the test runs git as a person would, beside Board"
)]
fn git(scenario: &Scenario, args: &[&str]) -> String {
    let output = std::process::Command::new(on_path("git"))
        .arg("-C")
        .arg(scenario.workdir())
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// A gitleaks that runs `save` the first time a scan's input holds the
/// entry a warned put of `/notes/b` adds to its task, then runs the real
/// gitleaks on the same input: a person who saves the task while the
/// put's scan runs. A scan whose input [`MASKING`] or [`WARNING_MASKING`]
/// picks out, given as `fails`, exits 9 first, as a scan that cannot
/// finish does. Its scratch directory holds `saved` once `save` ran.
fn saving_during_the_scan(save: &str, fails: Option<&str>) -> (Scenario, String) {
    let scratch = Scenario::new();
    let at = |name: &str| scratch.workdir().join(name).to_string_lossy().into_owned();
    let (input, saved) = (at("input"), at("saved"));
    let fails = fails.map_or_else(String::new, |fails| {
        format!("if {} ; then exit 9; fi\n", fails.replace("INPUT", &input))
    });
    let text = format!(
        "#!/bin/sh\n\
         case \"$1\" in version) exec '{real}' \"$@\" ;; esac\n\
         /bin/cat > '{input}'\n\
         {fails}\
         if /usr/bin/grep -qF -e '- `/notes/b`:' '{input}' && [ ! -e '{saved}' ]; then\n\
         : > '{saved}'\n\
         {save}\n\
         fi\n\
         exec '{real}' \"$@\" < '{input}'\n",
        real = super::gitleaks(),
    );
    scratch.write("gitleaks", Item::Executable(&text));
    let program = at("gitleaks");
    (scratch, program)
}

#[test]
fn an_edit_saved_to_the_task_while_a_warned_put_scans_stays_as_the_person_left_it_and_the_put_commits_none_of_it()
 {
    for case in ["a note", "a staged note"] {
        let (scenario, committed) = committed_task();
        let scratch = Scenario::new();
        let noted = format!("{committed}A note saved during the scan.\n");
        scratch
            .write("noted", Item::File(&noted))
            .write("committed", Item::File(&committed));
        let at = |name: &str| scratch.workdir().join(name).to_string_lossy().into_owned();
        let file = scenario.workdir().join(TASK);
        let task = file.to_string_lossy().into_owned();
        let save = match case {
            "a note" => format!("/bin/cat '{}' > '{task}'", at("noted")),
            // Staged, then the working file put back as HEAD holds it, so
            // only git's index holds the note.
            _ => format!(
                "/bin/cat '{}' > '{task}' && '{}' -C '{}' add -- '{TASK}' && /bin/cat '{}' > '{task}'",
                at("noted"),
                on_path("git"),
                scenario.workdir().display(),
                at("committed"),
            ),
        };
        let (fake, program) = saving_during_the_scan(&save, None);
        let mut board = crate::Board::open(scenario.workdir(), None).unwrap();
        board.scan_with(super::credentials(
            &scenario,
            program,
            std::time::Duration::from_secs(30),
        ));
        let invalid = r#"{"$type": "lr/count/v1", "n": "y"}"#;
        let report = (board.put(&path("/notes/b"), Expect::Any, invalid.as_bytes()))
            .unwrap_or_else(|error| panic!("{case}: {error}"));
        assert!(
            fake.workdir().join("saved").exists(),
            "{case}: the person saved the task during the put's scan"
        );
        let warning = &report.writes[0].warnings[0];
        assert_eq!(warning.task, None, "{case}");
        let said = format!("; the task /{TASK} {NOT_UPDATED}");
        assert!(
            warning.message.ends_with(&said),
            "{case}: {}",
            warning.message
        );
        assert_eq!(report.writes.len(), 1, "{case}: the put wrote no task");
        let working = std::fs::read_to_string(&file).unwrap();
        let staged = scenario.index()[TASK];
        if case == "a note" {
            assert_eq!(working, noted, "{case}: the working file keeps the note");
        } else {
            assert_eq!(working, committed, "{case}");
            assert_eq!(
                staged,
                scenario.blob(&noted),
                "{case}: the index keeps the note"
            );
        }
        let head = scenario.head().unwrap().files;
        assert!(head.contains_key("notes/b.json"), "{case}");
        assert_eq!(
            head.get(TASK).map(Vec::as_slice),
            Some(committed.as_bytes()),
            "{case}: the commit holds the task as it was committed"
        );
    }
}

/// Picks out every scan but the put's own: one whose input at `INPUT`
/// holds neither a `lr/count/v1` record nor a line starting with a task's
/// file, which only the put's scan of its files and new paths holds.
const MASKING: &str = "! /usr/bin/grep -qE -e 'lr/count/v1\"|^tasks/' 'INPUT'";

/// Picks out the first scan that masks each warning: one whose input at
/// `INPUT` holds the warning's task path as it shows it, a line starting
/// `/tasks/`, but no task's file, a line starting `tasks/`, as the put's
/// own scan does, and no `*`, as a later scan of text already masked,
/// such as a strict refusal's, does. That later scan still finishes, as
/// one may on a busy machine where only some scans run past their
/// deadline.
const WARNING_MASKING: &str = "/usr/bin/grep -q -e '^/tasks/' 'INPUT' && ! /usr/bin/grep -q -e '^tasks/' 'INPUT' && ! /usr/bin/grep -qF -e '*' 'INPUT'";

/// The scan that masks warnings cannot finish, so each task's path shows
/// as `*`; a person saves one of two tasks the put files while its own
/// scan runs. Only that task's warnings name no task.
#[test]
fn a_task_saved_during_a_warned_put_whose_masking_scan_fails_takes_only_its_own_warnings_off_their_task()
 {
    let (scenario, committed) = committed_task();
    let file = scenario.workdir().join(TASK);
    let save = format!(
        "echo 'A note saved during the scan.' >> '{}'",
        file.display()
    );
    let (fake, program) = saving_during_the_scan(&save, Some(MASKING));
    let mut board = crate::Board::open(scenario.workdir(), None).unwrap();
    board.scan_with(super::credentials(
        &scenario,
        program,
        std::time::Duration::from_secs(30),
    ));
    let lines = format!(
        "{}\n{}\n",
        json!({"path": "/notes/b", "record": {"$type": "lr/count/v1", "n": "y"}}),
        json!({"path": "/notes/c", "record": {"$type": "lr/none/v1", "t": "y"}}),
    );
    let report = board.put_batch(&mut lines.as_bytes()).unwrap();
    assert!(
        fake.workdir().join("saved").exists(),
        "the person saved the task during the put's scan"
    );
    let warned = |at: &str| {
        let written = (report.writes.iter()).find(|written| written.display.to_string() == at);
        written
            .unwrap_or_else(|| panic!("{at}: {report:?}"))
            .warnings[0]
            .clone()
    };
    let (saved, other) = (warned("/notes/b"), warned("/notes/c"));
    assert_eq!(saved.task, None, "{}", saved.message);
    assert!(saved.message.ends_with(NOT_UPDATED), "{}", saved.message);
    assert_eq!(other.task.as_deref(), Some("*"), "{}", other.message);
    assert!(!other.message.contains(NOT_UPDATED), "{}", other.message);
    let head = scenario.head().unwrap().files;
    assert!(
        head.contains_key("tasks/board-record-unknown-type-lr-none-v1.md"),
        "the other task is written"
    );
    assert_eq!(
        head.get(TASK).map(Vec::as_slice),
        Some(committed.as_bytes()),
        "the commit holds the saved task as it was committed"
    );
    let working = std::fs::read_to_string(&file).unwrap();
    assert!(working.ends_with("A note saved during the scan.\n"));
}

/// The scan that masks warnings cannot finish, so each task's path shows
/// as `*`; the put's own scan finds a credential in the path of one
/// line's new task. Only that line is refused.
#[test]
fn a_batch_line_whose_task_path_holds_a_credential_when_the_masking_scan_fails_refuses_only_that_line()
 {
    let token = gitlab_trigger();
    let (scenario, held) = typed_after(&token, false);
    let (_fake, program) = saving_during_the_scan(":", Some(WARNING_MASKING));
    let mut board = crate::Board::open(scenario.workdir(), None).unwrap();
    board.scan_with(super::credentials(
        &scenario,
        program,
        std::time::Duration::from_secs(30),
    ));
    let record: Value = parse_json(held.as_bytes()).unwrap();
    let lines = format!(
        "{}\n{}\n",
        json!({"path": "/notes/b", "record": {"$type": "lr/count/v1", "n": "y"}}),
        json!({"path": "/notes/a", "record": record}),
    );
    let refused = board.put_batch(&mut lines.as_bytes()).unwrap_err();
    let shown = format!("{refused} {:?}", refused.fields());
    assert!(!shown.contains(&token), "{shown}");
    let refusals = refused.fields().refusals;
    let lines: Vec<usize> = refusals.iter().map(|refusal| refusal.line).collect();
    assert_eq!(lines, [2], "{shown}");
    assert_eq!(refusals[0].message, "*", "the masking scan failed: {shown}");
}

/// `text` with each line ending `\r\n`, as git writes a text file on a
/// checkout that converts line endings.
fn crlf(text: &str) -> String {
    text.replace('\n', "\r\n")
}

/// A board that commits its puts, set up as `setup` says to convert line
/// endings, holding the committed task a warned put filed, whose working
/// file holds it with CRLF line endings, as a checkout writes it; and the
/// task's committed text. `git status` shows nothing to commit.
fn converting(setup: &str) -> (Scenario, String) {
    let scenario = Scenario::new();
    scenario.identified();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": true}"#;
    let mut files = vec![
        (".board/board.json", config),
        (".board/types/lr/count/v1.schema.json", COUNTED),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
    ];
    match setup {
        "core.autocrlf" => {
            scenario.write(".git/config", Item::Appended("[core]\n\tautocrlf = true\n"));
        }
        _ => files.push((".gitattributes", "*.md text eol=crlf\n")),
    }
    for (at, text) in &files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let invalid = r#"{"$type": "lr/count/v1", "n": "x"}"#;
    (scanned(&scenario).put(&path("/notes/a"), Expect::Any, invalid.as_bytes())).unwrap();
    let held = String::from_utf8(scenario.head().unwrap().files[TASK].clone()).unwrap();
    assert!(!held.contains('\r'), "{setup}: HEAD holds the task with LF");
    scenario.write(TASK, Item::File(&crlf(&held)));
    assert_eq!(
        git(&scenario, &["status", "--porcelain", "--", TASK]),
        "",
        "{setup}: git has nothing to commit"
    );
    (scenario, held)
}

#[test]
fn a_warned_put_extends_a_task_git_shows_clean_on_a_checkout_that_converts_line_endings_and_leaves_one_with_a_real_edit_alone()
 {
    for setup in ["core.autocrlf", "eol=crlf in .gitattributes"] {
        let (scenario, _) = converting(setup);
        let invalid = r#"{"$type": "lr/count/v1", "n": "y"}"#;
        let report = (scanned(&scenario).put(&path("/notes/b"), Expect::Any, invalid.as_bytes()))
            .unwrap_or_else(|error| panic!("{setup}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert_eq!(
            warning.task.as_deref(),
            Some(&*format!("/{TASK}")),
            "{setup}: {}",
            warning.message
        );
        assert!(!warning.message.contains(NOT_UPDATED), "{setup}");
        let extended = String::from_utf8(scenario.head().unwrap().files[TASK].clone()).unwrap();
        assert!(extended.contains("- `/notes/b`: "), "{setup}: {extended}");
        // A later warned put extends it again.
        let report = (scanned(&scenario).put(&path("/notes/c"), Expect::Any, invalid.as_bytes()))
            .unwrap_or_else(|error| panic!("{setup}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert_eq!(
            warning.task.as_deref(),
            Some(&*format!("/{TASK}")),
            "{setup}: {}",
            warning.message
        );

        let (scenario, held) = converting(setup);
        let noted = crlf(&format!("{held}A note not yet committed.\n"));
        scenario.write(TASK, Item::File(&noted));
        let report = (scanned(&scenario).put(&path("/notes/b"), Expect::Any, invalid.as_bytes()))
            .unwrap_or_else(|error| panic!("{setup}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert_eq!(warning.task, None, "{setup}");
        assert!(
            warning
                .message
                .ends_with(&format!("; the task /{TASK} {NOT_UPDATED}")),
            "{setup}: {}",
            warning.message
        );
        assert_eq!(
            std::fs::read_to_string(scenario.workdir().join(TASK)).unwrap(),
            noted,
            "{setup}"
        );
        assert_eq!(
            scenario.head().unwrap().files[TASK],
            held.as_bytes(),
            "{setup}: the commit holds the task as it was committed"
        );
    }
}

#[test]
fn a_key_right_after_an_escaped_control_character_shows_as_a_star_in_each_warning_and_strict_refusal()
 {
    for escape in ["\n", "\t", "\r", "\u{c}", "\u{8}", "\u{1}", "\n\t"] {
        let key = board_scenario::credentials::aws();
        let value = format!("x{escape}{key}");
        let (scenario, held) = holding(&value);
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let fields = board_model::Fields {
            faults: Vec::new(),
            ..refused.fields()
        };
        let shown = format!("{refused} {fields:?}");
        assert!(
            !shown.contains(&key) && shown.contains('*'),
            "{escape:?}: {shown}"
        );
        let board = scanned(&scenario);
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{escape:?}: {error}"));
        assert!(
            masked(&key, &report.writes[0].warnings[0]),
            "{escape:?}: {report:?}"
        );
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{escape:?}: {error}"));
        assert!(
            masked(&key, &report.writes[0].warnings[0]),
            "{escape:?}: {report:?}"
        );
    }
}

/// A type whose `a` has a description holding one double quote, then an
/// integer `b`, filed under `/notes/`.
const QUOTED: &str = r#"{"type": "object", "properties": {"a": {"type": "integer", "description": "a 12\" pipe"}, "b": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

#[test]
fn a_key_after_a_description_with_one_quote_is_withheld_from_the_strict_refusal_and_the_warning() {
    let key = board_scenario::credentials::aws();
    let scenario = board();
    let record = json!({"$type": "lr/count/v1", "a": "s", "b": format!("x\n{key}")}).to_string();
    let held =
        String::from_utf8(canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes())
            .unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", QUOTED),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let mut strict = scanned(&scenario);
    strict.put_strictly();
    let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
    let fields = board_model::Fields {
        faults: Vec::new(),
        ..refused.fields()
    };
    let shown = format!("{refused} {fields:?}");
    assert!(shown.contains(crate::gitleaks::WITHHELD), "{shown}");
    assert!(!shown.contains(&key), "{shown}");
    let report = (scanned(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap();
    let warning = &report.writes[0].warnings[0];
    assert!(!warning.refusal.contains(&key), "{}", warning.refusal);
    for text in texts(warning) {
        assert!(!text.contains(&key), "{text}");
    }
}

/// A type whose integers `a` and `b` are each described with an inch mark,
/// then an integer `n`, filed under `/notes/`.
const INCHES: &str = r#"{"type": "object", "properties": {"a": {"type": "integer", "description": "size as 12\""}, "b": {"type": "integer", "description": "size as 12\""}, "n": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

#[test]
fn a_key_after_values_and_descriptions_with_inch_marks_shows_in_no_strict_refusal_or_warning() {
    for inches in [&["a"][..], &["a", "b"][..]] {
        let key = board_scenario::credentials::aws();
        let mut record = json!({"$type": "lr/count/v1", "n": format!("x\n{key}")});
        for field in inches {
            record[*field] = json!("12\" screen");
        }
        let held = String::from_utf8(canonical_json(&record).into_bytes()).unwrap();
        let scenario = board();
        let files = [
            (".board/board.json", CONFIG),
            (".board/types/lr/count/v1.schema.json", INCHES),
            (".board/types/tasks/task/v3.schema.json", TASK_V3),
            ("notes/a.json", held.as_str()),
        ];
        for (at, text) in files {
            scenario.write(at, Item::File(text));
        }
        scenario.commit(&files);
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let fields = board_model::Fields {
            faults: Vec::new(),
            ..refused.fields()
        };
        let shown = format!("{refused} {fields:?}");
        assert!(!shown.contains(&key), "{inches:?}: {shown}");
        let board = scanned(&scenario);
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{inches:?}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert!(
            !warning.refusal.contains(&key),
            "{inches:?}: {}",
            warning.refusal
        );
        for text in texts(warning) {
            assert!(!text.contains(&key), "{inches:?}: {text}");
        }
        let line = json!({"path": "/notes/a", "record": record}).to_string() + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{inches:?}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert!(
            !warning.refusal.contains(&key),
            "{inches:?}: {}",
            warning.refusal
        );
        for text in texts(warning) {
            assert!(!text.contains(&key), "{inches:?}: {text}");
        }
    }
}
