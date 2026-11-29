//! The credential scan of a put: the prefilter, the refusal, which never
//! holds the credential, and the owner's Touch ID approval of
//! `--allow-credential`. The scan tests run the real gitleaks on scratch
//! boards; the signer is a software key in place of Touch ID.

use std::ffi::OsString;
use std::time::Duration;

use board_model::{Answer, Code, LogicalPath, canonical_json, parse_json};
use board_scenario::signer::Signer;
use board_scenario::{Item, Scenario};
use serde_json::json;

use crate::Board;
use crate::effects::{Asker, EffectError, Signing, answer};
use crate::gitleaks::Gitleaks;
use crate::put::credential::{added, could_hold, line_pointers};
use crate::put::{Credentials, Expect, PutError, PutReport};

const CONFIG: &str = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;

/// A record type that admits any field, so a token can sit in one.
const NOTE_SCHEMA: &str = r#"{"type": "object"}"#;

fn board() -> Scenario {
    let scenario = Scenario::new();
    scenario
        .write(".board/board.json", Item::File(CONFIG))
        .write(
            ".board/types/lr/note/v1.schema.json",
            Item::File(NOTE_SCHEMA),
        );
    scenario
}

/// A GitHub token that gitleaks flags, made for this run, so no secret is
/// ever written in a test file.
fn secret() -> String {
    use std::hash::{BuildHasher, Hasher};
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut token = "ghp_".to_owned();
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    for round in 0..36_u64 {
        hasher.write_u64(round);
        let index = usize::try_from(hasher.finish() % 62).unwrap();
        token.push(char::from(alphabet[index]));
    }
    token
}

fn note(token: &str, title: &str) -> String {
    json!({"$type": "lr/note/v1", "title": title, "token": token}).to_string()
}

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

/// The PATH these tests run with, which holds the real gitleaks.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the gitleaks it runs, as a person's shell would"
)]
fn search_path() -> OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

/// `scenario` opened with a credential scan that finds gitleaks on
/// `found_on`, allowing `allowed`, asked as `asker`.
fn scanning(scenario: &Scenario, found_on: OsString, allowed: &[&str], asker: Asker) -> Board {
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.ask_as(asker);
    let state = scenario.workdir().join("../scan-state");
    board.scan_with(Credentials {
        gitleaks: Gitleaks {
            environment: vec![("PATH".to_owned(), found_on)],
            state,
            deadline: Duration::from_secs(30),
        },
        allowed: allowed.iter().map(|rule| (*rule).to_owned()).collect(),
    });
    board
}

fn scanned(scenario: &Scenario) -> Board {
    scanning(scenario, search_path(), &[], Asker::default())
}

fn put(board: &Board, at: &str, record: &str) -> Result<PutReport, PutError> {
    board.put(&path(at), Expect::Any, record.as_bytes())
}

thread_local! {
    static SIGNER: &'static Signer = Box::leak(Box::new(Signer::new()));
}

fn owner(personal: &Scenario) -> Asker {
    let signer = SIGNER.with(|signer| *signer);
    Asker {
        personal: Some(personal.workdir().to_path_buf()),
        signing: Signing {
            signer: Some(signer.program().into_os_string()),
            allowed: Some(signer.allowed()),
            cache: Some(signer.directory().join("cache")),
            ..Signing::default()
        },
        ..Asker::default()
    }
}

fn personal() -> Scenario {
    let scenario = Scenario::new();
    scenario.write(".board/board.json", Item::File(CONFIG));
    scenario
}

/// Every file under `directory`, read whole, so a test can show none holds
/// the token.
fn every_byte(directory: &std::path::Path) -> Vec<u8> {
    let mut held = Vec::new();
    for entry in walk(directory) {
        held.extend(std::fs::read(entry).unwrap_or_default());
    }
    held
}

fn walk(directory: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|name| name == ".git") {
            continue;
        }
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn holds(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[test]
fn the_prefilter_passes_known_prefixes_mixed_runs_and_passworded_urls_and_skips_ids_and_times() {
    let token = secret();
    for line in [
        format!("  \"token\": \"{token}\","),
        "-----BEGIN OPENSSH PRIVATE KEY-----".to_owned(),
        "aws = AKIAZZZZZZZZZZZZZZZZ".to_owned(),
        "postgres://admin:hunter2@db.internal/app".to_owned(),
        "key: Zx81kPq0LmN3vB7cRt5wYa".to_owned(),
    ] {
        assert!(could_hold(&line), "{line}");
    }
    for line in [
        "the api token is stored in the keychain",
        "  \"blob\": \"0123456789abcdef0123456789abcdef01234567\",",
        "commit 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "  \"asked\": \"20261129T031539323474Z\",",
        "/repos/board/crates/board-ops/src/put/credential.rs",
        "a task-runner and a disk-bound job",
        "https://example.com/path:with@colon",
        "  \"additionalProperties\": false,",
        "  \"id\": \"0123456789abcdefghjkmnpqrs\",",
    ] {
        assert!(!could_hold(line), "{line}");
    }
}

#[test]
fn added_lines_are_those_the_old_file_does_not_hold() {
    let added = added(Some(b"a\nb\n"), "a\nc\nb\n");
    assert_eq!(added, vec![(2, "c")]);
    assert_eq!(added_all("x\ny\n"), vec![(1, "x"), (2, "y")]);
}

fn added_all(text: &str) -> Vec<(u64, &str)> {
    added(None, text)
}

#[test]
fn each_line_of_canonical_json_maps_to_the_pointer_of_its_value() {
    let value = json!({"a": {"b": [1, {}], "c/d": "x"}, "e": [], "f~": null});
    let canonical = canonical_json(&value).into_bytes();
    let text = String::from_utf8(canonical).unwrap();
    let pointers = line_pointers(&value);
    assert_eq!(pointers.len(), text.lines().count(), "{text}");
    let at = |needle: &str| {
        let line = text.lines().position(|line| line.contains(needle)).unwrap();
        pointers[line].clone()
    };
    assert_eq!(at("\"x\""), "/a/c~1d");
    assert_eq!(at("1,"), "/a/b/0");
    assert_eq!(at("\"e\""), "/e");
    assert_eq!(at("null"), "/f~0");
}

#[test]
fn a_record_holding_a_token_is_refused_naming_its_rule_line_and_pointer_and_never_the_token() {
    let (scenario, token) = (board(), secret());
    let error = put(&scanned(&scenario), "/notes/a", &note(&token, "a")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    let refusal = error.refusal();
    let fields = serde_json::Value::Object(refusal.fields.clone());
    let shown = format!(
        "{error} {} {fields}",
        refusal.hint.clone().unwrap_or_default()
    );
    assert!(!shown.contains(&token), "{shown}");
    assert!(
        shown.contains("github-pat") && shown.contains("`/token`"),
        "{shown}"
    );
    assert_eq!(fields["pointer"], "/token");
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn a_markdown_file_holding_a_token_is_refused_and_an_unscanned_board_writes_it() {
    let (scenario, token) = (board(), secret());
    let text = format!("# Setup\n\nexport GH={token}\n");
    let refused =
        scanned(&scenario).put_file(&path("/notes/setup.md"), Expect::Any, text.as_bytes());
    let error = refused.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential);
    assert!(error.to_string().contains("line 3"), "{error}");
    assert!(!error.to_string().contains(&token));
    assert!(!scenario.workdir().join("notes/setup.md").exists());
    let plain = Board::open(scenario.workdir(), None).unwrap();
    plain
        .put_file(&path("/notes/setup.md"), Expect::Any, text.as_bytes())
        .unwrap();
}

#[test]
fn an_edit_to_a_record_that_already_held_the_token_is_written() {
    let (scenario, token) = (board(), secret());
    let held = canonical_json(&parse_json(note(&token, "a").as_bytes()).unwrap()).into_bytes();
    let held = String::from_utf8(held).unwrap();
    scenario.write("notes/a.json", Item::File(&held));
    let report = put(&scanned(&scenario), "/notes/a", &note(&token, "b")).unwrap();
    assert!(report.allowed.is_empty() && !report.unscanned);
}

#[test]
fn a_put_whose_added_lines_pass_no_prefilter_starts_no_gitleaks_and_one_with_gitleaks_missing_warns()
 {
    let scenario = board();
    // A directory that holds no gitleaks, for PATH.
    let empty = tempfile::tempdir().unwrap();
    let empty = empty.path().to_path_buf();
    let missing = scanning(&scenario, empty.into_os_string(), &[], Asker::default());
    let plain = put(&missing, "/notes/a", &note("none", "a")).unwrap();
    assert!(
        !plain.unscanned,
        "the prefilter passed no line, so no scan was needed"
    );
    let report = put(&missing, "/notes/b", &note(&secret(), "b")).unwrap();
    assert!(report.unscanned);
    assert!(scenario.workdir().join("notes/b.json").exists());
}

#[test]
fn allow_credential_files_a_pending_effect_without_the_token_and_writes_only_after_the_owner_approves()
 {
    let (scenario, mine, token) = (board(), personal(), secret());
    let record = note(&token, "a");
    let board = scanning(&scenario, search_path(), &["github-pat"], owner(&mine));
    let asked = put(&board, "/notes/a", &record).unwrap_err();
    assert_eq!(asked.code(), Code::SettingsAsked);
    let id = asked.fields().effect.unwrap();
    assert!(!scenario.workdir().join("notes/a.json").exists());
    assert!(
        mine.workdir()
            .join(format!("effects/pending/{id}.json"))
            .exists()
    );
    assert!(!holds(&every_byte(mine.workdir()), &token));
    assert!(!asked.refusal().hint.unwrap_or_default().contains(&token));
    answer(&owner(&mine), &id, Answer::Approve, None, None).unwrap();
    assert!(!holds(&every_byte(mine.workdir()), &token));
    let report = put(&board, "/notes/a", &record).unwrap();
    assert!(scenario.workdir().join("notes/a.json").exists());
    let allowed = &report.allowed[0];
    assert_eq!(
        (allowed.rule.as_str(), allowed.file.as_str()),
        ("github-pat", "notes/a.json")
    );
    // Other bytes are another request, which waits for its own answer.
    let other = put(&board, "/notes/a", &note(&secret(), "a")).unwrap_err();
    assert_eq!(other.code(), Code::SettingsAsked);
    assert_ne!(other.fields().effect.unwrap(), id);
}

#[test]
fn a_refused_answer_a_rule_not_allowed_and_a_plugin_write_nothing() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let record = note(&token, "a");
    let board = scanning(&scenario, search_path(), &["github-pat"], owner(&mine));
    let id = put(&board, "/notes/a", &record)
        .unwrap_err()
        .fields()
        .effect
        .unwrap();
    answer(&owner(&mine), &id, Answer::Refuse, None, None).unwrap();
    let refused = put(&board, "/notes/a", &record).unwrap_err();
    assert_eq!(refused.code(), Code::SettingsRefused);
    let hint = refused.refusal().hint.unwrap_or_default();
    assert!(hint.contains(&format!("/effects/seen/{id}")), "{hint}");
    let other_rule = scanning(
        &scenario,
        search_path(),
        &["aws-access-token"],
        owner(&mine),
    );
    assert_eq!(
        put(&other_rule, "/notes/a", &record).unwrap_err().code(),
        Code::PutCredential
    );
    let plugin = Asker {
        plugin: Some("notes".parse().unwrap()),
        ..owner(&mine)
    };
    let from_plugin = scanning(&scenario, search_path(), &["github-pat"], plugin);
    match put(&from_plugin, "/notes/a", &record).unwrap_err() {
        PutError::Effect(effect) => assert!(matches!(*effect, EffectError::FromPlugin { .. })),
        other => panic!("not refused as a plugin's: {other}"),
    }
    assert!(!scenario.workdir().join("notes/a.json").exists());
}
