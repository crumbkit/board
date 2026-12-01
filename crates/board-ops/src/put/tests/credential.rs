//! The credential scan of a put: the prefilter, the refusal, which never
//! holds the credential, and the owner's Touch ID approval of
//! `--allow-credential`. The scan tests run the real gitleaks on scratch
//! boards; the signer is a software key in place of Touch ID.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use board_model::{Answer, Code, Effect, LogicalPath, Seen, canonical_json, parse_json};
use board_scenario::signer::Signer;
use board_scenario::{Item, Scenario};
use serde_json::json;

use crate::Board;
use crate::effects::{Asker, EffectError, Shown, Signing, answer};
use crate::gitleaks::Gitleaks;
use crate::put::credential::{could_hold, held_span, line_pointers};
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
pub(crate) fn secret() -> String {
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

/// The absolute path of the real gitleaks on the PATH these tests run
/// with. Put itself never searches `PATH`; a test names the program.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the gitleaks it runs, as a person's shell would"
)]
pub(crate) fn gitleaks() -> String {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join("gitleaks"))
        .find(|program| program.is_file())
        .expect("the tests need gitleaks on PATH");
    found.to_string_lossy().into_owned()
}

/// `scenario` opened with a credential scan that runs `program`, allowing
/// `allowed`, asked as `asker`.
fn scanning(scenario: &Scenario, program: String, allowed: &[&str], asker: Asker) -> Board {
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.ask_as(asker);
    board.scan_with(credentials(
        scenario,
        program,
        allowed,
        Duration::from_secs(30),
    ));
    board
}

/// A scan that runs `program` with an empty environment, allowing
/// `allowed`, with scratch directories beside `scenario`, that gives up
/// after `deadline`.
pub(crate) fn credentials(
    scenario: &Scenario,
    program: String,
    allowed: &[&str],
    deadline: Duration,
) -> Credentials {
    let state = scenario.workdir().join("../scan-state");
    let allowed = allowed.iter().map(|rule| (*rule).to_owned()).collect();
    Credentials::new(Gitleaks::new(program, Vec::new(), state, deadline), allowed)
}

fn scanned(scenario: &Scenario) -> Board {
    scanning(scenario, gitleaks(), &[], Asker::default())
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
        // Built from pieces, so no file holds a value gitleaks flags.
        ["key: Zx81kPq0", "LmN3vB7cRt5wYa"].concat(),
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
fn a_span_is_held_only_when_the_old_lines_hold_it_consecutive_and_in_order() {
    let old = ["a", "b", "c", "d"];
    assert!(held_span(&old, &["b", "c"]));
    assert!(held_span(&old, &["d"]));
    assert!(!held_span(&old, &["c", "b"]));
    assert!(!held_span(&old, &["a", "c"]));
    assert!(!held_span(&old, &["d", "e"]));
    assert!(!held_span::<&str>(&[], &["a"]));
}

#[test]
fn redaction_cuts_each_span_gitleaks_flags_on_any_line_and_leaves_the_rest() {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    let token = secret();
    let points: Vec<String> = token
        .chars()
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect();
    let mut texts = vec![
        format!("{token} first"),
        format!("plain\nthen \u{e9}\u{e9} {token} end"),
        String::new(),
        format!("a path /notes/{token}.md"),
        format!("v: {} z", points.join(" ")),
        "fieldName2026RenamedV2Key and build2026v11x29candidate7".to_owned(),
        private_key(),
    ];
    assert!(scan.redact(&mut texts).unwrap());
    // Every text comes after gitleaks's lead line, so a span runs one
    // byte past the match on every line, as on the second text's.
    assert_eq!(texts[0], "*first");
    assert_eq!(texts[1], "plain\nthen \u{e9}\u{e9} *end");
    assert_eq!(texts[2], "");
    assert!(texts[3].starts_with("a path /notes"), "{}", texts[3]);
    assert!(texts[3].ends_with("md"), "{}", texts[3]);
    assert!(texts[4].starts_with("v:"), "{}", texts[4]);
    assert_eq!(
        texts[5],
        "fieldName2026RenamedV2Key and build2026v11x29candidate7"
    );
    assert!(!texts[6].contains("PRIVATE KEY"), "{}", texts[6]);
    let joined = texts.join("\n");
    assert!(!joined.contains(&token[4..]), "{joined}");
    assert!(!flagged(&joined), "{joined}");
    let mut plain = vec!["nothing here".to_owned()];
    assert!(!scan.redact(&mut plain).unwrap());
    assert_eq!(plain, ["nothing here"]);
}

#[test]
fn each_line_of_canonical_json_maps_to_the_pointer_of_its_value() {
    let value = json!({"a": {"b": [1, {}], "c/d": "x"}, "e": [], "f~": null});
    let canonical = canonical_json(&value).into_bytes();
    let text = String::from_utf8(canonical).unwrap();
    let pointers = line_pointers(&value, &|_| false);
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
    // The key on a line the finding spans shows as `*`, whatever it is,
    // since gitleaks's match may take in the key.
    assert!(
        shown.contains("github-pat") && shown.contains("line 4 at `/*`"),
        "{shown}"
    );
    assert_eq!(fields["pointer"], "/*");
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn a_markdown_file_holding_a_token_is_refused_and_a_board_with_no_scan_writes_it() {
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
fn an_edit_to_a_record_that_head_already_holds_the_token_in_is_written_and_one_only_on_disk_is_refused()
 {
    let (scenario, token) = (board(), secret());
    let held = canonical_json(&parse_json(note(&token, "a").as_bytes()).unwrap()).into_bytes();
    let held = String::from_utf8(held).unwrap();
    scenario.write("notes/a.json", Item::File(&held));
    // The token is on disk but not in HEAD, as another tool would leave it.
    let error = put(&scanned(&scenario), "/notes/a", &note(&token, "b")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    scenario.commit(&[
        (".board/board.json", CONFIG),
        (".board/types/lr/note/v1.schema.json", NOTE_SCHEMA),
        ("notes/a.json", &held),
    ]);
    let report = put(&scanned(&scenario), "/notes/a", &note(&token, "b")).unwrap();
    assert_eq!(report.allowed, Vec::new());
}

#[test]
fn every_put_with_gitleaks_missing_is_refused_and_a_plain_one_with_gitleaks_is_written() {
    let scenario = board();
    let absent = tempfile::tempdir().unwrap();
    let program = absent
        .path()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    let missing = scanning(&scenario, program, &[], Asker::default());
    for (at, record) in [
        ("/notes/a", note("none", "a")),
        ("/notes/b", note(&secret(), "b")),
    ] {
        let error = put(&missing, at, &record).unwrap_err();
        assert_eq!(error.code(), Code::PutUnscanned, "{error}");
        assert!(
            error.to_string().contains("no gitleaks is installed at"),
            "{error}"
        );
    }
    assert!(!scenario.workdir().join("notes").exists());
    put(&scanned(&scenario), "/notes/a", &note("none", "a")).unwrap();
}

#[test]
fn a_fake_gitleaks_earlier_on_path_is_never_run_and_a_marked_line_is_still_refused() {
    let (scenario, token) = (board(), secret());
    // A program at a scratch path that calls itself gitleaks 8.30.1 and
    // finds nothing, as one an agent put earlier on `PATH` would.
    let fake = Scenario::new();
    fake.write(
        "gitleaks",
        Item::Executable("#!/bin/sh\ncase \"$1\" in version) echo 8.30.1 ;; esac\nexit 0\n"),
    );
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    let path_first = vec![("PATH".to_owned(), fake.workdir().as_os_str().to_owned())];
    let state = scenario.workdir().join("../scan-state");
    let trusted = Gitleaks::new(gitleaks(), path_first, state, Duration::from_secs(30));
    board.scan_with(Credentials::new(trusted, Vec::new()));
    let error = put(&board, "/notes/a", &note(&token, "a")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    let marked = format!("export GH={token} # gitleaks:allow\n");
    let refused = board.put_file(&path("/notes/marked.md"), Expect::Any, marked.as_bytes());
    assert_eq!(refused.unwrap_err().code(), Code::PutCredential);
    // The fake alone, named as the program, reports nothing, not even the
    // check token every input ends with, so its put refuses as unscanned
    // and the credential refusals above came from the real gitleaks.
    let program = fake
        .workdir()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    let faked = scanning(&scenario, program, &[], Asker::default());
    let error = put(&faked, "/notes/faked", &note(&token, "a")).unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(!scenario.workdir().join("notes/faked.json").exists());
}

#[test]
fn allow_credential_files_a_pending_effect_without_the_token_and_writes_only_after_the_owner_approves()
 {
    let (scenario, mine, token) = (board(), personal(), secret());
    let record = note(&token, "a");
    let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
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
    let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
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
    let other_rule = scanning(&scenario, gitleaks(), &["aws-access-token"], owner(&mine));
    assert_eq!(
        put(&other_rule, "/notes/a", &record).unwrap_err().code(),
        Code::PutCredential
    );
    let plugin = Asker {
        plugin: Some("notes".parse().unwrap()),
        ..owner(&mine)
    };
    let from_plugin = scanning(&scenario, gitleaks(), &["github-pat"], plugin);
    match put(&from_plugin, "/notes/a", &record).unwrap_err() {
        PutError::Effect(effect) => assert!(matches!(*effect, EffectError::FromPlugin { .. })),
        other => panic!("not refused as a plugin's: {other}"),
    }
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

/// A throwaway private key, the test signer's, made for this run.
fn private_key() -> String {
    let signer = Signer::new();
    std::fs::read_to_string(signer.directory().join("key")).unwrap()
}

/// What a refusal shows: its message, its hint and its fields.
fn shown(error: &PutError) -> String {
    let refusal = error.refusal();
    let fields = serde_json::Value::Object(refusal.fields.clone());
    format!("{error} {} {fields}", refusal.hint.unwrap_or_default())
}

/// Whether the real gitleaks finds a credential in `text`, so a test can
/// show that what Board prints holds nothing gitleaks would flag.
fn flagged(text: &str) -> bool {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    !scan
        .stdin(format!("{text}\n").as_bytes())
        .unwrap()
        .is_empty()
}

fn pending(mine: &Scenario, id: &str) -> Effect {
    let file = mine.workdir().join(format!("effects/pending/{id}.json"));
    Effect::from_value(&parse_json(&std::fs::read(file).unwrap()).unwrap()).unwrap()
}

fn asked(put: Result<PutReport, PutError>) -> String {
    let error = put.unwrap_err();
    assert_eq!(error.code(), Code::SettingsAsked, "{error}");
    error.fields().effect.unwrap()
}

#[test]
fn a_private_key_whose_begin_and_end_lines_head_already_holds_is_refused() {
    let (scenario, key) = (board(), private_key());
    let lines: Vec<&str> = key.lines().collect();
    let frame = format!("# Key\n\n{}\n{}\n", lines[0], lines[lines.len() - 1]);
    scenario.commit(&[
        (".board/board.json", CONFIG),
        (".board/types/lr/note/v1.schema.json", NOTE_SCHEMA),
        ("notes/key.md", &frame),
    ]);
    scenario.write("notes/key.md", Item::File(&frame));
    let text = format!("# Key\n\n{key}");
    let put = scanned(&scenario).put_file(&path("/notes/key.md"), Expect::Any, text.as_bytes());
    let error = put.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(error.to_string().contains("private-key"), "{error}");
}

#[test]
fn a_file_that_is_not_utf8_is_scanned_and_its_token_refused() {
    let (scenario, token) = (board(), secret());
    let mut bytes = b"caf\xe9 notes\n".to_vec();
    bytes.extend_from_slice(format!("export GH={token}\n").as_bytes());
    let put = scanned(&scenario).put_file(&path("/notes/latin.txt"), Expect::Any, &bytes);
    let error = put.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(error.to_string().contains("line 2"), "{error}");
    assert!(!scenario.workdir().join("notes/latin.txt").exists());
}

#[test]
fn a_token_used_as_a_key_is_shown_as_a_star_in_the_refusal_and_the_pending_effect() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let mut devices = serde_json::Map::new();
    devices.insert(token.clone(), json!("laptop"));
    let record = json!({"$type": "lr/note/v1", "devices": devices}).to_string();
    let error = put(&scanned(&scenario), "/notes/a", &record).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert_eq!(error.refusal().fields["pointer"], "/devices/*");
    let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
    let id = asked(put(&board, "/notes/a", &record));
    assert!(
        pending(&mine, &id)
            .text
            .unwrap_or_default()
            .contains("/devices/*")
    );
    assert!(!holds(&every_byte(mine.workdir()), &token));
}

#[test]
fn a_token_in_a_new_path_or_the_bulk_reason_is_refused_without_naming_either() {
    let (scenario, token) = (board(), secret());
    let named = put(
        &scanned(&scenario),
        &format!("/notes/{token}"),
        &note("none", "a"),
    );
    let error = named.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    let mut bulk = scanned(&scenario);
    bulk.mark_bulk(crate::Bulk::new(&token).unwrap());
    let error = put(&bulk, "/notes/b", &note("none", "b")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("notes").exists());
}

#[test]
fn a_plugin_decide_that_shows_a_token_writes_no_pending_effect() {
    let (mine, token) = (personal(), secret());
    let scenario = crate::tests::board();
    scenario.write(".board/board.json", Item::File(CONFIG));
    let plugin = Asker {
        plugin: Some("review".parse().unwrap()),
        ..owner(&mine)
    };
    let board = scanning(&scenario, gitleaks(), &[], plugin);
    let text = Shown::Text(format!("export GH={token}\n").into_bytes());
    let decided = board.decide_capability("review.comment", &path("/pulls/7"), Some(&text));
    let error = decided.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!mine.workdir().join("effects/pending").exists());
    assert!(!holds(&every_byte(mine.workdir()), &token));
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "it signs the approval with another test key, as a forger would"
)]
fn an_approval_signed_by_a_key_the_owner_does_not_list_is_refused_and_writes_nothing() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let record = note(&token, "a");
    let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
    let id = asked(put(&board, "/notes/a", &record));
    let forged = Signer::new().sign(&pending(&mine, &id).approval());
    let mut no_signer = owner(&mine);
    no_signer.signing.signer = None;
    let refused = answer(&no_signer, &id, Answer::Approve, None, Some(forged.clone()));
    assert_eq!(refused.unwrap_err().code(), Code::SettingsUnsigned);
    let mut seen = Seen::new(&id, Answer::Approve, None);
    seen.signature = Some(forged);
    let text = json!(seen).to_string();
    mine.write(&format!("effects/seen/{id}.json"), Item::File(&text));
    let error = put(&board, "/notes/a", &record).unwrap_err();
    assert_eq!(error.code(), Code::SettingsUnsigned, "{error}");
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn bytes_approved_at_one_path_ask_again_at_another() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let record = note(&token, "a");
    let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
    let id = asked(put(&board, "/notes/a", &record));
    answer(&owner(&mine), &id, Answer::Approve, None, None).unwrap();
    let other = asked(put(&board, "/notes/b", &record));
    assert_ne!(other, id);
    assert!(!scenario.workdir().join("notes/b.json").exists());
    put(&board, "/notes/a", &record).unwrap();
}

#[test]
fn a_put_that_stopped_before_writing_its_pending_effect_asks_again_with_the_same_id() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let record = note(&token, "a");
    let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
    let id = asked(put(&board, "/notes/a", &record));
    let file = format!("effects/pending/{id}.json");
    mine.write(&file, Item::Deleted);
    assert_eq!(asked(put(&board, "/notes/a", &record)), id);
    assert!(mine.workdir().join(&file).exists());
}

#[test]
fn a_scan_that_outlasts_its_deadline_refuses_as_unscanned_and_writes_nothing() {
    let (scenario, token) = (board(), secret());
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    let hurried = credentials(&scenario, gitleaks(), &[], Duration::from_nanos(1));
    board.scan_with(hurried);
    let error = put(&board, "/notes/a", &note(&token, "a")).unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

/// A key gitleaks's generic-api-key rule flags though it is shorter than
/// the prefilter's run: `secret=` and 12 distinct characters, made for
/// this run.
fn short_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut letters: Vec<char> = "abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ"
        .chars()
        .collect();
    let mut digits: Vec<char> = "23456789".chars().collect();
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let mut key = "secret=".to_owned();
    for round in 0..12_u64 {
        hasher.write_u64(round);
        let pool = if round % 3 == 1 {
            &mut digits
        } else {
            &mut letters
        };
        let index = usize::try_from(hasher.finish()).unwrap() % pool.len();
        key.push(pool.remove(index));
    }
    key
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "it reads the statement the owner would sign, to show it holds no key"
)]
fn a_short_key_gitleaks_flags_shows_as_a_star_in_the_refusal_the_pending_effect_and_the_statement()
{
    let (scenario, mine, key) = (board(), personal(), short_key());
    assert!(key.len() < 20 && !could_hold(&key), "{key}");
    let mut devices = serde_json::Map::new();
    devices.insert(key.clone(), json!("laptop"));
    // A value the prefilter passes, so gitleaks runs.
    let run = format!("{}12345", secret()[4..24].to_owned());
    let record = json!({"$type": "lr/note/v1", "devices": devices, "note": run}).to_string();
    let error = put(&scanned(&scenario), "/notes/a", &record).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&key), "{}", shown(&error));
    assert_eq!(error.refusal().fields["pointer"], "/devices/*");
    let board = scanning(&scenario, gitleaks(), &["generic-api-key"], owner(&mine));
    let id = asked(put(&board, "/notes/a", &record));
    let effect = pending(&mine, &id);
    assert!(
        effect
            .text
            .clone()
            .unwrap_or_default()
            .contains("/devices/*")
    );
    assert!(!holds(effect.approval().as_bytes(), &key));
    assert!(!holds(&every_byte(mine.workdir()), &key));
}

/// The board, committed with `held` at `notes/key.md`, which is also on
/// disk.
fn holding(held: &str) -> Scenario {
    let scenario = board();
    scenario.commit(&[
        (".board/board.json", CONFIG),
        (".board/types/lr/note/v1.schema.json", NOTE_SCHEMA),
        ("notes/key.md", held),
    ]);
    scenario.write("notes/key.md", Item::File(held));
    scenario
}

#[test]
fn a_private_key_whose_end_line_a_second_put_adds_is_refused() {
    let key = private_key();
    let lines: Vec<&str> = key.lines().collect();
    let first = format!("# Key\n\n{}\n", lines[..lines.len() - 1].join("\n"));
    // Without its END line gitleaks finds no key, so HEAD may hold this.
    let scenario = board();
    scanned(&scenario)
        .put_file(&path("/notes/key.md"), Expect::Any, first.as_bytes())
        .unwrap();
    let scenario = holding(&first);
    let whole = format!("# Key\n\n{key}");
    let put = scanned(&scenario).put_file(&path("/notes/key.md"), Expect::Any, whole.as_bytes());
    let error = put.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(error.to_string().contains("private-key"), "{error}");
}

#[test]
fn a_private_key_whose_lines_head_held_in_another_order_is_refused() {
    let key = private_key();
    let lines: Vec<&str> = key.lines().collect();
    let (begin, body, end) = (lines[0], &lines[1..lines.len() - 1], lines[lines.len() - 1]);
    let shuffled = format!("# Key\n\n{begin}\n{end}\n{}\n", body.join("\n"));
    let scenario = holding(&shuffled);
    let whole = format!("# Key\n\n{key}");
    let put = scanned(&scenario).put_file(&path("/notes/key.md"), Expect::Any, whole.as_bytes());
    let error = put.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(error.to_string().contains("private-key"), "{error}");
}

#[test]
fn a_private_key_head_held_whole_is_ignored_when_another_line_changes() {
    let key = private_key();
    let scenario = holding(&format!("# Key\n\n{key}"));
    let edited = format!("# The key\n\n{key}");
    let put = scanned(&scenario).put_file(&path("/notes/key.md"), Expect::Any, edited.as_bytes());
    put.unwrap();
}

#[test]
fn a_finding_on_a_line_board_did_not_send_refuses_as_unscanned() {
    let scenario = board();
    // A gitleaks that reports the check token on the input's last line,
    // and a finding past the end of its input.
    let script = concat!(
        "line=$(printf '%s\\n' \"$input\" | wc -l | tr -d ' ')\n",
        "printf '[{\"RuleID\": \"github-pat\", \"File\": \"\", \"StartLine\": %s}, ",
        "{\"RuleID\": \"x\", \"File\": \"\", \"StartLine\": 999, \"EndLine\": 999}]' ",
        "\"$line\" > \"$report\"\n",
        "exit 3",
    );
    let (_fake, program) = fake_gitleaks("8.30.1", script);
    let board = scanning(&scenario, program, &[], Asker::default());
    let error = put(&board, "/notes/a", &note(&secret(), "a")).unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(
        error.to_string().contains("past what Board gave it"),
        "{error}"
    );
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn a_refusal_raised_before_the_scan_never_prints_a_path_that_holds_a_token() {
    let (scenario, token) = (board(), secret());
    let at = format!("/notes/{token}");
    let bad_type = put(&scanned(&scenario), &at, r#"{"$type": "Not A Type"}"#).unwrap_err();
    assert!(!shown(&bad_type).contains(&token), "{}", shown(&bad_type));
    assert_eq!(bad_type.code(), Code::PutCredential, "{bad_type}");
    // A path a plugin made from the content, as `tasks add` makes one from
    // a title, shows nothing gitleaks flags in a credential refusal.
    let slug = format!("fix-{}", token.to_lowercase().replace('_', "-"));
    let derived = put(
        &scanned(&scenario),
        &format!("/notes/{slug}"),
        &note(&token, "a"),
    );
    let error = derived.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!flagged(&shown(&error)), "{}", shown(&error));
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("notes").exists());
}

#[test]
fn an_owner_write_under_effects_holding_a_token_is_refused_before_any_statement_is_built() {
    let (scenario, token) = (board(), secret());
    // The owner's put signs a statement; with no signer, building and
    // signing it would refuse as unsigned, so a credential refusal shows
    // the scan ran first.
    let mut board = scanned(&scenario);
    board.ask_as(Asker {
        sign_owner_writes: true,
        ..Asker::default()
    });
    let error = put(&board, "/effects/pending/x", &note(&token, "a")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token));
    let plain = put(&board, "/effects/pending/y", &note("none", "a")).unwrap_err();
    assert_eq!(plain.code(), Code::SettingsUnsigned, "{plain}");
}

#[test]
fn a_plugin_decide_scans_the_personal_board_when_the_asker_is_set_after_the_scan_as_the_command_line_does()
 {
    let (mine, token) = (personal(), secret());
    let scenario = crate::tests::board();
    scenario.write(".board/board.json", Item::File(CONFIG));
    // The command line calls scan_with and then ask_as, with an asker
    // whose own scan may be unset.
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.scan_with(credentials(
        &scenario,
        gitleaks(),
        &[],
        Duration::from_secs(30),
    ));
    board.ask_as(Asker {
        plugin: Some("review".parse().unwrap()),
        credentials: None,
        ..owner(&mine)
    });
    let text = Shown::Text(format!("export GH={token}\n").into_bytes());
    let decided = board.decide_capability("review.comment", &path("/pulls/7"), Some(&text));
    let error = decided.unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    let hint = error.refusal().hint.unwrap_or_default();
    assert!(!hint.contains("--allow-credential <rule>"), "{hint}");
    assert!(!mine.workdir().join("effects/pending").exists());
    assert!(!holds(&every_byte(mine.workdir()), &token));
}

#[test]
fn a_token_in_a_new_path_is_refused_with_a_hint_that_does_not_offer_allow_credential() {
    let (scenario, token) = (board(), secret());
    let error = put(
        &scanned(&scenario),
        &format!("/notes/{token}"),
        &note("none", "a"),
    )
    .unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    let hint = error.refusal().hint.unwrap_or_default();
    assert!(hint.contains("cannot admit"), "{hint}");
}

#[test]
fn an_approved_credential_put_through_a_mount_names_the_mounted_commit_that_stores_it() {
    use super::through::{commit_in, library, mounting};
    let (library, _) = library();
    let commit = commit_in(
        &library,
        &[(".board/types/lr/note/v1.schema.json", NOTE_SCHEMA)],
    );
    let (scenario, mine, token) = (mounting(&library, commit), personal(), secret());
    let record = note(&token, "a");
    let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
    let id = asked(put(&board, "/vendor/notes/a", &record));
    answer(&owner(&mine), &id, Answer::Approve, None, None).unwrap();
    let report = put(&board, "/vendor/notes/a", &record).unwrap();
    let stored = library.head().unwrap().id;
    assert_ne!(Some(stored), report.commit);
    assert_eq!(report.allowed[0].commit, Some(stored));
}

/// The ask record files in `mine`.
fn ask_records(mine: &Scenario) -> usize {
    let directory = mine.workdir().join("effects/credential");
    std::fs::read_dir(directory).into_iter().flatten().count()
}

#[test]
fn a_credential_put_through_a_mount_of_the_personal_board_asks_and_writes_and_its_twin_with_another_personal_board_does_too()
 {
    use super::through::{commit_in, library, mounting};
    for personal_is_root in [true, false] {
        let (library, _) = library();
        let schema = [(".board/types/lr/note/v1.schema.json", NOTE_SCHEMA)];
        let commit = commit_in(&library, &schema);
        let (scenario, other, token) = (mounting(&library, commit), personal(), secret());
        let mine = if personal_is_root { &scenario } else { &other };
        let record = note(&token, "a");
        let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(mine));
        let id = asked(put(&board, "/vendor/notes/a", &record));
        assert_eq!(ask_records(mine), 1);
        answer(&owner(mine), &id, Answer::Approve, None, None).unwrap();
        let report = put(&board, "/vendor/notes/a", &record).unwrap();
        assert_eq!(report.allowed.len(), 1, "{personal_is_root}");
        assert_eq!(report.kept_asks.len(), 0, "{:?}", report.kept_asks);
        assert_eq!(ask_records(mine), 0, "the ask record is removed");
    }
}

#[test]
fn an_ask_record_a_put_through_a_mount_cannot_remove_is_named_in_its_report_and_its_twin_is_removed()
 {
    use super::through::{commit_in, library, mounting};
    for blocked in [true, false] {
        let (library, _) = library();
        let schema = [(".board/types/lr/note/v1.schema.json", NOTE_SCHEMA)];
        let commit = commit_in(&library, &schema);
        let (scenario, mine, token) = (mounting(&library, commit), personal(), secret());
        let record = note(&token, "a");
        let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
        let id = asked(put(&board, "/vendor/notes/a", &record));
        answer(&owner(&mine), &id, Answer::Approve, None, None).unwrap();
        // Another Board holds the personal board's lock through the put.
        let held = Board::open(mine.workdir(), None).unwrap();
        let lock = blocked.then(|| held.repositories().lock(Duration::from_secs(1)).unwrap());
        let report = put(&board, "/vendor/notes/a", &record).unwrap();
        drop(lock);
        let kept: Vec<String> = report.kept_asks.iter().map(ToString::to_string).collect();
        if blocked {
            assert_eq!(kept.len(), 1, "{kept:?}");
            assert!(kept[0].starts_with("/effects/credential/"), "{kept:?}");
            assert_eq!(ask_records(&mine), 1);
        } else {
            assert_eq!(kept.len(), 0, "{kept:?}");
            assert_eq!(ask_records(&mine), 0);
        }
    }
}

/// Commits what HEAD holds with `file` holding `text`, as another program
/// would.
fn commit_beside(scenario: &Scenario, file: &str, text: &str) {
    let mut files = scenario.head().unwrap().files;
    files.insert(file.to_owned(), text.as_bytes().to_vec());
    let files: Vec<(String, String)> = (files.into_iter())
        .map(|(at, bytes)| (at, String::from_utf8(bytes).unwrap()))
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, t)| (a.as_str(), t.as_str()))
        .collect();
    scenario.commit(&files);
}

/// Makes `board`'s next commit fail as `head_moved` after its files are
/// applied: its `between` seam commits `file` holding `text` in `shared`
/// on the first attempt.
fn moving_head(board: &mut Board, shared: &Arc<Mutex<Scenario>>, file: &'static str, text: String) {
    let shared = Arc::clone(shared);
    board.between = crate::board::Between::new(move |attempt| {
        if attempt == 0 {
            commit_beside(&shared.lock().unwrap(), file, &text);
        }
    });
}

/// A board whose puts commit, mounting `library` at `/vendor` pinned to
/// `commit`, committed and tracked, with an identity.
fn committing_root(library: &Scenario, commit: board_model::ObjectId) -> Scenario {
    let scenario = Scenario::new();
    let pin = board_scenario::seed::mount_of(&library.path(), commit);
    let files = [
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        (".board/types/lr/note/v1.schema.json", NOTE_SCHEMA),
        ("vendor.json", pin.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    let head = scenario.commit(&files);
    scenario.track(head).identified();
    scenario
}

#[test]
fn an_approved_put_through_a_mount_whose_pin_cannot_move_removes_or_names_its_ask_record_a_rerun_removes_it_and_its_twin_writes()
 {
    use super::through::{commit_in, library};
    for (fails, blocked) in [(true, false), (true, true), (false, false)] {
        let (library, _) = library();
        let schema = [(".board/types/lr/note/v1.schema.json", NOTE_SCHEMA)];
        let commit = commit_in(&library, &schema);
        let root = committing_root(&library, commit);
        let pin = std::fs::read_to_string(root.workdir().join("vendor.json")).unwrap();
        let shared = Arc::new(Mutex::new(root));
        let (mine, token) = (personal(), secret());
        let record = note(&token, "a");
        let at = "/vendor/notes/a";
        let mut board = scanning(
            &shared.lock().unwrap(),
            gitleaks(),
            &["github-pat"],
            owner(&mine),
        );
        let id = asked(put(&board, at, &record));
        answer(&owner(&mine), &id, Answer::Approve, None, None).unwrap();
        if fails {
            // Another program commits the pin, reformatted, under the put.
            moving_head(&mut board, &shared, "vendor.json", format!("{pin}\n\n"));
        }
        let held = Board::open(mine.workdir(), None).unwrap();
        let lock = blocked.then(|| held.repositories().lock(Duration::from_secs(1)).unwrap());
        let result = put(&board, at, &record);
        drop(lock);
        if !fails {
            result.unwrap();
            assert_eq!(ask_records(&mine), 0);
            continue;
        }
        let error = result.unwrap_err();
        assert_eq!(error.code(), Code::PutHeadMoved, "{error}");
        let hint = error.refusal().hint.unwrap_or_default();
        if blocked {
            assert!(hint.contains("/effects/credential/"), "{hint}");
            assert_eq!(ask_records(&mine), 1);
            // The re-run finds the mounted commit made, moves the pin and
            // removes the ask record.
            board.between = crate::board::Between::default();
            let report = put(&board, at, &record).unwrap();
            assert_eq!(report.kept_asks.len(), 0, "{:?}", report.kept_asks);
            assert_eq!(ask_records(&mine), 0);
        } else {
            assert!(!hint.contains("/effects/credential/"), "{hint}");
            assert_eq!(ask_records(&mine), 0);
        }
    }
}

mod approval;
mod echo;
mod fragments;
mod shapes;
mod sniffed;

#[test]
fn a_key_that_head_held_on_a_flagged_line_shows_as_a_star_in_a_new_findings_pointer() {
    let (key, token) = (short_key(), secret());
    let record = |parent: &str, new: Option<&str>| {
        let mut inner = json!({"old": "laptop"});
        if let Some(new) = new {
            inner["new"] = json!(new);
        }
        let mut devices = serde_json::Map::new();
        devices.insert(parent.to_owned(), inner);
        canonical_json(&json!({"$type": "lr/note/v1", "devices": devices}))
            .as_str()
            .to_owned()
    };
    for (parent, shown) in [(key.as_str(), "/devices/*/*"), ("box", "/devices/box/*")] {
        let held = record(parent, None);
        let scenario = board();
        scenario.commit(&[
            (".board/board.json", CONFIG),
            (".board/types/lr/note/v1.schema.json", NOTE_SCHEMA),
            ("notes/a.json", &held),
        ]);
        scenario.write("notes/a.json", Item::File(&held));
        let error = put(
            &scanned(&scenario),
            "/notes/a",
            &record(parent, Some(&token)),
        );
        let error = error.unwrap_err();
        assert_eq!(error.code(), Code::PutCredential, "{error}");
        assert_eq!(error.fields().pointer.as_deref(), Some(shown), "{error}");
    }
}

#[test]
fn an_owner_scan_of_a_new_path_refuses_a_token_in_the_path_and_admits_a_plain_one() {
    let (scenario, token) = (board(), secret());
    let board = scanned(&scenario);
    let at = path(&format!("/effects/pending/{token}"));
    let file = format!("effects/pending/{token}.json");
    let error = board
        .refuse_any_credential(&at, &file, b"{}\n")
        .unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    let plain = path("/effects/pending/plain");
    board
        .refuse_any_credential(&plain, "effects/pending/plain.json", b"{}\n")
        .unwrap();
}

#[test]
fn a_put_to_a_path_head_held_with_a_token_is_refused_before_any_pending_effect_and_a_plain_path_asks()
 {
    // The commit message names the path and is always scanned, so no
    // pending effect is ever built for a path gitleaks flags.
    let (path_token, token) = (secret(), secret());
    for (name, flagged) in [(path_token.as_str(), true), ("plain", false)] {
        let (scenario, mine) = (board(), personal());
        let file = format!("notes/{name}.md");
        scenario.commit(&[
            (".board/board.json", CONFIG),
            (".board/types/lr/note/v1.schema.json", NOTE_SCHEMA),
            (&file, "# Note\n"),
        ]);
        scenario.write(&file, Item::File("# Note\n"));
        let board = scanning(&scenario, gitleaks(), &["github-pat"], owner(&mine));
        let text = format!("# Note\n\nexport GH={token}\n");
        let put = board.put_file(&path(&format!("/{file}")), Expect::Any, text.as_bytes());
        if flagged {
            let error = put.unwrap_err();
            assert_eq!(error.code(), Code::PutCredential, "{error}");
            assert!(!shown(&error).contains(name), "{}", shown(&error));
            assert!(!mine.workdir().join("effects/pending").exists());
        } else {
            let effect = pending(&mine, &asked(put));
            assert!(effect.path.ends_with("/notes/plain.md"), "{effect:?}");
        }
        assert!(!holds(&every_byte(mine.workdir()), &token));
    }
}

/// A board whose store is the `objects` folder of its own working tree,
/// so an attachment's bytes would land where the next commit takes them.
fn storing() -> Scenario {
    let scenario = board();
    let config = json!({
        "$type": "board/config/v1",
        "commit_on_put": false,
        "store": {"backend": "directory", "location": "objects"},
    });
    scenario.write(".board/board.json", Item::File(&config.to_string()));
    scenario
}

/// 1.2 MB of Markdown, past the inline limit, holding `line` in its
/// middle.
fn large_markdown(line: &str) -> String {
    use std::fmt::Write as _;
    let mut text = String::from("# Notes\n\n");
    let mut number = 0_u64;
    while text.len() < 600_000 {
        number += 1;
        writeln!(text, "A plain line, number {number}.").unwrap();
    }
    text.push_str(line);
    text.push('\n');
    while text.len() < 1_200_000 {
        number += 1;
        writeln!(text, "A plain line, number {number}.").unwrap();
    }
    text
}

#[test]
fn a_large_file_holding_a_token_is_refused_before_its_bytes_reach_the_store_and_a_plain_one_is_stored()
 {
    let (scenario, token) = (storing(), secret());
    let board = scanned(&scenario);
    let held = large_markdown(&format!("export GH={token}"));
    assert!(held.len() > crate::attachment::MAX_INLINE_BYTES);
    let error = (board.put_file(&path("/notes/big.md"), Expect::Any, held.as_bytes())).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("objects").exists());
    assert!(!scenario.workdir().join("notes/big.md").exists());
    assert!(!holds(&every_byte(scenario.workdir()), &token));
    let plain = large_markdown("export GH=none");
    assert!(plain.len() > crate::attachment::MAX_INLINE_BYTES);
    board
        .put_file(&path("/notes/big.md"), Expect::Any, plain.as_bytes())
        .unwrap();
    let digest = board_model::Digest::of(plain.as_bytes());
    assert!(
        scenario
            .workdir()
            .join("objects")
            .join(digest.hex())
            .exists()
    );
}

/// A gitleaks at a scratch path that runs `stdin` as `script` says, after
/// printing `version` for `gitleaks version`. The script finds its input
/// in `$input`.
fn fake_gitleaks(version: &str, script: &str) -> (Scenario, String) {
    let fake = Scenario::new();
    let text = format!(
        "#!/bin/sh\n\
         case \"$1\" in version) echo {version}; exit 0 ;; esac\n\
         input=$(cat)\n\
         while [ $# -gt 0 ]; do [ \"$1\" = --report-path ] && report=\"$2\"; shift; done\n\
         {script}\n"
    );
    fake.write("gitleaks", Item::Executable(&text));
    let program = fake
        .workdir()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    (fake, program)
}

#[test]
fn a_gitleaks_too_old_one_that_exits_with_another_code_or_one_with_an_unreadable_report_refuses_as_unscanned_and_a_working_one_writes()
 {
    for (version, script, why) in [
        ("8.18.4", "exit 0", "is older than 8.27.0"),
        // 8.19 to 8.26 read stdin in 10 KB chunks and number each chunk's
        // lines from 1, so a finding late in a write maps to an early line.
        ("8.26.1", "exit 0", "is older than 8.27.0"),
        ("8.30.1", "exit 1", "gitleaks exited with 1"),
        (
            "8.30.1",
            "printf 'not a report' > \"$report\"; exit 3",
            "gitleaks's report could not be read",
        ),
        // One that reports nothing, not even the check token.
        ("8.30.1", "exit 0", "did not report the check token"),
    ] {
        let scenario = board();
        let (_fake, program) = fake_gitleaks(version, script);
        let board = scanning(&scenario, program, &[], Asker::default());
        let error = put(&board, "/notes/a", &note("none", "a")).unwrap_err();
        assert_eq!(error.code(), Code::PutUnscanned, "{why}: {error}");
        assert!(error.to_string().contains(why), "{why}: {error}");
        assert!(!scenario.workdir().join("notes/a.json").exists(), "{why}");
    }
    let scenario = board();
    // One that reports the check token on the input's last line.
    let token = concat!(
        "line=$(printf '%s\\n' \"$input\" | wc -l | tr -d ' ')\n",
        "printf '[{\"RuleID\": \"github-pat\", \"File\": \"\", \"StartLine\": %s}]' \"$line\" > \"$report\"\n",
        "exit 3",
    );
    let (_fake, program) = fake_gitleaks("8.27.0", token);
    let board = scanning(&scenario, program, &[], Asker::default());
    put(&board, "/notes/a", &note("none", "a")).unwrap();
    assert!(scenario.workdir().join("notes/a.json").exists());
}

/// A fake gitleaks that takes a second for every `per_second` bytes it
/// reads, then reports the check token on the input's last line.
fn slow_gitleaks(per_second: u64) -> (Scenario, String) {
    let script = format!(
        "bytes=$(printf '%s\\n' \"$input\" | wc -c | tr -d ' ')\n\
         sleep $(( bytes / {per_second} ))\n\
         line=$(printf '%s\\n' \"$input\" | wc -l | tr -d ' ')\n\
         printf '[{{\"RuleID\": \"github-pat\", \"File\": \"\", \"StartLine\": %s}}]' \"$line\" > \"$report\"\n\
         exit 3"
    );
    fake_gitleaks("8.30.1", &script)
}

#[test]
fn a_large_file_that_takes_gitleaks_longer_than_the_least_deadline_is_stored_and_a_small_one_past_its_deadline_is_refused()
 {
    // 3 MB of plain lines, which Board sends as about 7.5 MB of windows; at
    // 2.5 MB a second the fake takes 3 s, past the 1 s least deadline.
    let scenario = storing();
    let (_fake, program) = slow_gitleaks(2_500_000);
    let mut opened = Board::open(scenario.workdir(), None).unwrap();
    opened.scan_with(credentials(&scenario, program, &[], Duration::from_secs(1)));
    let line = "A plain line of an attachment, with nothing in it.\n";
    let large = line.repeat(3_000_000 / line.len());
    (opened.put_file(&path("/notes/big.md"), Expect::Any, large.as_bytes())).unwrap();
    let digest = board_model::Digest::of(large.as_bytes());
    assert!(
        scenario
            .workdir()
            .join("objects")
            .join(digest.hex())
            .exists()
    );
    // A small note the same fake takes 3 s over is past its deadline: the
    // least one, since so few bytes earn no more time.
    let scenario = board();
    let (_fake, program) = fake_gitleaks("8.30.1", "sleep 3; exit 3");
    let mut opened = Board::open(scenario.workdir(), None).unwrap();
    opened.scan_with(credentials(&scenario, program, &[], Duration::from_secs(1)));
    let error = put(&opened, "/notes/a", &note("none", "a")).unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(error.to_string().contains("deadline of 1 s"), "{error}");
    assert!(!scenario.workdir().join("notes/a.json").exists());
}
