//! `board put`'s credential scan on the command line: a batch line holding
//! a token is refused without printing it, the run refuses when gitleaks is
//! missing, and only the owner's put outside a batch takes
//! `--allow-credential`. An answer's reason and a plugin's decide text,
//! which the personal board stores, are scanned too. The approval itself
//! is tested in board-ops.

use std::ffi::OsString;
use std::path::Path;

use board_model::Effect;
use board_scenario::{Item, Scenario};

use super::{BINARY_NAME, Context, Ran, board, board_environment, run, text};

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

/// A board whose puts do not commit, so a test needs no git identity.
fn uncommitted() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    scenario
}

/// `board <arguments>` in `directory`, with `personal` as the personal
/// board, a cache so writes are scanned, the real gitleaks named by path,
/// and `BOARD_PLUGIN` set to `plugin` when one is named.
fn personally(
    directory: &Path,
    personal: &Scenario,
    plugin: Option<&str>,
    arguments: &[&str],
    stdin: &[u8],
) -> crate::report::Output {
    let xdg = Scenario::new();
    let known = serde_json::json!({"personal": personal.path()}).to_string();
    xdg.write("board/config.json", Item::File(&known));
    let context = Context {
        cache: Some(directory.join("../cache")),
        boards: Some(xdg.workdir().join("board/config.json")),
        environment: board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            plugin: plugin.map(OsString::from),
            ..board_plugin::Environment::default()
        },
        ..super::context_in(directory)
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &stdin[..], &mut Ran::default())
}

#[test]
fn the_owners_own_put_with_allow_credential_files_one_pending_effect_and_is_refused_as_asked() {
    let (scenario, personal, token) = (uncommitted(), uncommitted(), secret());
    let record = task("a", &token);
    let arguments = ["put", "/tasks/a", "--allow-credential", "github-pat"];
    let ran = personally(
        scenario.workdir(),
        &personal,
        None,
        &arguments,
        record.as_bytes(),
    );
    let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert_ne!(ran.code, 0, "{shown}");
    assert!(shown.contains("board::settings::asked"), "{shown}");
    assert!(!shown.contains(&token), "{shown}");
    let pending = std::fs::read_dir(personal.workdir().join("effects/pending"))
        .unwrap()
        .count();
    assert_eq!(pending, 1, "{shown}");
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    assert!(!everything(personal.workdir()).contains(&token));
}

/// Every byte of every file in `directory`, outside `.git`, as text.
fn everything(directory: &Path) -> String {
    let mut found = String::new();
    let mut pending = vec![directory.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else {
                found += &String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default());
            }
        }
    }
    found
}

#[test]
fn an_answer_whose_refusal_reason_holds_a_token_is_refused_and_stores_nothing() {
    let (personal, token) = (uncommitted(), secret());
    let effect = Effect::new(
        "/b".into(),
        "tasks".parse().unwrap(),
        "put".into(),
        "/x".into(),
    );
    let id = effect.id();
    let pending = serde_json::to_string(&effect).unwrap();
    personal.write(&format!("effects/pending/{id}.json"), Item::File(&pending));
    let reason = format!("leaked {token}");
    let arguments = ["answer", id.as_str(), "refuse", "--reason", reason.as_str()];
    let ran = personally(personal.workdir(), &personal, None, &arguments, b"");
    let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert_ne!(ran.code, 0, "{shown}");
    assert!(shown.contains("board::put::credential"), "{shown}");
    assert!(!shown.contains(&token), "{shown}");
    assert!(!shown.contains("--allow-credential <rule>"), "{shown}");
    assert!(
        !personal
            .workdir()
            .join(format!("effects/seen/{id}.json"))
            .exists()
    );
    assert!(!everything(personal.workdir()).contains(&token));
}

#[test]
fn a_plugins_decide_whose_text_holds_a_token_is_refused_and_files_no_pending_effect() {
    let (scenario, personal, token) = (uncommitted(), uncommitted(), secret());
    let arguments = [
        "decide",
        "--capability",
        "review.comment",
        "--path",
        "/notes/n",
        "--text",
        "-",
    ];
    let shown_text = format!("export GH={token}\n");
    let ran = personally(
        scenario.workdir(),
        &personal,
        Some("review"),
        &arguments,
        shown_text.as_bytes(),
    );
    let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert_ne!(ran.code, 0, "{shown}");
    assert!(shown.contains("board::put::credential"), "{shown}");
    assert!(!shown.contains(&token), "{shown}");
    assert!(!personal.workdir().join("effects/pending").exists());
    assert!(!everything(personal.workdir()).contains(&token));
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
fn mount_add_at_a_path_holding_a_token_is_refused_with_a_hint_that_takes_no_allow_credential() {
    let (scenario, token) = (uncommitted(), secret());
    let library = Scenario::new();
    library.commit(&[("a.md", "one")]);
    let at = format!("/repos/{token}");
    let (code, shown) = scanning_run(&scenario, &["mount", "add", &at, &library.path()]);
    assert_ne!(code, 0, "{shown}");
    assert!(shown.contains("board::put::credential"), "{shown}");
    assert!(!shown.contains("--allow-credential <rule>"), "{shown}");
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
