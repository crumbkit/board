//! Credential scanning on the command line: `board sync` scans outgoing
//! commits before pushing, `board put --file` scans bytes before uploading
//! to a configured attachment store, and local `board put` writes cleanly
//! without invoking gitleaks.

use std::ffi::OsString;
use std::path::Path;

use board_scenario::credentials::{aws, decodable, github, percent};
use board_scenario::{Item, Scenario};
use serde_json::json as json_value;

use super::sync::{clones, empty_remote};
use super::{board, board_environment, json, text};

/// The absolute path of the real gitleaks on the PATH these tests run
/// with, which a test names because Board never searches `PATH` for it.
pub(crate) fn gitleaks() -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join("gitleaks"))
        .find(|program| program.is_file())
        .expect("the tests need gitleaks on PATH");
    found.into_os_string()
}

fn scanned(
    directory: &Path,
    program: OsString,
    cache: Option<&Path>,
    arguments: &[&str],
    stdin: &[u8],
) -> board_cli::report::Output {
    let environment = board_plugin::Environment {
        gitleaks: Some(program),
        ..board_plugin::Environment::default()
    };
    board_environment(directory, cache, None, environment, arguments, stdin)
}

fn run_sync(directory: &Path, program: OsString, arguments: &[&str]) -> board_cli::report::Output {
    let cache = directory.join("../cache");
    scanned(directory, program, Some(&cache), arguments, b"")
}

fn git(directory: &Path, arguments: &[&str]) {
    let ran = std::process::Command::new("git")
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=Board Test",
            "-c",
            "user.email=board@example.com",
        ])
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "git {arguments:?}: {}",
        text(&ran.stderr)
    );
}

#[test]
fn board_sync_refuses_pushing_a_credential_in_blob_message_path_or_encoded_and_never_echoes_it() {
    let (remote, a, _) = clones();
    let before = remote.head().unwrap().id;
    let token = github();
    let record = json_value!({"$type": "lr/project/v1", "token": token}).to_string();
    let cache = a.workdir().join("../cache");
    let put = scanned(
        a.workdir(),
        gitleaks(),
        Some(&cache),
        &["put", "/projects/s"],
        record.as_bytes(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));

    for args in [&["sync"][..], &["sync", "--json"][..]] {
        let ran = run_sync(a.workdir(), gitleaks(), args);
        assert_eq!(ran.code, 1, "{args:?}");
        let combined = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
        assert!(combined.contains("board::sync::credential"), "{combined}");
        assert!(combined.contains("github-pat"), "{combined}");
        assert!(combined.contains("projects/s.json"), "{combined}");
        assert!(!combined.contains(&token), "{combined}");
        assert_eq!(remote.head().unwrap().id, before);
    }

    // Commit message, file path, base64, and URL-encoded credentials.
    for (label, setup) in [
        (
            "message",
            Box::new(|clone: &Scenario, secret: &str| {
                clone.write("notes/m.md", Item::File("plain\n"));
                git(clone.workdir(), &["add", "notes/m.md"]);
                git(
                    clone.workdir(),
                    &["commit", "-q", "-m", &format!("msg {secret}")],
                );
            }) as Box<dyn Fn(&Scenario, &str)>,
        ),
        (
            "path",
            Box::new(|clone: &Scenario, secret: &str| {
                let name = format!("notes/{secret}.md");
                clone.write(&name, Item::File("plain\n"));
                git(clone.workdir(), &["add", &name]);
                git(clone.workdir(), &["commit", "-q", "-m", "add note"]);
            }),
        ),
        (
            "base64",
            Box::new(|clone: &Scenario, secret: &str| {
                clone.write("notes/b64.md", Item::File(&format!("key={secret}\n")));
                git(clone.workdir(), &["add", "notes/b64.md"]);
                git(clone.workdir(), &["commit", "-q", "-m", "add b64"]);
            }),
        ),
        (
            "url-encoded",
            Box::new(|clone: &Scenario, secret: &str| {
                clone.write("notes/url.md", Item::File(&format!("v: {secret}\n")));
                git(clone.workdir(), &["add", "notes/url.md"]);
                git(clone.workdir(), &["commit", "-q", "-m", "add url"]);
            }),
        ),
    ] {
        let (remote, c, _) = clones();
        let before = remote.head().unwrap().id;
        let secret = match label {
            "base64" => decodable(aws),
            "url-encoded" => percent(&github()),
            _ => github(),
        };
        setup(&c, &secret);
        let ran = run_sync(c.workdir(), gitleaks(), &["sync", "--json"]);
        assert_eq!(ran.code, 1, "{label}: {}", text(&ran.stdout));
        let failure = json(&ran);
        assert_eq!(
            failure["code"], "board::sync::credential",
            "{label}: {failure}"
        );
        let combined = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
        assert!(!combined.contains(&secret), "{label}: {combined}");
        assert_eq!(remote.head().unwrap().id, before, "{label}");
    }
}

#[test]
fn board_sync_refuses_first_push_to_empty_remote_with_credential_and_guarded_sync_scans() {
    let (remote, c) = empty_remote();
    let token = github();
    let cache = c.workdir().join("../cache");
    let put = scanned(
        c.workdir(),
        gitleaks(),
        Some(&cache),
        &["put", "/notes/first.md", "--file"],
        format!("export GH={token}\n").as_bytes(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let ran = run_sync(c.workdir(), gitleaks(), &["sync", "--json"]);
    assert_eq!(ran.code, 1, "{}", text(&ran.stdout));
    assert_eq!(json(&ran)["code"], "board::sync::credential");
    assert!(remote.head().is_none());

    // Guarded sync runs the credential scan too.
    let (remote, a, _) = clones();
    let before = remote.head().unwrap().id;
    let cache = a.workdir().join("../cache");
    let put = scanned(
        a.workdir(),
        gitleaks(),
        Some(&cache),
        &["put", "/notes/g.md", "--file"],
        format!("export GH={token}\n").as_bytes(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let ran = run_sync(
        a.workdir(),
        gitleaks(),
        &["sync", "--guarded", "--branch", "main", "--json"],
    );
    assert_eq!(ran.code, 1, "{}", text(&ran.stdout));
    assert_eq!(json(&ran)["code"], "board::sync::credential");
    assert_eq!(remote.head().unwrap().id, before);
}

#[test]
fn board_sync_fails_closed_when_gitleaks_is_missing_or_cache_is_absent_and_skips_when_not_pushing()
{
    let (remote, a, _) = clones();
    let before = remote.head().unwrap().id;
    let empty = tempfile::tempdir().unwrap();
    let missing = empty.path().join("gitleaks").into_os_string();

    // 0 outgoing commits -> succeeds even with missing gitleaks!
    let ran = run_sync(a.workdir(), missing.clone(), &["sync", "--json"]);
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));

    // Commit a clean record locally (succeeds without gitleaks!).
    let record = r#"{"$type": "lr/project/v1"}"#;
    let put = scanned(
        a.workdir(),
        missing.clone(),
        None,
        &["put", "/projects/a"],
        record.as_bytes(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));

    // --no-push succeeds even with missing gitleaks!
    let ran = run_sync(
        a.workdir(),
        missing.clone(),
        &["sync", "--no-push", "--json"],
    );
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));

    // Pushing with missing gitleaks fails closed as board::sync::unscanned!
    let ran = run_sync(a.workdir(), missing, &["sync", "--json"]);
    assert_eq!(ran.code, 1, "{}", text(&ran.stdout));
    assert_eq!(json(&ran)["code"], "board::sync::unscanned");
    assert_eq!(remote.head().unwrap().id, before);

    // Pushing with no cache folder fails closed as board::sync::unscanned!
    let ran = scanned(a.workdir(), gitleaks(), None, &["sync", "--json"], b"");
    assert_eq!(ran.code, 1, "{}", text(&ran.stdout));
    assert_eq!(json(&ran)["code"], "board::sync::unscanned");
    assert_eq!(remote.head().unwrap().id, before);

    // Pushing with real gitleaks and cache folder succeeds and uses cache/board/gitleaks!
    let held = tempfile::tempdir().unwrap();
    let cache = held.path().join("cache");
    let ran = scanned(
        a.workdir(),
        gitleaks(),
        Some(&cache),
        &["sync", "--json"],
        b"",
    );
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    assert!(cache.join("board/gitleaks").is_dir());
    assert_ne!(remote.head().unwrap().id, before);
}

#[test]
fn local_puts_succeed_without_gitleaks_and_remote_store_upload_still_scans() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let empty = tempfile::tempdir().unwrap();
    let missing = empty.path().join("gitleaks").into_os_string();
    let token = github();
    let record = json_value!({"$type": "lr/task/v1", "title": format!("t {token}")}).to_string();

    // Plain put, batch, local --file, and --as-is all write without gitleaks or cache.
    for (args, input) in [
        (&["put", "/tasks/a"][..], record.clone()),
        (
            &["put", "--batch"][..],
            format!("{{\"path\": \"/tasks/b\", \"record\": {record}}}\n"),
        ),
        (
            &["put", "/notes/c.md", "--file"][..],
            format!("# Note\n\nexport GH={token}\n"),
        ),
        (
            &["put", "/notes/d", "--as-is"][..],
            format!("not json {token}\n"),
        ),
    ] {
        let ran = scanned(
            scenario.workdir(),
            missing.clone(),
            None,
            args,
            input.as_bytes(),
        );
        assert_eq!(ran.code, 0, "{args:?}: {}", text(&ran.stderr));
    }

    // With a configured store, put --file uploads binary/large bytes and scans before upload!
    let store_config = json_value!({
        "$type": "board/config/v1",
        "commit_on_put": false,
        "store": {"backend": "directory", "location": "objects"},
    });
    scenario.write(".board/board.json", Item::File(&store_config.to_string()));
    let cache = scenario.workdir().join("../cache");
    let mut binary_secret = b"\xff\xfe\n".to_vec();
    binary_secret.extend_from_slice(format!("export GH={token}\n").as_bytes());
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        Some(&cache),
        &["put", "/notes/att.bin", "--file", "--json"],
        &binary_secret,
    );
    assert_eq!(ran.code, 1, "{}", text(&ran.stdout));
    assert_eq!(json(&ran)["code"], "board::put::credential");
    assert!(!text(&ran.stdout).contains(&token));
    assert!(!scenario.workdir().join("objects").exists());

    // Without gitleaks, remote store upload fails closed as board::put::unscanned.
    let ran = scanned(
        scenario.workdir(),
        missing,
        Some(&cache),
        &["put", "/notes/att.bin", "--file", "--json"],
        b"\xff\xfeplain",
    );
    assert_eq!(ran.code, 1, "{}", text(&ran.stdout));
    assert_eq!(json(&ran)["code"], "board::put::unscanned");
    assert!(!scenario.workdir().join("objects").exists());
}
