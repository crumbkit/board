//! Local puts (`put`, `put --batch`, `put --file` without store, `put --as-is`)
//! do not invoke gitleaks; `put --file` uploading to a configured attachment
//! store scans bytes before upload and fails closed on any finding or scanner
//! failure.

use std::time::Duration;

use board_model::{Code, LogicalPath};
use board_scenario::{Item, Scenario};
use serde_json::json;

use crate::Board;
use crate::gitleaks::{Gitleaks, ScanInput, held_span};
use crate::put::credential::Holds;
use crate::put::{Credentials, Expect, PutError};

const CONFIG: &str = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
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

fn secret() -> String {
    board_scenario::credentials::github()
}

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

fn gitleaks() -> String {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join("gitleaks"))
        .find(|program| program.is_file())
        .expect("the tests need gitleaks on PATH");
    found.to_string_lossy().into_owned()
}

fn credentials(scenario: &Scenario, program: String, deadline: Duration) -> Credentials {
    let state = scenario.workdir().join("../scan-state");
    Credentials {
        gitleaks: Gitleaks::new(program, Vec::new(), state, deadline),
    }
}

fn scanned(scenario: &Scenario) -> Board {
    let mut board = Board::open(scenario.workdir(), None).unwrap();
    board.scan_with(credentials(scenario, gitleaks(), Duration::from_secs(30)));
    board
}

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

fn shown(error: &PutError) -> String {
    let refusal = error.refusal();
    let fields = serde_json::Value::Object(refusal.fields.clone());
    format!("{error} {} {fields}", refusal.hint.unwrap_or_default())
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
fn local_puts_write_without_invoking_gitleaks_even_when_missing_or_without_cache() {
    let (scenario, token) = (board(), secret());
    let absent = tempfile::tempdir().unwrap();
    let missing = absent
        .path()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    for gitleaks in [
        Gitleaks::new(
            missing.clone(),
            Vec::new(),
            scenario.workdir().join("../scan-state"),
            Duration::from_secs(1),
        ),
        Gitleaks::without_cache(missing, Vec::new(), Duration::from_secs(1)),
    ] {
        let mut opened = Board::open(scenario.workdir(), None).unwrap();
        opened.scan_with(Credentials { gitleaks });
        let record = json!({"$type": "lr/note/v1", "token": token}).to_string();
        opened
            .put(&path("/notes/a"), Expect::Any, record.as_bytes())
            .unwrap();
        let batch = format!("{{\"path\": \"/notes/b\", \"record\": {record}}}\n");
        opened.put_batch(&mut batch.as_bytes()).unwrap();
        let md = format!("# Note\n\nexport GH={token}\n");
        opened
            .put_file(&path("/notes/c.md"), Expect::Any, md.as_bytes())
            .unwrap();
        opened
            .put_as_is(&path("/notes/d"), Expect::Any, md.as_bytes())
            .unwrap();
    }
    assert!(scenario.workdir().join("notes/a.json").exists());
    assert!(scenario.workdir().join("notes/b.json").exists());
    assert!(scenario.workdir().join("notes/c.md").exists());
    assert!(scenario.workdir().join("notes/d.json").exists());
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

#[test]
fn a_store_upload_refuses_a_token_in_the_attachments_path_without_echoing_it() {
    let (scenario, token) = (storing(), secret());
    let board = scanned(&scenario);
    let plain = large_markdown("export GH=none");
    let at = format!("/notes/{token}.md");
    let error = (board.put_file(&path(&at), Expect::Any, plain.as_bytes())).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("objects").exists());
}

#[test]
fn a_store_upload_with_broken_missing_or_cacheless_gitleaks_fails_closed() {
    let plain = large_markdown("export GH=none");
    let absent = tempfile::tempdir().unwrap();
    let missing = absent
        .path()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    let scenario = storing();
    let mut opened = Board::open(scenario.workdir(), None).unwrap();
    opened.scan_with(Credentials {
        gitleaks: Gitleaks::without_cache(gitleaks(), Vec::new(), Duration::from_secs(30)),
    });
    let error = opened
        .put_file(&path("/notes/big.md"), Expect::Any, plain.as_bytes())
        .unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(!scenario.workdir().join("objects").exists());

    for (version, script, why) in [
        ("8.26.1", "exit 0", "is older than 8.27.0"),
        ("8.30.1", "exit 1", "gitleaks exited with 1"),
        (
            "8.30.1",
            "printf 'not a report' > \"$report\"; exit 3",
            "gitleaks's report could not be read",
        ),
        ("8.30.1", "exit 0", "did not report the check token"),
    ] {
        let scenario = storing();
        let (_fake, program) = fake_gitleaks(version, script);
        let mut opened = Board::open(scenario.workdir(), None).unwrap();
        opened.scan_with(credentials(&scenario, program, Duration::from_secs(30)));
        let error = opened
            .put_file(&path("/notes/big.md"), Expect::Any, plain.as_bytes())
            .unwrap_err();
        assert_eq!(error.code(), Code::PutUnscanned, "{why}: {error}");
        assert!(error.to_string().contains(why), "{why}: {error}");
        assert!(!scenario.workdir().join("objects").exists());
    }

    let scenario = storing();
    let mut opened = Board::open(scenario.workdir(), None).unwrap();
    opened.scan_with(credentials(&scenario, missing, Duration::from_secs(30)));
    let error = opened
        .put_file(&path("/notes/big.md"), Expect::Any, plain.as_bytes())
        .unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(!scenario.workdir().join("objects").exists());
}

#[test]
fn a_large_file_that_takes_gitleaks_longer_than_the_least_deadline_is_stored_and_a_small_upload_past_its_deadline_is_refused()
 {
    let scenario = storing();
    let (_fake, program) = slow_gitleaks(2_500_000);
    let mut opened = Board::open(scenario.workdir(), None).unwrap();
    opened.scan_with(credentials(&scenario, program, Duration::from_secs(1)));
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

    // Binary bytes go to the store regardless of size, so a tiny binary upload
    // hits the least deadline (1 s) when gitleaks sleeps 3 s.
    let scenario = storing();
    let (_fake, program) = fake_gitleaks("8.30.1", "sleep 3; exit 3");
    let mut opened = Board::open(scenario.workdir(), None).unwrap();
    opened.scan_with(credentials(&scenario, program, Duration::from_secs(1)));
    let binary = b"\xff\xfeplain";
    let error = opened
        .put_file(&path("/notes/bin.dat"), Expect::Any, binary)
        .unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(error.to_string().contains("deadline of 1 s"), "{error}");
    assert!(!scenario.workdir().join("objects").exists());
}

#[test]
fn a_store_upload_refuses_escaped_credential_and_escape_depth_in_path_without_echoing_it() {
    let scenario = storing();
    let board = scanned(&scenario);
    let plain = large_markdown("export GH=none");

    // Escaped GitHub token in attachment path: `\u0067hp_...`.
    let token = secret();
    let escaped_token = format!("\\u0067{}", &token[1..]);
    let at = format!("/notes/{escaped_token}.md");
    let error = board
        .put_file(&path(&at), Expect::Any, plain.as_bytes())
        .unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(error.fields().path.is_none(), "{:?}", error.fields());
    let text = shown(&error);
    assert!(!text.contains(&token), "{text}");
    assert!(!text.contains(&escaped_token), "{text}");
    assert!(!text.contains("/notes/"), "{text}");
    assert!(text.contains("github-pat"), "{text}");
    assert!(!scenario.workdir().join("objects").exists());

    // Escape depth in attachment path (even when file bytes also hold a secret):
    // path escape-depth is prioritized and never echoes the path or `/`.
    let deep_segment = format!("x{}n", "\\".repeat(16));
    let deep_path = format!("/notes/{deep_segment}.md");
    let with_secret = large_markdown(&format!("export GH={token}"));
    let error = board
        .put_file(&path(&deep_path), Expect::Any, with_secret.as_bytes())
        .unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(error.fields().path.is_none(), "{:?}", error.fields());
    let text = shown(&error);
    assert!(!text.contains(&deep_segment), "{text}");
    assert!(!text.contains("/notes/"), "{text}");
    assert!(!text.contains(&token), "{text}");
    assert!(
        error
            .to_string()
            .starts_with("the attachment's path holds text that is still escaped"),
        "{error}"
    );
    assert!(!scenario.workdir().join("objects").exists());
}

#[test]
fn attachment_input_separates_parts_with_a_neutral_line_outside_any_part() {
    let mut input = ScanInput::default();
    input.add(Holds::File, "password =\n", &[]);
    input.add(
        Holds::Names,
        "/notes/aB9xK2mQ7pR4vT8wZ1yC6nF3jL5hD0eS.md",
        &[],
    );
    assert_eq!(
        std::str::from_utf8(&input.bytes).unwrap(),
        "password =\nboard\n/notes/aB9xK2mQ7pR4vT8wZ1yC6nF3jL5hD0eS.md\n"
    );
    assert!(matches!(input.part(1), Some(p) if p.holds == Holds::File && p.start == 1));
    assert!(input.part(2).is_none());
    assert!(matches!(input.part(3), Some(p) if p.holds == Holds::Names && p.start == 3));
}
