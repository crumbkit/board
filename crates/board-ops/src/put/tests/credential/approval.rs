//! The owner's approval of `--allow-credential` binds the blob the put
//! replaces and lapses a day after Board asks
//! (docs/architecture/writes/credentials/approval.md). The personal board
//! keeps the last effect asked for each request at
//! `/effects/credential/<key>`; Board uses it only while it rebuilds to the
//! same request and has not lapsed. The clock is set by each test, and the
//! approval text shows the record with each credential redacted.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use board_model::{APPROVAL_HEADER, Answer, Code, Effect, parse_json, utc};
use board_scenario::{Item, Scenario};

use super::{
    asked, board, every_byte, gitleaks, note, owner, path, pending, personal, put, scanning, secret,
};
use crate::Board;
use crate::effects::answer;
use crate::put::{Expect, PutError};

const DAY: Duration = Duration::from_hours(24);

/// The time each test's first ask is made at: a whole hour in 2027.
fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_hours(500_000)
}

fn later(seconds: u64) -> SystemTime {
    start() + Duration::from_secs(seconds)
}

/// `scenario`, whose put may store what gitleaks's github-pat rule finds
/// once the owner of `mine` approves, at `now`.
fn approving(scenario: &Scenario, mine: &Scenario, now: SystemTime) -> Board {
    let mut board = scanning(scenario, gitleaks(), &["github-pat"], owner(mine));
    at(&mut board, now);
    board
}

fn at(board: &mut Board, now: SystemTime) {
    board.credentials.as_mut().unwrap().now = Some(now);
}

fn approve(mine: &Scenario, id: &str) {
    answer(&owner(mine), id, Answer::Approve, None, None).unwrap();
}

/// Each ask record in `mine`, by file.
fn ask_files(mine: &Scenario) -> Vec<PathBuf> {
    let directory = mine.workdir().join("effects/credential");
    let mut files: Vec<PathBuf> = (std::fs::read_dir(directory).into_iter().flatten())
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
}

fn effect_at(file: &std::path::Path) -> Effect {
    Effect::from_value(&parse_json(&std::fs::read(file).unwrap()).unwrap()).unwrap()
}

/// Whether `haystack` holds any 8 bytes in a row of `token`.
fn leaks(haystack: &[u8], token: &str) -> bool {
    (token.as_bytes().windows(8)).any(|part| haystack.windows(8).any(|window| window == part))
}

fn asked_again(result: Result<crate::put::PutReport, PutError>, id: &str) -> (String, String) {
    let error = result.unwrap_err();
    assert_eq!(error.code(), Code::SettingsAsked, "{error}");
    let again = error.fields().effect.unwrap();
    assert_ne!(
        again, id,
        "the approval no longer applies, so the id is new"
    );
    (again, error.refusal().hint.unwrap_or_default())
}

fn holds_token(scenario: &Scenario, file: &str, token: &str) -> bool {
    std::fs::read_to_string(scenario.workdir().join(file)).is_ok_and(|text| text.contains(token))
}

#[test]
fn an_asked_effect_names_the_prior_blob_and_a_lapse_a_day_later_and_its_ask_record_copies_it() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let board = approving(&scenario, &mine, start());
    let id = asked(put(&board, "/notes/a", &note(&token, "a")));
    let effect = pending(&mine, &id);
    assert_eq!(effect.prior, None);
    let text = effect.text.clone().unwrap();
    assert!(text.contains("creates the file"), "{text}");
    assert!(
        text.contains(&format!("lapses {}", utc(start() + DAY))),
        "{text}"
    );
    assert!(text.contains("[redacted: github-pat]"), "{text}");
    assert!(text.contains("\"title\": \"a\""), "{text}");
    let files = ask_files(&mine);
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(effect_at(&files[0]), effect);
    // Its twin replaces a file the board holds, and names that blob.
    let plain = note("plain", "b");
    scenario.write("notes/b.json", Item::File(&plain));
    let id = asked(put(&board, "/notes/b", &note(&token, "b")));
    let effect = pending(&mine, &id);
    let blob = scenario.blob(&plain).to_string();
    assert_eq!(effect.prior.as_deref(), Some(blob.as_str()));
    let text = effect.text.unwrap();
    assert!(text.contains(&format!("replaces blob {blob}")), "{text}");
}

#[test]
fn an_approved_put_whose_path_changed_after_the_ask_asks_again_and_its_twin_unchanged_writes() {
    for changed in [true, false] {
        let (scenario, mine, token) = (board(), personal(), secret());
        scenario.write("notes/a.json", Item::File(&note("plain", "a")));
        let mut board = approving(&scenario, &mine, start());
        let record = note(&token, "a");
        let id = asked(put(&board, "/notes/a", &record));
        approve(&mine, &id);
        at(&mut board, later(60));
        if changed {
            scenario.write("notes/a.json", Item::File(&note("other", "a")));
            let (_, hint) = asked_again(put(&board, "/notes/a", &record), &id);
            assert!(hint.contains("content at the path changed"), "{hint}");
            assert!(!holds_token(&scenario, "notes/a.json", &token));
        } else {
            put(&board, "/notes/a", &record).unwrap();
            assert!(holds_token(&scenario, "notes/a.json", &token));
        }
    }
}

#[test]
fn a_second_put_of_approved_bytes_after_their_write_asks_again_and_the_first_put_writes() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let mut board = approving(&scenario, &mine, start());
    let record = note(&token, "a");
    let id = asked(put(&board, "/notes/a", &record));
    approve(&mine, &id);
    let report = put(&board, "/notes/a", &record).unwrap();
    assert_eq!(report.allowed.len(), 1);
    assert!(
        ask_files(&mine).is_empty(),
        "the write removes its ask record"
    );
    at(&mut board, later(2));
    asked_again(put(&board, "/notes/a", &record), &id);
}

#[test]
fn a_new_file_approved_written_removed_and_put_again_asks_again_and_the_first_put_writes() {
    let (scenario, mine, token) = (board(), personal(), secret());
    let mut board = approving(&scenario, &mine, start());
    let record = note(&token, "a");
    let id = asked(put(&board, "/notes/a", &record));
    approve(&mine, &id);
    put(&board, "/notes/a", &record).unwrap();
    assert!(holds_token(&scenario, "notes/a.json", &token));
    scenario.write("notes/a.json", Item::Deleted);
    at(&mut board, later(2));
    asked_again(put(&board, "/notes/a", &record), &id);
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn a_put_a_day_and_a_second_after_the_ask_files_a_new_effect_and_its_twin_a_minute_inside_writes() {
    for late in [true, false] {
        let (scenario, mine, token) = (board(), personal(), secret());
        let mut board = approving(&scenario, &mine, start());
        let record = note(&token, "a");
        let id = asked(put(&board, "/notes/a", &record));
        approve(&mine, &id);
        if late {
            at(&mut board, start() + DAY + Duration::from_secs(1));
            let (again, hint) = asked_again(put(&board, "/notes/a", &record), &id);
            assert!(hint.contains("24 hours"), "{hint}");
            assert!(!scenario.workdir().join("notes/a.json").exists());
            let lapse = format!("lapses {}", utc(start() + DAY * 2 + Duration::from_secs(1)));
            assert!(pending(&mine, &again).text.unwrap().contains(&lapse));
            let seen = format!("effects/seen/{id}.json");
            assert!(mine.workdir().join(seen).exists(), "the old answer stays");
            approve(&mine, &again);
            put(&board, "/notes/a", &record).unwrap();
        } else {
            at(&mut board, start() + DAY - Duration::from_secs(60));
            put(&board, "/notes/a", &record).unwrap();
        }
        assert!(holds_token(&scenario, "notes/a.json", &token));
    }
}

#[test]
fn an_ask_record_edited_or_naming_another_request_is_ignored_and_its_twin_as_written_is_used() {
    for case in ["edited", "path", "bytes", "prior", "as written"] {
        let (scenario, mine, token) = (board(), personal(), secret());
        let mut board = approving(&scenario, &mine, start());
        let record = note(&token, "a");
        let id = asked(put(&board, "/notes/a", &record));
        approve(&mine, &id);
        let file = ask_files(&mine).remove(0);
        let other = match case {
            "edited" => {
                let held = std::fs::read_to_string(&file).unwrap();
                Some(held.replace("creates the file", "creates the file again"))
            }
            // An empty text stands for the ask record another request made.
            "path" => {
                asked(put(&board, "/notes/b", &record));
                Some(String::new())
            }
            "bytes" => {
                asked(put(&board, "/notes/a", &note(&secret(), "a")));
                Some(String::new())
            }
            "prior" => {
                scenario.write("notes/a.json", Item::File(&note("plain", "a")));
                asked(put(&board, "/notes/a", &record));
                scenario.write("notes/a.json", Item::Deleted);
                Some(String::new())
            }
            _ => None,
        };
        if let Some(mut text) = other {
            if text.is_empty() {
                let made = (ask_files(&mine).into_iter()).find(|other| *other != file);
                text = std::fs::read_to_string(made.unwrap()).unwrap();
            }
            mine.write(
                &format!("effects/credential/{}", file.file_name().unwrap().display()),
                Item::File(&text),
            );
        }
        at(&mut board, later(60));
        if case == "as written" {
            put(&board, "/notes/a", &record).unwrap();
            assert!(holds_token(&scenario, "notes/a.json", &token));
        } else {
            asked_again(put(&board, "/notes/a", &record), &id);
            assert!(!scenario.workdir().join("notes/a.json").exists(), "{case}");
        }
    }
}

#[test]
fn an_ask_record_restored_after_its_write_admits_nothing_once_lapsed_and_its_twin_inside_writes() {
    for late in [true, false] {
        let (scenario, mine, token) = (board(), personal(), secret());
        let mut board = approving(&scenario, &mine, start());
        let record = note(&token, "a");
        let id = asked(put(&board, "/notes/a", &record));
        approve(&mine, &id);
        let file = ask_files(&mine).remove(0);
        let saved = std::fs::read_to_string(&file).unwrap();
        put(&board, "/notes/a", &record).unwrap();
        assert!(!file.exists(), "the write removes its ask record");
        scenario.write("notes/a.json", Item::Deleted);
        let name = file.file_name().unwrap().display().to_string();
        mine.write(&format!("effects/credential/{name}"), Item::File(&saved));
        if late {
            at(&mut board, start() + DAY + Duration::from_secs(1));
            asked_again(put(&board, "/notes/a", &record), &id);
            assert!(!scenario.workdir().join("notes/a.json").exists());
        } else {
            // The accepted bound: a restored record replays inside its lapse.
            at(&mut board, start() + DAY - Duration::from_secs(60));
            put(&board, "/notes/a", &record).unwrap();
            assert!(holds_token(&scenario, "notes/a.json", &token));
        }
    }
}

/// A personal board whose puts commit, so a test can read which files one
/// commit holds.
fn committing() -> Scenario {
    let scenario = Scenario::new();
    let config = r#"{"$type": "board/config/v1"}"#;
    scenario.identified();
    scenario.commit(&[(".board/board.json", config)]);
    scenario.write(".board/board.json", Item::File(config));
    scenario
}

#[test]
fn an_ask_whose_personal_board_write_fails_leaves_no_effect_or_ask_record_and_its_twin_files_both_in_one_commit()
 {
    let (scenario, mine, token) = (board(), committing(), secret());
    let board = approving(&scenario, &mine, start());
    let record = note(&token, "a");
    // A file where the ask records' folder goes stops the personal board's
    // write after the target board's lock is released.
    mine.write("effects/credential", Item::File("in the way"));
    assert_ne!(
        put(&board, "/notes/a", &record).unwrap_err().code(),
        Code::SettingsAsked
    );
    assert!(!mine.workdir().join("effects/pending").exists());
    mine.write("effects/credential", Item::Deleted);
    let before = mine.head().unwrap().id;
    let id = asked(put(&board, "/notes/a", &record));
    let head = mine.head().unwrap();
    assert_eq!(head.parents, vec![before]);
    let key = ask_files(&mine).remove(0);
    let key = key.file_name().unwrap().display().to_string();
    assert!(
        head.files
            .contains_key(&format!("effects/pending/{id}.json"))
    );
    assert!(
        head.files
            .contains_key(&format!("effects/credential/{key}"))
    );
}

/// A note of `total` bytes of 79-byte lines with `token` starting at byte
/// `at`, or of one long line when `long`.
fn text_with(token: &str, at: usize, total: usize, long: bool) -> String {
    let line = if long {
        "x ".repeat(total)
    } else {
        format!("{}\n", "w".repeat(78)).repeat(total / 79 + 1)
    };
    let mut text = line;
    text.truncate(total);
    text.replace_range(at..at + token.len(), token);
    text.push('\n');
    text
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "it reads the statement the owner would sign, to show it holds no byte of the token"
)]
fn the_approval_text_shows_the_record_with_each_token_redacted_wherever_it_sits() {
    let total = 50_000;
    for (where_, at, long) in [
        ("start", 0, false),
        ("end", total - 40, false),
        ("window edge", 19_990, false),
        ("long line", 30_001, true),
    ] {
        let (scenario, mine, token) = (board(), personal(), secret());
        let board = approving(&scenario, &mine, start());
        let text = text_with(&token, at, total, long);
        let put = board.put_file(&path("/notes/long.md"), Expect::Any, text.as_bytes());
        let effect = pending(&mine, &asked(put));
        let shown = effect.text.clone().unwrap();
        assert!(shown.contains("[redacted: github-pat]"), "{where_}");
        assert!(!leaks(shown.as_bytes(), &token), "{where_}");
        let approval = effect.approval();
        assert!(approval.starts_with(&format!("{APPROVAL_HEADER}\n")));
        assert!(!leaks(approval.as_bytes(), &token), "{where_}");
        assert!(!leaks(&every_byte(mine.workdir()), &token), "{where_}");
    }
}

#[test]
fn bytes_that_are_not_utf8_or_too_long_to_show_are_refused_before_any_effect_and_a_short_twin_asks()
{
    let (scenario, mine, token) = (board(), personal(), secret());
    let board = approving(&scenario, &mine, start());
    let mut bytes = format!("export GH={token}\n").into_bytes();
    bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
    let error = board.put_file(&path("/notes/a.md"), Expect::Any, &bytes);
    assert_eq!(error.unwrap_err().code(), Code::JsonNotUtf8);
    let long = format!("{}export GH={token}\n", "plain line\n".repeat(100_000));
    let error = board.put_file(&path("/notes/b.md"), Expect::Any, long.as_bytes());
    let error = error.unwrap_err();
    assert_eq!(error.code(), Code::JsonTooLarge, "{error}");
    assert!(error.to_string().contains("too long to approve"), "{error}");
    assert!(!mine.workdir().join("effects").exists());
    let short = format!("export GH={token}\n");
    asked(board.put_file(&path("/notes/c.md"), Expect::Any, short.as_bytes()));
}
