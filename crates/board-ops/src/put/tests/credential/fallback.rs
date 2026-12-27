//! When gitleaks cannot finish a redaction scan, because it runs past its
//! deadline, is missing, or has no scratch folder to scan in, no caller of
//! the masker shows a credential: a put refusal raised before the write
//! is refused as unscanned, a dropped field's pointer shows each text as
//! `*`, and a run's output is left as it is for the caller, which prints
//! none of it. Each test runs every shape of
//! `board_scenario::credentials::shapes()`. Its twin runs the real
//! gitleaks, keeps the refusal's own code, and shows a plain value
//! exactly as main shows it, byte for byte; each twin also passes on
//! main's code.

use std::time::Duration;

use board_model::Code;
use board_scenario::{Item, Scenario, credentials::shapes};
use serde_json::json;

use super::{CONFIG, credentials, gitleaks, put, shown};
use crate::Board;
use crate::put::{Credentials, PutError, Schemas};
use crate::tests::open;

/// A closed type with an enum, so its refusal quotes the value it refuses,
/// and drops every other field from a board that drops unnamed fields.
const PROBE_SCHEMA: &str = r#"{
    "type": "object",
    "additionalProperties": false,
    "properties": {
        "$type": {"const": "lr/probe/v1"},
        "kind": {"enum": ["a", "b"]}
    }
}"#;

fn probing() -> Scenario {
    let scenario = Scenario::new();
    scenario
        .write(".board/board.json", Item::File(CONFIG))
        .write(
            ".board/types/lr/probe/v1.schema.json",
            Item::File(PROBE_SCHEMA),
        );
    scenario
}

/// Every shape, one after another on one line.
fn every_shape() -> String {
    (shapes().into_iter())
        .map(|(_, value)| value)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The shape `shown` holds, if any, by name.
fn held(shown: &str, values: &[(&'static str, String)]) -> Option<&'static str> {
    (values.iter())
        .find(|(_, value)| shown.contains(value.as_str()))
        .map(|(name, _)| *name)
}

/// A gitleaks that answers `version` and then sleeps past every deadline
/// these tests give it.
const SLOW: &str = concat!(
    "#!/bin/sh\n",
    "case \"$1\" in version) echo 8.30.1; exit 0 ;; esac\n",
    "sleep 5\n",
);

/// The scans that cannot finish, by name, and the folder that holds their
/// programs: a gitleaks that sleeps past a 1 s deadline, a program that is
/// not there, and a real gitleaks whose scratch folder cannot be made,
/// because a file holds its place.
fn failing(scenario: &Scenario) -> (Scenario, Vec<(&'static str, Credentials)>) {
    let fake = Scenario::new();
    fake.write("gitleaks", Item::Executable(SLOW)).write(
        "blocked",
        Item::File("a file where the scratch folder goes"),
    );
    let program = fake.workdir().join("gitleaks");
    let blocked = fake.workdir().join("blocked");
    let missing = fake.workdir().join("absent/gitleaks");
    let failures = vec![
        (
            "slow",
            credentials(
                scenario,
                program.to_string_lossy().into_owned(),
                Duration::from_secs(1),
            ),
        ),
        (
            "missing",
            credentials(
                scenario,
                missing.to_string_lossy().into_owned(),
                Duration::from_secs(30),
            ),
        ),
        (
            "unwritable",
            Credentials {
                gitleaks: crate::gitleaks::Gitleaks::new(
                    gitleaks(),
                    Vec::new(),
                    blocked.join("state"),
                    Duration::from_secs(30),
                ),
            },
        ),
    ];
    (fake, failures)
}

fn scanning(scenario: &Scenario, credentials: Credentials) -> Board {
    let mut board = open(scenario);
    board.scan_with(credentials);
    board
}

fn probe(kind: &str) -> String {
    json!({"$type": "lr/probe/v1", "kind": kind}).to_string()
}

/// A board in `scenario` that scans nothing and whose puts are strict, so
/// a record its schema fails is refused rather than written with a
/// warning.
fn strict(scenario: &Scenario) -> Board {
    let mut board = open(scenario);
    board.put_strictly();
    board
}

/// A schema refusal that quotes every shape, from a board that scans
/// nothing, for `echoless` to show.
fn quoting_every_shape(scenario: &Scenario) -> PutError {
    let error = put(&strict(scenario), "/notes/p", &probe(&every_shape())).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid, "{error}");
    error
}

#[test]
fn a_refusal_that_quotes_every_shape_is_refused_as_unscanned_when_the_scan_fails() {
    let (scenario, values) = (probing(), shapes());
    let (_fake, failures) = failing(&scenario);
    for (failure, credentials) in failures {
        let error = scanning(&scenario, credentials).echoless(quoting_every_shape(&scenario));
        let shown = shown(&error);
        let PutError::Unscanned { why } = &error else {
            panic!("{failure}: {shown}");
        };
        let reason = match failure {
            "slow" => "ran past its deadline",
            "missing" => "no gitleaks is installed",
            _ => "could not make a scratch folder",
        };
        assert!(why.contains(reason), "{failure}: {why}");
        assert_eq!(held(&shown, &values), None, "{failure}: {shown}");
        assert_eq!(held(&format!("{error:?}"), &values), None, "{failure}");
    }
}

/// What `echoless` shows for the probe refused for its `kind` of
/// `plain7value`: main's refusal, with the fault said as a fix.
const PLAIN_REFUSAL: &str = "the record for /notes/p fails its schema at \"/kind\": \"plain7value\" is not allowed; use one of \"a\", \"b\"; smallest input: {\"$type\":\"lr/probe/v1\"} change the value at `/kind` so the record satisfies its schema in `.board/types/` {\"path\":\"/notes/p\",\"pointer\":\"/kind\"}";

#[test]
fn with_the_real_gitleaks_a_refusal_keeps_its_code_and_shows_a_plain_value_as_main_does() {
    let scenario = probing();
    let board = scanning(
        &scenario,
        credentials(&scenario, gitleaks(), Duration::from_secs(30)),
    );
    let error = board.echoless(quoting_every_shape(&scenario));
    assert_eq!(error.code(), Code::RecordInvalid, "{error}");
    let plain =
        board.echoless(put(&strict(&scenario), "/notes/p", &probe("plain7value")).unwrap_err());
    assert_eq!(plain.code(), Code::RecordInvalid, "{plain}");
    assert_eq!(shown(&plain), PLAIN_REFUSAL);
    assert!(!scenario.workdir().join("notes").exists());
}

/// A batch whose every line names a path that does not parse, with a
/// shape in it, so the batch is refused as it is read, before any scan.
fn unparsed_batch(values: &[(&'static str, String)]) -> String {
    let mut batch = String::new();
    for (_, value) in values {
        let line = json!({"path": format!("/notes//{value}"), "record": {"$type": "lr/probe/v1"}});
        batch.push_str(&line.to_string());
        batch.push('\n');
    }
    batch
}

#[test]
fn a_batch_whose_lines_quote_every_shape_is_refused_as_unscanned_when_the_scan_fails() {
    let (scenario, values) = (probing(), shapes());
    let batch = unparsed_batch(&values);
    let (_fake, failures) = failing(&scenario);
    for (failure, credentials) in failures {
        let board = scanning(&scenario, credentials);
        let error = board.put_batch(&mut batch.as_bytes()).unwrap_err();
        let shown = shown(&error);
        assert_eq!(error.code(), Code::PutUnscanned, "{failure}: {shown}");
        assert_eq!(held(&shown, &values), None, "{failure}: {shown}");
        assert_eq!(held(&format!("{error:?}"), &values), None, "{failure}");
    }
}

/// What a batch refused for the path `/notes//plain7value` shows: main's
/// refusal, byte for byte.
const PLAIN_BATCH_REFUSAL: &str = "the batch is refused fix each line listed, then send the whole batch again; nothing was written {\"refusals\":[{\"code\":\"board::put::invalid\",\"line\":1,\"message\":\"the line is not {path, expect, record}, {path, expect, text}, {path, expect, remove} or {new, record}: \\\"/notes//plain7value\\\" is not a logical path\"}]}";

#[test]
fn with_the_real_gitleaks_a_batch_refusal_keeps_its_code_and_shows_a_plain_path_as_main_does() {
    let (scenario, values) = (probing(), shapes());
    let board = scanning(
        &scenario,
        credentials(&scenario, gitleaks(), Duration::from_secs(30)),
    );
    let error = board
        .put_batch(&mut unparsed_batch(&values).as_bytes())
        .unwrap_err();
    assert_eq!(error.code(), Code::PutInvalid, "{error}");
    let plain = unparsed_batch(&[("plain", "plain7value".to_owned())]);
    let error = board.put_batch(&mut plain.as_bytes()).unwrap_err();
    assert_eq!(error.code(), Code::PutInvalid, "{error}");
    assert_eq!(shown(&error), PLAIN_BATCH_REFUSAL);
}

/// The pointer of each field `board` drops from a probe whose keys are
/// every shape and `extra`.
fn dropped_pointers(board: &Board, values: &[(&'static str, String)]) -> Vec<String> {
    let mut record = json!({"$type": "lr/probe/v1", "extra": 1});
    for (_, value) in values {
        record[value.as_str()] = json!(1);
    }
    let bytes = record.to_string().into_bytes();
    let mut applied = board.dropped(&mut Schemas::default(), &bytes);
    let mut pointers = Vec::new();
    applied.pointers(&mut |pointer| pointers.push(pointer.clone()));
    pointers.sort();
    pointers
}

#[test]
fn a_dropped_field_named_by_any_shape_shows_as_a_star_when_the_scan_fails() {
    let (scenario, values) = (probing(), shapes());
    let (_fake, failures) = failing(&scenario);
    for (failure, credentials) in failures {
        let mut board = scanning(&scenario, credentials);
        board.drop_unnamed_fields();
        let pointers = dropped_pointers(&board, &values);
        assert_eq!(pointers.len(), values.len() + 1, "{failure}: {pointers:?}");
        assert!(
            pointers.iter().all(|pointer| pointer == "*"),
            "{failure}: {pointers:?}"
        );
    }
}

#[test]
fn with_the_real_gitleaks_a_dropped_field_with_a_plain_name_shows_its_pointer_as_main_does() {
    let scenario = probing();
    let mut board = scanning(
        &scenario,
        credentials(&scenario, gitleaks(), Duration::from_secs(30)),
    );
    board.drop_unnamed_fields();
    let pointers = dropped_pointers(&board, &[("plain", "plain7name".to_owned())]);
    assert_eq!(pointers, ["/extra", "/plain7name"]);
}

/// What a run printed that quotes every shape: text on stderr, and a JSON
/// document on stdout with each shape as a value and as a key.
fn printed(values: &[(&'static str, String)]) -> (Vec<u8>, Vec<u8>) {
    let mut document = serde_json::Map::new();
    for (at, (_, value)) in values.iter().enumerate() {
        document.insert(format!("value{at}"), json!(value));
        document.insert(value.clone(), json!(at));
    }
    let stdout = serde_json::to_vec_pretty(&document).unwrap();
    let stderr = format!("error: the value {} is refused\n", every_shape()).into_bytes();
    (stdout, stderr)
}

#[test]
fn a_runs_output_that_quotes_every_shape_is_left_as_it_is_when_the_scan_fails() {
    let (scenario, values) = (probing(), shapes());
    let (_fake, failures) = failing(&scenario);
    for (failure, credentials) in failures {
        let (mut stdout, mut stderr) = printed(&values);
        let before = (stdout.clone(), stderr.clone());
        let scanned =
            crate::try_shown_output(&credentials.gitleaks, &mut [&mut stdout, &mut stderr]);
        assert!(scanned.is_err(), "{failure}");
        assert_eq!((stdout, stderr), before, "{failure}");
    }
}

#[test]
fn with_the_real_gitleaks_a_runs_plain_output_is_kept_byte_for_byte_as_main_keeps_it() {
    let scenario = probing();
    let plain = credentials(&scenario, gitleaks(), Duration::from_secs(30));
    let (mut stdout, mut stderr) = (
        b"{\n  \"value\": \"plain7value\"\n}\n".to_vec(),
        b"error: the value plain7value is refused\n".to_vec(),
    );
    let before = (stdout.clone(), stderr.clone());
    crate::try_shown_output(&plain.gitleaks, &mut [&mut stdout, &mut stderr]).unwrap();
    assert_eq!((stdout, stderr), before);
}

/// When gitleaks is missing, each text shows as `*` whole, but an empty
/// text stays empty and a text already `*` is left as it is, and the
/// masker says whether it changed any.
#[test]
fn a_missing_gitleaks_stars_each_text_but_an_empty_one_or_a_star_and_says_whether_any_changed() {
    let scenario = probing();
    let fake = Scenario::new();
    let missing = fake.workdir().join("absent/gitleaks");
    let mut board = open(&scenario);
    board.scan_with(credentials(
        &scenario,
        missing.to_string_lossy().into_owned(),
        Duration::from_secs(30),
    ));
    let mut texts = [String::new(), "*".to_owned(), "plain".to_owned()];
    assert!(board.redacting(&mut |each| texts.iter_mut().for_each(&mut *each)));
    assert_eq!(texts, ["", "*", "*"]);
    let mut texts = [String::new(), "*".to_owned()];
    assert!(!board.redacting(&mut |each| texts.iter_mut().for_each(&mut *each)));
    assert_eq!(texts, ["", "*"]);
}
