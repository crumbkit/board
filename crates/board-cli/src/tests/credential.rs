//! `board put`'s credential scan on the command line: a batch line holding
//! a token is refused without printing it, the run refuses when gitleaks is
//! missing, and no flag admits a credential.

use std::ffi::OsString;
use std::path::Path;

use board_scenario::{Item, Scenario};

use super::{board, board_environment, text};

/// The unshown refusal's message up to its reason, the approved text.
const UNSHOWN: &str = "the command failed, and the credential scan of what it printed could not finish, so Board prints none of it: ";

/// The unshown refusal's help, the approved text.
const UNSHOWN_HELP: &str = "install or update gitleaks (`brew install gitleaks`), or run the command again when the machine is less busy";

/// The reason the unshown refusal gives, when `output` printed that
/// refusal and nothing else: three lines on stderr, or one
/// board/failure/v1 document on stdout, which names no fields.
pub(crate) fn unshown_reason(output: &crate::report::Output) -> Option<String> {
    if output.error.as_deref() != Some("board::run::unshown") {
        return None;
    }
    let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
    if stdout.is_empty() {
        let help = format!("\n  help:  {UNSHOWN_HELP}\n  code:  board::run::unshown\n");
        let why = (stderr.strip_prefix("error: "))
            .and_then(|rest| rest.strip_prefix(UNSHOWN))
            .and_then(|rest| rest.strip_suffix(&help))?;
        return (!why.contains('\n')).then(|| why.to_owned());
    }
    let document: serde_json::Value = serde_json::from_str(&stdout).ok()?;
    let why = document["message"]
        .as_str()?
        .strip_prefix(UNSHOWN)?
        .to_owned();
    let expected = serde_json::json!({
        "schema": "board/failure/v1",
        "code": "board::run::unshown",
        "message": format!("{UNSHOWN}{why}"),
        "recovery": {"kind": "hint", "text": UNSHOWN_HELP},
    });
    let one_line = stdout.ends_with('\n') && stdout.trim_end().lines().count() == 1;
    (stderr.is_empty() && one_line && document == expected).then_some(why)
}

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
pub(crate) fn gitleaks() -> OsString {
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
fn put_takes_no_flag_that_admits_a_credential_and_a_put_without_one_writes() {
    let scenario = uncommitted();
    let record = task("a", "plain");
    let flagged = ["put", "/tasks/a", "--allow-credential", "github-pat"];
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        None,
        &flagged,
        record.as_bytes(),
    );
    assert_ne!(ran.code, 0);
    assert!(
        text(&ran.stderr).contains("--allow-credential"),
        "{}",
        text(&ran.stderr)
    );
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    let plain = ["put", "/tasks/a"];
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        None,
        &plain,
        record.as_bytes(),
    );
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    assert!(scenario.workdir().join("tasks/a.json").exists());
}

/// A board whose puts do not commit, so a test needs no git identity.
fn uncommitted() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    scenario
}

#[test]
fn a_scanned_put_keeps_its_scratch_directories_in_boards_own_cache_folder() {
    let scenario = uncommitted();
    let held = tempfile::tempdir().unwrap();
    let cache = held.path().join("cache");
    let refused = task("a", &secret());
    let plain = task("b", "plain");
    for (at, record) in [("/tasks/a", &refused), ("/tasks/b", &plain)] {
        let environment = board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            ..board_plugin::Environment::default()
        };
        let arguments = ["put", at];
        let directory = scenario.workdir();
        board_environment(
            directory,
            Some(&cache),
            None,
            environment,
            &arguments,
            record.as_bytes(),
        );
    }
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    assert!(scenario.workdir().join("tasks/b.json").exists());
    assert!(cache.join("board/gitleaks").is_dir());
    assert!(!cache.join("gitleaks").exists());
}

/// `board <arguments>` in `scenario` with the real gitleaks, its output.
fn scanning_run(scenario: &Scenario, arguments: &[&str]) -> (u8, String) {
    let ran = scanned(scenario.workdir(), gitleaks(), None, arguments, b"");
    (
        ran.code,
        format!("{}{}", text(&ran.stdout), text(&ran.stderr)),
    )
}

#[test]
fn rm_with_a_token_in_its_message_is_refused_with_a_hint_that_names_the_message() {
    let (scenario, token) = (uncommitted(), secret());
    scenario.write("tasks/a.json", Item::File(&task("a", "plain")));
    scenario.write("tasks/b.json", Item::File(&task("b", "plain")));
    let message = format!("remove {token}");
    let (code, shown) = scanning_run(&scenario, &["rm", "/tasks/a", "-m", &message]);
    assert_ne!(code, 0, "{shown}");
    assert!(shown.contains("board::put::credential"), "{shown}");
    assert!(
        shown.contains("the commit message (such as rm's -m)"),
        "{shown}"
    );
    assert!(!shown.contains(&token), "{shown}");
    assert!(scenario.workdir().join("tasks/a.json").exists());
    let (code, shown) = scanning_run(&scenario, &["rm", "/tasks/b", "-m", "remove b"]);
    assert_eq!(code, 0, "{shown}");
    assert!(!scenario.workdir().join("tasks/b.json").exists());
}

#[test]
fn mount_add_at_a_path_holding_a_token_is_refused_with_a_mount_add_hint() {
    let (scenario, token) = (uncommitted(), secret());
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let at = format!("/repos/{token}");
    let (code, shown) = scanning_run(&scenario, &["mount", "add", &at, &library.path()]);
    assert_ne!(code, 0, "{shown}");
    assert!(shown.contains("board::put::credential"), "{shown}");
    assert!(shown.contains("mount add"), "{shown}");
    assert!(!shown.contains(&token), "{shown}");
    let (code, shown) = scanning_run(&scenario, &["mount", "add", "/repos/lib", &library.path()]);
    assert_eq!(code, 0, "{shown}");
}

/// Each command line the fourth review saw print a token in its refusal,
/// with `value` in the token's place: an `--expect` or `--wait` that does
/// not parse, a path with an empty or `..` segment, a missing file, and a
/// mount of a directory that is no repository.
fn refused_lines(value: &str, directory: &str) -> Vec<Vec<String>> {
    let (empty, dots, missing, mount) = (
        format!("/tasks/{value}//x"),
        format!("/tasks/../{value}"),
        format!("/tasks/{value}"),
        format!("/repos/{value}"),
    );
    let lines = [
        vec!["put", "/tasks/a", "--expect", value],
        vec!["put", "/tasks/a", "--wait", value],
        vec!["put", &empty],
        vec!["put", &dots],
        vec!["get", &missing],
        vec!["mount", "add", &mount, directory],
    ];
    (lines.iter())
        .flat_map(|line| {
            let json = std::iter::once("--json").chain(line.iter().copied());
            [line.clone(), json.collect()]
        })
        .map(|line| line.into_iter().map(str::to_owned).collect())
        .collect()
}

#[test]
fn a_refused_command_line_prints_no_token_and_quotes_a_plain_value_as_given() {
    let (scenario, token) = (uncommitted(), secret());
    let empty = tempfile::tempdir().unwrap();
    let directory = empty.path().display().to_string();
    for line in refused_lines(&token, &directory) {
        let arguments: Vec<&str> = line.iter().map(String::as_str).collect();
        let (code, shown) = scanning_run(&scenario, &arguments);
        assert_ne!(code, 0, "{line:?}: {shown}");
        assert!(!shown.contains(&token), "{line:?}: {shown}");
        assert!(!shown.contains(&token[4..]), "{line:?}: {shown}");
    }
    let plain = "plain7name";
    for line in refused_lines(plain, &directory) {
        let arguments: Vec<&str> = line.iter().map(String::as_str).collect();
        let (code, shown) = scanning_run(&scenario, &arguments);
        assert_ne!(code, 0, "{line:?}: {shown}");
        assert!(shown.contains(plain), "{line:?}: {shown}");
    }
}

#[test]
fn a_refused_put_whose_long_expect_holds_a_token_prints_no_token_at_any_offset_and_its_twin_quotes_the_value()
 {
    let (scenario, token) = (uncommitted(), secret());
    // gitleaks 8.30.1 once cut its fragments near these bytes of a long
    // value with no blank line, so the redaction missed a token there.
    for pad in (119_150..=119_200)
        .step_by(10)
        .chain((90_450..=90_550).step_by(25))
    {
        let value = format!("{} {token}", "w".repeat(pad));
        let (code, shown) = scanning_run(&scenario, &["put", "/tasks/a", "--expect", &value]);
        assert_ne!(code, 0, "pad {pad}");
        assert!(!shown.contains(&token[4..]), "pad {pad}");
    }
    let plain = format!("{} plain7name", "w".repeat(119_190));
    let (code, shown) = scanning_run(&scenario, &["put", "/tasks/a", "--expect", &plain]);
    assert_ne!(code, 0);
    assert!(shown.contains("plain7name"), "the plain value is quoted");
}

#[test]
fn an_unknown_flag_whose_token_sits_after_a_signature_gitleaks_skips_is_never_printed_and_its_twin_shows_only_the_token_cut()
 {
    let (scenario, token) = (uncommitted(), secret());
    let marker = "plain7marker";
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        None,
        &["put", "/tasks/a", &format!("--{marker}")],
        b"",
    );
    let stderr = text(&ran.stderr);
    assert!(ran.stdout.is_empty(), "{}", text(&ran.stdout));
    let at = stderr.find(marker).expect("clap quotes the flag");
    // `DICM` at byte 128 of the redaction's input, which is the lead line
    // and then stderr.
    let pad = "y".repeat(128 - board_ops::gitleaks::LEAD.len() - at - marker.len());
    for (signature, whole) in [("DICM", true), ("none", false)] {
        let flag = format!("--{marker}{pad}{signature}{token}");
        let ran = scanned(
            scenario.workdir(),
            gitleaks(),
            None,
            &["put", "/tasks/a", &flag],
            b"",
        );
        let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
        assert_ne!(ran.code, 0, "{shown}");
        assert!(!shown.contains(&token), "{signature}: {shown}");
        assert!(!shown.contains(&token[4..]), "{signature}: {shown}");
        // A text gitleaks skips is shown as `*` whole; its twin keeps all
        // but the token.
        assert_eq!(!shown.contains(&pad), whole, "{signature}: {shown}");
    }
}

#[test]
fn a_put_with_no_cache_folder_is_refused_as_unscanned_and_its_twin_with_one_writes() {
    let scenario = uncommitted();
    let environment = || board_plugin::Environment {
        gitleaks: Some(gitleaks()),
        ..board_plugin::Environment::default()
    };
    let record = task("a", "plain");
    let arguments = ["put", "/tasks/a"];
    let ran = board_environment(
        scenario.workdir(),
        None,
        None,
        environment(),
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
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        None,
        &arguments,
        record.as_bytes(),
    );
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    assert!(scenario.workdir().join("tasks/a.json").exists());
}

mod called;
mod unscanned;
mod warned;
