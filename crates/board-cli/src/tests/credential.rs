//! `board put`'s credential scan on the command line: a batch line holding
//! a token is refused without printing it, the run refuses when gitleaks is
//! missing, and only the owner's put outside a batch takes
//! `--allow-credential`. The approval itself is tested in board-ops.

use std::ffi::OsString;
use std::path::Path;

use super::{board, board_environment, text};

/// A GitHub token that gitleaks flags, made for this run.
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

/// The absolute path of the real gitleaks on the PATH these tests run
/// with, which a test names because Board never searches `PATH` for it.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the gitleaks it runs, as a person's shell would"
)]
fn gitleaks() -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join("gitleaks"))
        .find(|program| program.is_file())
        .expect("the tests need gitleaks on PATH");
    found.into_os_string()
}

/// `board <arguments>` in `directory` with a cache, so its writes are
/// scanned, running the gitleaks at `program`, as `plugin` when one is
/// named. `PATH` holds no gitleaks.
fn scanned(
    directory: &Path,
    program: OsString,
    plugin: Option<&str>,
    arguments: &[&str],
    stdin: &[u8],
) -> crate::report::Output {
    let cache = directory.join("../cache");
    let environment = board_plugin::Environment {
        gitleaks: Some(program),
        plugin: plugin.map(OsString::from),
        ..board_plugin::Environment::default()
    };
    board_environment(directory, Some(&cache), None, environment, arguments, stdin)
}

fn task(title: &str, token: &str) -> String {
    format!(r#"{{"$type": "lr/task/v1", "title": "{title} {token}"}}"#)
}

#[test]
fn a_batch_line_holding_a_token_refuses_the_batch_naming_the_line_and_never_the_token() {
    let (scenario, token) = (board(), secret());
    let batch = format!(
        "{{\"path\": \"/tasks/a\", \"record\": {}}}\n{{\"path\": \"/tasks/b\", \"record\": {}}}\n",
        task("a", "plain"),
        task("b", &token)
    );
    let arguments = ["put", "--batch", "--json"];
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        None,
        &arguments,
        batch.as_bytes(),
    );
    let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
    assert_ne!(ran.code, 0);
    assert!(
        stdout.contains("board::put::credential"),
        "{stdout}{stderr}"
    );
    assert!(!stdout.contains(&token) && !stderr.contains(&token));
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    assert!(!scenario.workdir().join("tasks/b.json").exists());
}

#[test]
fn a_put_that_needs_a_scan_with_gitleaks_missing_is_refused_as_unscanned() {
    let scenario = board();
    // The put writes without committing, so it needs no git identity.
    scenario.write(
        ".board/board.json",
        board_scenario::Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    // A scratch directory that holds no gitleaks.
    let empty = tempfile::tempdir().unwrap();
    let empty = empty.path().join("gitleaks");
    let record = task("a", &secret());
    let arguments = ["put", "/tasks/a"];
    let ran = scanned(
        scenario.workdir(),
        empty.into_os_string(),
        None,
        &arguments,
        record.as_bytes(),
    );
    assert_ne!(ran.code, 0);
    assert!(
        text(&ran.stderr).contains("board::put::unscanned"),
        "{}",
        text(&ran.stderr)
    );
    assert!(!scenario.workdir().join("tasks/a.json").exists());
}

#[test]
fn allow_credential_is_refused_in_a_batch_and_under_a_plugin() {
    let scenario = board();
    let batch = ["put", "--batch", "--allow-credential", "github-pat"];
    let ran = scanned(scenario.workdir(), gitleaks(), None, &batch, b"");
    assert_ne!(ran.code, 0);
    assert!(
        text(&ran.stderr).contains("--allow-credential"),
        "{}",
        text(&ran.stderr)
    );
    let put = ["put", "/tasks/a", "--allow-credential", "github-pat"];
    let record = task("a", "plain");
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        Some("notes"),
        &put,
        record.as_bytes(),
    );
    assert_ne!(ran.code, 0);
    assert!(
        text(&ran.stderr).contains("board::settings::from_plugin"),
        "{}",
        text(&ran.stderr)
    );
    assert!(!scenario.workdir().join("tasks/a.json").exists());
}
