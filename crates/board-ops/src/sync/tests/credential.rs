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
use crate::gitleaks::ScanInput;
use crate::sync::credential::Holds;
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

#[test]
fn scan_input_separates_parts_so_multiline_rules_cannot_cross_parts_and_held_stays_accurate() {
    let mut input = ScanInput::default();
    input.add(Holds::Message { commit: 0 }, "api_key =", &[]);
    input.add(
        Holds::File { commit: 0, file: 0 },
        "aB9xK2mQ7pR4vT8wZ1yC6nF3jL5hD0eS\nkept-1\nkept-2\n",
        &["kept-1\nkept-2\n".to_owned()],
    );
    assert_eq!(
        std::str::from_utf8(&input.bytes).unwrap(),
        "api_key =\nboard\naB9xK2mQ7pR4vT8wZ1yC6nF3jL5hD0eS\nkept-1\nkept-2\n"
    );
    let first = input.part(1).unwrap();
    assert_eq!(first.holds, Holds::Message { commit: 0 });
    assert_eq!(first.start, 1);
    assert!(
        input.part(2).is_none(),
        "separator line must not be in a part"
    );
    let second = input.part(3).unwrap();
    assert_eq!(second.holds, Holds::File { commit: 0, file: 0 });
    assert_eq!(second.start, 3);
    // Lines 4..=5 in combined stream map to part-local lines 2..=3 ("kept-1", "kept-2").
    assert!(second.held(2, 3));
    assert!(!second.held(1, 2));
    assert!(!second.held(3, 4));

    // Real gitleaks must NOT report a cross-part generic-api-key match.
    let scratch = Scenario::new();
    let runner = credentials(&scratch, gitleaks(), Duration::from_secs(30)).gitleaks;
    let reported = runner.stdin(&input.bytes).unwrap();
    assert!(
        reported.is_empty(),
        "cross-part match reported: {reported:?}"
    );
}

#[test]
fn sync_catches_a_credential_in_an_added_submodule_gitlink_path() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    let token = github();
    let sub_path = format!("deps/{token}");
    let sub_oid = "1111111111111111111111111111111111111111";
    git(
        a.workdir(),
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{sub_oid},{sub_path}"),
        ],
        "",
    );
    git(a.workdir(), &["commit", "-q", "-m", "add submodule"], "");
    let error = scanning(&a)
        .sync(true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(matches!(
        error,
        SyncError::Credential(ref found) if found.location == CredentialLocation::Path
    ));
    let text = shown(&error);
    assert!(!text.contains(&token), "{text}");
    assert_eq!(remote.head().unwrap().id, before);
}

#[test]
fn accept_rewrite_mode_refuses_credential_and_pushes_clean_commit() {
    let remote = remote();
    let initial = remote.head().unwrap().id;
    let extra = remote_commit(&remote, &[("projects/old.json", PROJECT)]);
    let a = clone(&remote);
    let b = clone(&remote);
    // Rewind the remote back to `initial` (dropping `extra`).
    git(
        remote.workdir(),
        &["update-ref", "refs/heads/main", &initial.to_string()],
        "",
    );
    assert_ne!(initial, extra);

    // Clone `a` commits a secret: AcceptRewrite refuses to push it.
    let token = github();
    let record = json!({"$type": "lr/project/v1", "token": token}).to_string();
    scanning(&a)
        .put(&path("/projects/s"), Expect::Absent, record.as_bytes())
        .unwrap();
    let error = scanning(&a)
        .sync_in(SyncMode::AcceptRewrite, true, board_tree::GIT_DEADLINE)
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(!shown(&error).contains(&token));
    assert_eq!(remote.head().unwrap().id, initial);

    // Clone `b` commits a clean record: AcceptRewrite pushes cleanly.
    let clean = scanning(&b)
        .put(&path("/projects/c"), Expect::Absent, PROJECT.as_bytes())
        .unwrap()
        .commit
        .unwrap();
    let synced = scanning(&b)
        .sync_in(SyncMode::AcceptRewrite, true, board_tree::GIT_DEADLINE)
        .unwrap();
    assert!(synced.pushed);
    assert_eq!(remote.head().unwrap().id, clean);
}

#[test]
fn sync_unless_fetched_scans_and_refuses_unpushed_secret_after_fresh_fetch() {
    let remote = remote();
    let before = remote.head().unwrap().id;
    let a = clone(&remote);
    // Fresh sync populates FETCH_HEAD right now.
    let initial = scanning(&a).sync(true, board_tree::GIT_DEADLINE).unwrap();
    assert!(!initial.pushed);

    // Commit a secret locally while FETCH_HEAD is still fresh.
    let token = github();
    let record = json!({"$type": "lr/project/v1", "token": token}).to_string();
    scanning(&a)
        .put(&path("/projects/secret"), Expect::Absent, record.as_bytes())
        .unwrap();

    // Without push, fresh fetch skips work (0 attempts).
    let skipped = scanning(&a)
        .sync_unless_fetched(
            false,
            Duration::from_secs(60),
            board_tree::GIT_DEADLINE,
            Duration::ZERO,
        )
        .unwrap();
    assert_eq!(skipped.attempts, 0);
    assert!(!skipped.pushed);

    // With push, unpushed commit MUST run full sync and credential scan, refusing!
    let error = scanning(&a)
        .sync_unless_fetched(
            true,
            Duration::from_secs(60),
            board_tree::GIT_DEADLINE,
            Duration::ZERO,
        )
        .unwrap_err();
    assert_eq!(error.code(), Code::SyncCredential, "{error}");
    assert!(!shown(&error).contains(&token));
    assert_eq!(remote.head().unwrap().id, before);
}

#[test]
fn rejected_push_retry_rescans_the_second_rounds_merge_commit() {
    let remote = remote();
    let a = clone(&remote);
    scanning(&a)
        .put(&path("/projects/a"), Expect::Absent, PROJECT.as_bytes())
        .unwrap();

    let log_dir = tempfile::tempdir().unwrap();
    let calls_log = log_dir.path().join("calls.log");
    let round2_input = log_dir.path().join("round2.txt");
    let real = gitleaks();
    // Wrapper logs each stdin call, records stdin of call #2, and delegates to real gitleaks.
    let wrapper_script = format!(
        "#!/bin/sh\n\
         case \"$1\" in version) exec '{real}' \"$@\" ;; esac\n\
         n=0\n\
         [ -f '{calls}' ] && n=$(wc -l < '{calls}' | tr -d ' ')\n\
         n=$((n + 1))\n\
         echo \"$n\" >> '{calls}'\n\
         tmp=$(mktemp)\n\
         cat > \"$tmp\"\n\
         if [ \"$n\" -eq 2 ]; then cp \"$tmp\" '{r2}'; fi\n\
         '{real}' \"$@\" < \"$tmp\"\n\
         status=$?\n\
         rm -f \"$tmp\"\n\
         exit $status\n",
        calls = calls_log.display(),
        r2 = round2_input.display(),
    );
    let fake = Scenario::new();
    fake.write("gitleaks", Item::Executable(&wrapper_script));
    let program = fake
        .workdir()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();

    let mut board = crate::tests::open(&a);
    board.scan_with(credentials(&a, program, Duration::from_secs(30)));

    let mut guard_calls = 0;
    let mut remote_advanced = None;
    let mut before_push = |_: &board_tree::Pushing| {
        guard_calls += 1;
        if guard_calls == 1 {
            // Advance remote between round 1's fetch and push so round 1's push is rejected.
            remote_advanced = Some(remote_commit(&remote, &[("projects/r.json", PROJECT)]));
        }
        BeforePush::Push
    };
    let mut guard = Guard {
        branch: "main".to_owned(),
        before_push: &mut before_push,
    };
    let synced = board
        .sync_in(
            SyncMode::Guarded(&mut guard),
            true,
            board_tree::GIT_DEADLINE,
        )
        .unwrap();
    assert_eq!(guard_calls, 2);
    assert_eq!(synced.attempts, 2);
    assert!(synced.merged && synced.pushed);
    assert_eq!(remote.head().unwrap().id, synced.new);
    assert_ne!(Some(synced.new), remote_advanced);

    let count = std::fs::read_to_string(&calls_log).unwrap().lines().count();
    assert_eq!(count, 2, "gitleaks must run on both round 1 and round 2");
    let round2_payload = std::fs::read_to_string(&round2_input).unwrap();
    assert!(
        round2_payload.contains("board sync: merge"),
        "round 2 scan must include the merge commit message: {round2_payload}"
    );
}

#[test]
fn rejected_push_retry_refuses_to_push_when_second_rounds_scan_fails() {
    let remote = remote();
    let b = clone(&remote);
    scanning(&b)
        .put(&path("/projects/a"), Expect::Absent, PROJECT.as_bytes())
        .unwrap();
    let log_dir = tempfile::tempdir().unwrap();
    let calls = log_dir.path().join("calls.log");
    let real = gitleaks();
    let fail_round2_script = format!(
        "#!/bin/sh\n\
         case \"$1\" in version) exec '{real}' \"$@\" ;; esac\n\
         n=0\n\
         [ -f '{calls}' ] && n=$(wc -l < '{calls}' | tr -d ' ')\n\
         n=$((n + 1))\n\
         echo \"$n\" >> '{calls}'\n\
         if [ \"$n\" -ge 2 ]; then cat > /dev/null; exit 1; fi\n\
         exec '{real}' \"$@\"\n",
        calls = calls.display(),
    );
    let fake = Scenario::new();
    fake.write("gitleaks", Item::Executable(&fail_round2_script));
    let program = fake
        .workdir()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    let mut board = crate::tests::open(&b);
    board.scan_with(credentials(&b, program, Duration::from_secs(30)));
    let mut guard_calls = 0;
    let mut r_tip = None;
    let mut before_push = |_: &board_tree::Pushing| {
        guard_calls += 1;
        if guard_calls == 1 {
            r_tip = Some(remote_commit(&remote, &[("projects/r.json", PROJECT)]));
        }
        BeforePush::Push
    };
    let mut guard = Guard {
        branch: "main".to_owned(),
        before_push: &mut before_push,
    };
    let err = board
        .sync_in(
            SyncMode::Guarded(&mut guard),
            true,
            board_tree::GIT_DEADLINE,
        )
        .unwrap_err();
    assert_eq!(err.code(), Code::SyncUnscanned, "{err}");
    assert_eq!(guard_calls, 2);
    assert_eq!(Some(remote.head().unwrap().id), r_tip);
}
