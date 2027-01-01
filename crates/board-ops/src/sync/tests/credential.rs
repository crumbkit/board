//! Pre-push credential scanning for `board sync`: outgoing commits are scanned
//! for credentials in file blobs, commit messages, file paths, and encoded or
//! layered-escaped forms before any `git push` runs, failing closed and never
//! echoing matched secrets.

use std::time::Duration;

use board_model::{Code, MAX_RECORD_BYTES, ObjectId};
use board_scenario::credentials::{above, aws, decodable, doubled, github, percent, xghp};
use board_scenario::{Item, Scenario};
use board_tree::{BeforePush, Guard, SyncMode};
use serde_json::json;

use super::{BASE, CONFIG, PROJECT, clone, git, path, remote, remote_commit};
use crate::gitleaks::Gitleaks;
use crate::sync::{CredentialLocation, SyncError};
use crate::{Board, Credentials, Expect};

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

fn scanning(scenario: &Scenario) -> Board {
    let mut board = crate::tests::open(scenario);
    board.scan_with(credentials(scenario, gitleaks(), Duration::from_secs(30)));
    board
}

fn shown(error: &SyncError) -> String {
    let refusal = error.refusal();
    let fields = serde_json::Value::Object(refusal.fields.clone());
    format!("{error} {} {fields}", refusal.hint.unwrap_or_default())
}

fn short(id: ObjectId) -> String {
    let hex = id.to_string();
    hex[..12].to_owned()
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

fn empty_remote_clone() -> (Scenario, Scenario) {
    let remote = Scenario::new();
    remote.accepting_pushes();
    let clone = Scenario::new();
    let config = format!(
        "[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
         [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n",
        remote.path()
    );
    clone.write(".git/config", Item::Appended(&config));
    clone.identified();
    let first = clone.commit(&BASE);
    for (file, text) in BASE {
        clone.write(file, Item::File(text));
    }
    clone.track(first);
    (remote, clone)
}

fn private_key() -> String {
    above(0.0, || {
        let directory = tempfile::tempdir().unwrap();
        let key = directory.path().join("key");
        let made = std::process::Command::new("/usr/bin/ssh-keygen")
            .args([
                "-q", "-t", "ecdsa", "-b", "256", "-N", "", "-C", "test", "-f",
            ])
            .arg(&key)
            .status()
            .unwrap();
        assert!(made.success());
        std::fs::read_to_string(key).unwrap()
    })
}

#[test]
fn sync_refuses_pushing_a_blob_holding_a_credential_without_echoing_it_and_clean_twin_pushes() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    let token = github();
    let record = json!({"$type": "lr/project/v1", "token": token}).to_string();
    let made = scanning(&a)
        .put(&path("/projects/secret"), Expect::Absent, record.as_bytes())
        .unwrap()
        .commit
        .unwrap();
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    let text = shown(&error);
    assert!(!text.contains(&token), "{text}");
    assert!(text.contains("github-pat"), "{text}");
    assert!(text.contains(&short(made)), "{text}");
    assert!(text.contains("projects/secret.json"), "{text}");
    assert_eq!(remote.head().unwrap().id, before);

    // Clean twin pushes.
    let b = clone(&remote);
    let clean = scanning(&b)
        .put(&path("/projects/clean"), Expect::Absent, PROJECT.as_bytes())
        .unwrap()
        .commit
        .unwrap();
    let synced = scanning(&b).sync(true, board_tree::GIT_DEADLINE).unwrap();
    assert!(synced.pushed);
    assert_eq!(remote.head().unwrap().id, clean);
}

#[test]
fn sync_refuses_a_credential_in_a_commit_message_or_file_path_without_echoing_either() {
    // Commit message holding a credential.
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    let token = github();
    a.write("projects/a.json", Item::File(PROJECT));
    git(a.workdir(), &["add", "projects/a.json"], "");
    git(
        a.workdir(),
        &["commit", "-q", "-m", &format!("add note {token}")],
        "",
    );
    let made = a.head().unwrap().id;
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(matches!(
        error,
        SyncError::Credential(ref found) if matches!(found.location, CredentialLocation::Message { .. })
    ));
    let text = shown(&error);
    assert!(!text.contains(&token), "{text}");
    assert!(text.contains("github-pat"), "{text}");
    assert!(text.contains(&short(made)), "{text}");
    assert_eq!(remote.head().unwrap().id, before);

    // File path holding a credential (and also blob holding one: path is
    // reported without echoing the path or either token).
    let b = clone(&remote);
    let path_token = github();
    let blob_token = github();
    let file = format!("notes/{path_token}.md");
    b.write(&file, Item::File(&format!("token={blob_token}\n")));
    git(b.workdir(), &["add", &file], "");
    git(b.workdir(), &["commit", "-q", "-m", "add note"], "");
    let error = scanning(&b)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(matches!(
        error,
        SyncError::Credential(ref found) if found.location == CredentialLocation::Path
    ));
    let text = shown(&error);
    assert!(!text.contains(&path_token), "{text}");
    assert!(!text.contains(&blob_token), "{text}");
    assert!(text.contains("github-pat"), "{text}");
    assert_eq!(remote.head().unwrap().id, before);
}

#[test]
fn sync_refuses_encoded_layered_escaped_and_excessively_escaped_secrets() {
    let cases: [(&str, String, &str); 5] = [
        (
            "base64 GitHub token",
            format!("v: {}\n", decodable(xghp)),
            "github-pat",
        ),
        (
            "URL-encoded GitHub token",
            format!("v: {}\n", percent(&github())),
            "github-pat",
        ),
        (
            "doubled \\u-escaped GitHub token in JSON",
            json!({"$type": "lr/project/v1", "v": doubled(&github())}).to_string(),
            "github-pat",
        ),
        (
            "AWS key after escaped newline in JSON",
            json!({"$type": "lr/project/v1", "v": format!("x\n{}", aws())}).to_string(),
            "aws",
        ),
        (
            "line escaped past decode limit",
            format!("x{}n\n", "\\".repeat(16)),
            "board-escape-depth",
        ),
    ];
    for (label, content, expected_rule) in cases {
        let remote = remote();
        let before = remote.head().unwrap().id;
        let a = clone(&remote);
        scanning(&a)
            .put_file(
                &path("/notes/encoded.txt"),
                Expect::Absent,
                content.as_bytes(),
            )
            .unwrap();
        let error = scanning(&a)
            .sync(true, board_tree::GIT_DEADLINE)
            .unwrap_err();
        assert_eq!(error.code(), Code::SyncCredential, "{label}: {error}");
        assert!(
            matches!(&error, SyncError::Credential(found) if found.rule.contains(expected_rule)),
            "{label}: {error:?}"
        );
        assert_eq!(remote.head().unwrap().id, before, "{label}");
    }
}

#[test]
fn sync_refuses_a_secret_added_in_an_earlier_outgoing_commit_and_deleted_in_a_later_one() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    let token = github();
    let first = scanning(&a)
        .put_file(
            &path("/notes/leaked.md"),
            Expect::Absent,
            format!("export GH={token}\n").as_bytes(),
        )
        .unwrap()
        .commit
        .unwrap();
    // Later commit overwrites with clean text; earlier commit is still pushed!
    scanning(&a)
        .put_file(&path("/notes/leaked.md"), Expect::Any, b"clean\n")
        .unwrap();
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    let text = shown(&error);
    assert!(!text.contains(&token), "{text}");
    assert!(text.contains(&short(first)), "{text}");
    assert_eq!(remote.head().unwrap().id, before);
}

#[test]
fn sync_refuses_a_credential_on_first_push_to_an_empty_remote() {
    let (remote, a) = empty_remote_clone();
    let token = github();
    scanning(&a)
        .put_file(
            &path("/notes/first.md"),
            Expect::Absent,
            format!("export GH={token}\n").as_bytes(),
        )
        .unwrap();
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(!shown(&error).contains(&token));
    assert!(remote.head().is_none(), "remote branch must not be created");
}

#[test]
fn sync_fails_closed_when_gitleaks_is_missing_broken_cacheless_skipped_or_blob_too_large() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    scanning(&a)
        .put(&path("/projects/a"), Expect::Absent, PROJECT.as_bytes())
        .unwrap();

    // Missing binary.
    let absent = tempfile::tempdir().unwrap();
    let missing = absent
        .path()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    let mut board = crate::tests::open(&a);
    board.scan_with(credentials(&a, missing, Duration::from_secs(30)));
    let error = board.sync(true, board_tree::GIT_DEADLINE).unwrap_err();
    assert_eq!(error.code(), Code::SyncUnscanned, "{error}");
    assert_eq!(remote.head().unwrap().id, before);

    // Missing cache folder.
    let mut board = crate::tests::open(&a);
    board.scan_with(Credentials {
        gitleaks: Gitleaks::without_cache(gitleaks(), Vec::new(), Duration::from_secs(30)),
    });
    let error = board.sync(true, board_tree::GIT_DEADLINE).unwrap_err();
    assert_eq!(error.code(), Code::SyncUnscanned, "{error}");
    assert_eq!(remote.head().unwrap().id, before);

    // Canary skipped (exit 0 without reporting check token) / unreadable / too old / exited 1.
    for (version, script, why) in [
        ("8.26.1", "exit 0", "is older than 8.27.0"),
        ("8.30.1", "exit 0", "did not report the check token"),
        ("8.30.1", "exit 1", "gitleaks exited with 1"),
        (
            "8.30.1",
            "printf 'bad' > \"$report\"; exit 3",
            "gitleaks's report could not be read",
        ),
    ] {
        let (_fake, program) = fake_gitleaks(version, script);
        let mut board = crate::tests::open(&a);
        board.scan_with(credentials(&a, program, Duration::from_secs(30)));
        let error = board.sync(true, board_tree::GIT_DEADLINE).unwrap_err();
        assert_eq!(error.code(), Code::SyncUnscanned, "{why}: {error}");
        assert!(error.to_string().contains(why), "{why}: {error}");
        assert_eq!(remote.head().unwrap().id, before);
    }

    // Timeout.
    let mut board = crate::tests::open(&a);
    board.scan_with(credentials(&a, gitleaks(), Duration::from_nanos(1)));
    let error = board.sync(true, board_tree::GIT_DEADLINE).unwrap_err();
    assert_eq!(error.code(), Code::SyncUnscanned, "{error}");
    assert_eq!(remote.head().unwrap().id, before);

    // Oversized blob committed directly via git (> MAX_RECORD_BYTES) fails closed.
    let b = clone(&remote);
    let oversized = vec![b'a'; MAX_RECORD_BYTES + 1];
    b.write("notes/huge.txt", Item::Bytes(&oversized));
    git(b.workdir(), &["add", "notes/huge.txt"], "");
    git(b.workdir(), &["commit", "-q", "-m", "huge"], "");
    let error = scanning(&b)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncUnscanned, "{error}");
    assert!(error.to_string().contains("scan limit"), "{error}");
    assert_eq!(remote.head().unwrap().id, before);
}

#[test]
fn sync_no_push_and_sync_with_zero_outgoing_commits_do_not_invoke_gitleaks() {
    let remote = remote();
    let a = clone(&remote);
    let log_dir = tempfile::tempdir().unwrap();
    let log = log_dir.path().join("gitleaks-calls.log");
    let script = format!("echo called >> '{}'\nexit 1", log.display());
    let (_fake, program) = fake_gitleaks("8.30.1", &script);
    let mut board = crate::tests::open(&a);
    board.scan_with(credentials(&a, program.clone(), Duration::from_secs(30)));

    // 0 outgoing commits with push = true: does not invoke gitleaks.
    let synced = board.sync(true, board_tree::GIT_DEADLINE).unwrap();
    assert!(!synced.pushed);
    assert!(!log.exists(), "gitleaks ran with 0 outgoing commits");

    // Local commit + push = false (--no-push): does not invoke gitleaks.
    board
        .put(&path("/projects/a"), Expect::Absent, PROJECT.as_bytes())
        .unwrap();
    let synced = board.sync(false, board_tree::GIT_DEADLINE).unwrap();
    assert!(!synced.pushed);
    assert!(!log.exists(), "gitleaks ran with push = false");

    // Now push = true with 1 outgoing commit MUST invoke gitleaks (and fail closed).
    let error = board.sync(true, board_tree::GIT_DEADLINE).unwrap_err();
    assert_eq!(error.code(), Code::SyncUnscanned, "{error}");
    assert!(log.exists(), "gitleaks did not run before push");
}

#[test]
fn guarded_sync_runs_both_the_guard_and_the_credential_scan_before_pushing() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    let token = github();
    let record = json!({"$type": "lr/project/v1", "token": token}).to_string();
    scanning(&a)
        .put(&path("/projects/s"), Expect::Absent, record.as_bytes())
        .unwrap();

    // Guard holds -> SyncHeld (nothing pushed).
    let mut guard_calls = 0;
    let mut before_push = |_: &board_tree::Pushing| {
        guard_calls += 1;
        BeforePush::Hold
    };
    let mut guard = Guard {
        branch: "main".to_owned(),
        before_push: &mut before_push,
    };
    let error = scanning(&a)
        .sync_in(
            SyncMode::Guarded(&mut guard),
            true,
            board_tree::GIT_DEADLINE,
        )
        .unwrap_err();
    assert_eq!(guard_calls, 1);
    assert_eq!(error.code(), Code::SyncHeld, "{error}");
    assert_eq!(remote.head().unwrap().id, before);

    // Guard allows -> credential scan runs and refuses with SyncCredential!
    let mut guard_calls = 0;
    let mut before_push = |_: &board_tree::Pushing| {
        guard_calls += 1;
        BeforePush::Push
    };
    let mut guard = Guard {
        branch: "main".to_owned(),
        before_push: &mut before_push,
    };
    let error = scanning(&a)
        .sync_in(
            SyncMode::Guarded(&mut guard),
            true,
            board_tree::GIT_DEADLINE,
        )
        .unwrap_err();
    assert_eq!(guard_calls, 1);
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(!shown(&error).contains(&token));
    assert_eq!(remote.head().unwrap().id, before);

    // Clean twin: both guard and credential scan pass, and push succeeds.
    let b = clone(&remote);
    let clean = scanning(&b)
        .put(&path("/projects/c"), Expect::Absent, PROJECT.as_bytes())
        .unwrap()
        .commit
        .unwrap();
    let mut guard_calls = 0;
    let mut before_push = |_: &board_tree::Pushing| {
        guard_calls += 1;
        BeforePush::Push
    };
    let mut guard = Guard {
        branch: "main".to_owned(),
        before_push: &mut before_push,
    };
    let synced = scanning(&b)
        .sync_in(
            SyncMode::Guarded(&mut guard),
            true,
            board_tree::GIT_DEADLINE,
        )
        .unwrap();
    assert_eq!(guard_calls, 1);
    assert!(synced.pushed);
    assert_eq!(remote.head().unwrap().id, clean);
}

#[test]
fn sync_ignores_preexisting_remote_credential_on_unrelated_edit_but_catches_completed_private_key()
{
    let key = private_key();
    let lines: Vec<&str> = key.lines().collect();
    let partial = format!("# Key\n\n{}\n", lines[..lines.len() - 1].join("\n"));
    let whole = format!("# Key\n\n{key}");

    // Remote holds partial private key (no END line); outgoing commit completes it -> refused!
    let remote = remote();
    remote_commit(&remote, &[("notes/key.md", &partial)]);
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    scanning(&a)
        .put_file(&path("/notes/key.md"), Expect::Any, whole.as_bytes())
        .unwrap();
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(error.to_string().contains("private-key"), "{error}");
    assert_eq!(remote.head().unwrap().id, before);

    // Remote already holds whole private key; outgoing commit edits another line -> allowed!
    let remote2 = super::remote();
    remote_commit(&remote2, &[("notes/key.md", &whole)]);
    let b = clone(&remote2);
    let edited = format!("# Edited heading\n\n{key}");
    let made = scanning(&b)
        .put_file(&path("/notes/key.md"), Expect::Any, edited.as_bytes())
        .unwrap()
        .commit
        .unwrap();
    let synced = scanning(&b).sync(true, board_tree::GIT_DEADLINE).unwrap();
    assert!(synced.pushed);
    assert_eq!(remote2.head().unwrap().id, made);
}

#[test]
fn sync_ignores_gitleaks_allow_comments_in_outgoing_commits() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    let token = github();
    let marked = format!("export GH={token} # gitleaks:allow\n");
    scanning(&a)
        .put_file(&path("/notes/marked.md"), Expect::Absent, marked.as_bytes())
        .unwrap();
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(!shown(&error).contains(&token));
    assert_eq!(remote.head().unwrap().id, before);
}

#[test]
fn sync_with_clean_commit_ignores_config_file_in_board_working_tree() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    let token = github();
    a.write(
        ".gitleaks.toml",
        Item::File("[allowlist]\npaths = ['''.*''']\n"),
    );
    let text = format!("export GH={token}\n");
    scanning(&a)
        .put_file(&path("/notes/s.md"), Expect::Absent, text.as_bytes())
        .unwrap();
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert_eq!(remote.head().unwrap().id, before);
    let _ = CONFIG;
}
