//! `board put`'s credential scan on the command line: a batch line holding
//! a token is refused without printing it, the run refuses when gitleaks is
//! missing, and no flag admits a credential.

use std::ffi::OsString;
use std::path::Path;

use board_scenario::{Item, Scenario};
use serde_json::Value;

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

/// The schema of `lr/wide/v1` and a plugin capability's input: eight
/// integer properties `a0`..`a7`.
fn wide_schema() -> Value {
    let properties: serde_json::Map<String, Value> = (0..8)
        .map(|n| (format!("a{n}"), serde_json::json!({"type": "integer"})))
        .collect();
    serde_json::json!({"type": "object", "properties": properties})
}

/// A record whose `a0`..`a6` hold strings of `pad` characters and whose
/// `a7` holds `token`, so each of the eight is a fault and the token's
/// line sits near the end of a refusal's 1,500 characters.
fn wide_record(pad: usize, token: &str) -> Value {
    let mut record: serde_json::Map<String, Value> = (0..7)
        .map(|n| (format!("a{n}"), Value::String("p".repeat(pad))))
        .collect();
    record.insert("a7".to_owned(), Value::String(token.to_owned()));
    Value::Object(record)
}

/// Paddings that put the token before, across and after character 1,500
/// of the refusal.
fn straddling_pads() -> impl Iterator<Item = usize> {
    (150..=175).step_by(3)
}

/// Asserts that `shown` holds no part of `token` and, when it is a JSON
/// failure, that its `message` and each fault's `fix` hold none either.
fn holds_no_part(shown: &str, token: &str, at: &str) {
    assert!(!shown.contains(&token[..12]), "{at}: {shown}");
    assert!(!shown.contains(&token[4..16]), "{at}: {shown}");
    let Ok(document) = serde_json::from_str::<Value>(shown) else {
        return;
    };
    let message = document["message"].as_str().unwrap_or_default();
    assert!(!message.contains(&token[..12]), "{at}: {message}");
    for fault in document["fields"]["faults"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let fix = fault["fix"].as_str().unwrap_or_default();
        assert!(!fix.contains(&token[..12]), "{at}: {fix}");
    }
}

#[test]
fn a_put_refusal_whose_token_straddles_its_budget_prints_no_part_of_it_and_its_short_twin_masks_it_whole()
 {
    let (scenario, token) = (uncommitted(), secret());
    scenario.write(
        ".board/types/lr/wide/v1.schema.json",
        Item::File(&wide_schema().to_string()),
    );
    for pad in straddling_pads().chain([10]) {
        let mut record = wide_record(pad, &token);
        record["$type"] = Value::String("lr/wide/v1".to_owned());
        let record = record.to_string();
        for json in [false, true] {
            let arguments: &[&str] = if json {
                &["--json", "put", "/tasks/w"]
            } else {
                &["put", "/tasks/w"]
            };
            let ran = scanned(
                scenario.workdir(),
                gitleaks(),
                None,
                arguments,
                record.as_bytes(),
            );
            let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
            assert_ne!(ran.code, 0, "{shown}");
            assert!(shown.contains("board::record::invalid"), "{shown}");
            holds_no_part(text(&ran.stdout).trim(), &token, &format!("pad {pad}"));
            holds_no_part(&shown, &token, &format!("pad {pad}"));
            if pad == 10 {
                assert!(lists_at(&shown, "/a7"), "the short twin lists a7: {shown}");
            }
        }
    }
    assert!(!scenario.workdir().join("tasks/w.json").exists());
}

#[test]
fn a_plugin_input_refusal_whose_token_straddles_its_budget_prints_no_part_of_it_and_its_short_twin_masks_it_whole()
 {
    let (scenario, token) = (uncommitted(), secret());
    let plugin = serde_json::json!({
        "$type": "board/plugin/v1",
        "summary": "Read wide input.",
        "capabilities": [{
            "name": "wide",
            "description": "Read wide input.",
            "input": wide_schema(),
            "output": {"type": "object"},
            "read_only": true,
        }],
        "writes": [],
    });
    scenario
        .write("plugins/wide/plugin.json", Item::File(&plugin.to_string()))
        .write(
            "plugins/wide/main.star",
            Item::File("def wide(input):\n    return {}\n"),
        );
    for pad in straddling_pads().chain([10]) {
        let input = wide_record(pad, &token).to_string();
        for json in [false, true] {
            let mut arguments = vec!["plugin", "run", "--name", "wide", "--capability", "wide"];
            arguments.extend(["--input", &input]);
            if json {
                arguments.insert(0, "--json");
            }
            let ran = scanned(scenario.workdir(), gitleaks(), None, &arguments, b"");
            let shown = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
            assert_ne!(ran.code, 0, "{shown}");
            assert!(shown.contains("board::plugin::bad_input"), "{shown}");
            holds_no_part(text(&ran.stdout).trim(), &token, &format!("pad {pad}"));
            holds_no_part(&shown, &token, &format!("pad {pad}"));
            if pad == 10 {
                assert!(lists_at(&shown, "/a7"), "the short twin lists a7: {shown}");
            }
        }
    }
}

/// `count` characters drawn from `alphabet`, made for this run.
fn random(alphabet: &[u8], count: u64) -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let size = u64::try_from(alphabet.len()).unwrap();
    (0..count)
        .map(|round| {
            hasher.write_u64(round);
            char::from(alphabet[usize::try_from(hasher.finish() % size).unwrap()])
        })
        .collect()
}

/// An AWS access key that gitleaks's aws-access-token rule flags, made for
/// this run. The rule drops a key whose entropy is 3 or less, which about
/// one random key in 5,000 has, so such a key is drawn again.
fn aws_key() -> String {
    loop {
        let key = format!("AKIA{}", random(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", 16));
        if entropy(&key) > 3.0 {
            return key;
        }
    }
}

/// The Shannon entropy of `text` in bits per character, as gitleaks
/// computes it over a rule's match: each character's share of the text.
fn entropy(text: &str) -> f64 {
    let mut counts = std::collections::BTreeMap::<char, u32>::new();
    text.chars()
        .for_each(|c| *counts.entry(c).or_default() += 1);
    let total = f64::from(u32::try_from(text.chars().count()).unwrap());
    counts
        .values()
        .map(|&count| {
            let share = f64::from(count) / total;
            -share * share.log2()
        })
        .sum()
}

/// gitleaks's aws-access-token rule drops a key whose entropy is 3 or
/// less, such as `AKIAKEAMIDJ6BQDDAAAI` at 2.97, so every key `aws_key`
/// draws is above 3.
#[test]
fn every_drawn_aws_key_has_the_entropy_gitleaks_flags() {
    assert!(entropy("AKIAKEAMIDJ6BQDDAAAI") <= 3.0);
    assert!(entropy("AKIALVBYNKBKKZKZKLLL") <= 3.0);
    for _ in 0..100_000 {
        let key = aws_key();
        assert!(entropy(&key) > 3.0, "{key} has entropy {}", entropy(&key));
    }
}

/// A value that gitleaks's generic-api-key rule flags after a word such
/// as `api_key`, and not alone, made for this run. Letters and digits
/// alternate, because the rule drops a value that holds one of its
/// stopwords, such as `vpn`, and no stopword is a letter apart.
fn api_key() -> String {
    let letters = random(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", 16);
    let digits = random(b"0123456789", 16);
    (letters.chars().zip(digits.chars()))
        .flat_map(|(letter, digit)| [letter, digit])
        .collect()
}

/// Runs `board <arguments>` with `stdin`, scanning with the real
/// gitleaks, and returns its exit code, stdout and stderr.
fn scanned_run(scenario: &Scenario, arguments: &[&str], stdin: &str) -> (u8, String, String) {
    let ran = scanned(
        scenario.workdir(),
        gitleaks(),
        None,
        arguments,
        stdin.as_bytes(),
    );
    (ran.code, text(&ran.stdout), text(&ran.stderr))
}

/// Each string of `value`, keys included, into `out`.
fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, out)),
        Value::Object(members) => members.iter().for_each(|(key, member)| {
            out.push(key.clone());
            strings(member, out);
        }),
        _ => {}
    }
}

/// Whether `shown` lists a fault at `pointer`, quoted in text output or
/// with its quotes escaped inside a JSON message.
fn lists_at(shown: &str, pointer: &str) -> bool {
    shown.contains(&format!("at \"{pointer}\": "))
        || shown.contains(&format!("at \\\"{pointer}\\\": "))
}

/// Asserts that `stdout`, a JSON failure, holds `faults` in its fields
/// and that no field holds `secret`.
fn json_holds_faults_and_no(stdout: &str, secret: &str, at: &str) {
    assert!(stdout.contains("\"faults\""), "{at}: {stdout}");
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    let mut texts = Vec::new();
    strings(&document, &mut texts);
    for text in texts {
        assert!(!text.contains(secret), "{at}: {text}");
    }
}

#[test]
fn a_refused_value_whose_key_follows_an_escaped_newline_or_tab_prints_no_key_and_a_put_of_one_is_refused()
 {
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/wide/v1.schema.json",
        Item::File(&wide_schema().to_string()),
    );
    let (after_newline, after_tab) = (aws_key(), aws_key());
    let record = serde_json::json!({
        "$type": "lr/wide/v1",
        "a0": format!("x\n{after_newline}"),
        "a1": format!("x\t{after_tab}"),
    })
    .to_string();
    for json in [false, true] {
        let arguments: &[&str] = if json {
            &["--json", "put", "/tasks/w"]
        } else {
            &["put", "/tasks/w"]
        };
        let (code, stdout, stderr) = scanned_run(&scenario, arguments, &record);
        assert_ne!(code, 0, "{stdout}{stderr}");
        let shown = format!("{stdout}{stderr}");
        assert!(shown.contains("board::record::invalid"), "{shown}");
        for key in [&after_newline, &after_tab] {
            assert!(!shown.contains(&key[4..]), "json {json}: {shown}");
        }
        if json {
            json_holds_faults_and_no(&stdout, &after_newline[4..], "newline");
            json_holds_faults_and_no(&stdout, &after_tab[4..], "tab");
        }
    }
    // The write scan sees a key after an escape in a record that passes its
    // schema, and its twin with no key is written.
    for escape in ["\n", "\t"] {
        let key = aws_key();
        let record = serde_json::json!({"$type": "lr/task/v1", "title": format!("x{escape}{key}")})
            .to_string();
        let (code, stdout, stderr) = scanned_run(&scenario, &["put", "/tasks/k"], &record);
        assert_ne!(code, 0, "{escape:?}: {stdout}{stderr}");
        assert!(
            stderr.contains("board::put::credential"),
            "{escape:?}: {stderr}"
        );
        assert!(!stderr.contains(&key[4..]), "{stderr}");
        assert!(!scenario.workdir().join("tasks/k.json").exists());
    }
    let plain = serde_json::json!({"$type": "lr/task/v1", "title": "x\nplain"}).to_string();
    let (code, _, stderr) = scanned_run(&scenario, &["put", "/tasks/k"], &plain);
    assert_eq!(code, 0, "{stderr}");
}

/// The schema of `lr/keyed/v1` and a plugin capability's input: an
/// integer `api_key`.
fn keyed_schema() -> Value {
    serde_json::json!({"type": "object", "properties": {"api_key": {"type": "integer"}}})
}

#[test]
fn a_put_whose_api_key_field_refuses_a_key_prints_no_key_in_any_json_field_alone_or_in_a_batch() {
    let (scenario, key) = (uncommitted(), api_key());
    scenario.write(
        ".board/types/lr/keyed/v1.schema.json",
        Item::File(&keyed_schema().to_string()),
    );
    let record = serde_json::json!({"$type": "lr/keyed/v1", "api_key": key}).to_string();
    let (code, stdout, stderr) = scanned_run(&scenario, &["--json", "put", "/k/a"], &record);
    assert_ne!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("board::record::invalid"), "{stdout}");
    assert!(
        !format!("{stdout}{stderr}").contains(&key),
        "{stdout}{stderr}"
    );
    json_holds_faults_and_no(&stdout, &key, "put");
    let batch = format!("{{\"path\": \"/k/b\", \"record\": {record}}}\n");
    let (code, stdout, stderr) = scanned_run(&scenario, &["--json", "put", "--batch"], &batch);
    assert_ne!(code, 0, "{stdout}{stderr}");
    assert!(
        !format!("{stdout}{stderr}").contains(&key),
        "{stdout}{stderr}"
    );
    json_holds_faults_and_no(&stdout, &key, "batch");
}

#[test]
fn a_plugin_call_whose_api_key_input_refuses_a_key_prints_no_key_in_any_json_field() {
    let (scenario, key) = (uncommitted(), api_key());
    let plugin = serde_json::json!({
        "$type": "board/plugin/v1",
        "summary": "Read a key.",
        "capabilities": [{
            "name": "keyed",
            "description": "Read a key.",
            "input": keyed_schema(),
            "output": {"type": "object"},
            "read_only": true,
        }],
        "writes": [],
    });
    scenario
        .write("plugins/keyed/plugin.json", Item::File(&plugin.to_string()))
        .write(
            "plugins/keyed/main.star",
            Item::File("def keyed(input):\n    return {}\n"),
        );
    let input = serde_json::json!({"api_key": key}).to_string();
    let arguments = [
        "--json",
        "plugin",
        "run",
        "--name",
        "keyed",
        "--capability",
        "keyed",
        "--input",
        &input,
    ];
    let (code, stdout, stderr) = scanned_run(&scenario, &arguments, "");
    assert_ne!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("board::plugin::bad_input"), "{stdout}");
    assert!(
        !format!("{stdout}{stderr}").contains(&key),
        "{stdout}{stderr}"
    );
    json_holds_faults_and_no(&stdout, &key, "plugin run");
    // An installed plugin's command reaches the same field through its
    // call's refusal.
    let data = Scenario::new();
    let manifest = serde_json::json!({
        "$type": "board/plugin-manifest/v1",
        "name": "keyed",
        "version": "0.1.0",
        "description": "Read a key.",
        "run": ["./run"],
        "capabilities": [{
            "name": "read",
            "description": "Read a key.",
            "inputSchema": keyed_schema(),
            "outputSchema": {"type": "object"}
        }]
    });
    data.write(
        "plugins/keyed/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write(
        "plugins/keyed/run",
        Item::Executable("#!/bin/sh\necho '{}'\n"),
    );
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["keyed"]}"#),
    );
    let plugins = data.workdir().join("plugins");
    let environment = board_plugin::Environment {
        gitleaks: Some(gitleaks()),
        ..board_plugin::Environment::default()
    };
    let cache = scenario.workdir().join("../cache");
    let ran = board_environment(
        scenario.workdir(),
        Some(&cache),
        Some(&plugins),
        environment,
        &["--json", "call", "keyed.read"],
        input.as_bytes(),
    );
    let (stdout, stderr) = (text(&ran.stdout), text(&ran.stderr));
    assert_ne!(ran.code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("board::plugin::bad_input"), "{stdout}");
    assert!(
        !format!("{stdout}{stderr}").contains(&key),
        "{stdout}{stderr}"
    );
    json_holds_faults_and_no(&stdout, &key, "call");
}

/// Each character JSON writes as an escape before a key: a backspace,
/// form feed, newline, carriage return, tab, quote, backslash and a
/// control character written as `\uXXXX`. JSON writes `/` as it is, so
/// `\/` reaches the scan only in text a person wrote, which the unit test
/// of the spacing covers.
const ESCAPED: [char; 8] = ['\u{8}', '\u{c}', '\n', '\r', '\t', '"', '\\', '\u{1}'];

#[test]
fn a_key_after_any_json_escape_is_masked_in_a_refusal_and_refuses_a_put() {
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/wide/v1.schema.json",
        Item::File(&wide_schema().to_string()),
    );
    let keys: Vec<String> = ESCAPED.iter().map(|_| aws_key()).collect();
    let mut record = serde_json::Map::new();
    record.insert("$type".to_owned(), Value::String("lr/wide/v1".to_owned()));
    for (at, (escaped, key)) in ESCAPED.iter().zip(&keys).enumerate() {
        record.insert(format!("a{at}"), Value::String(format!("x{escaped}{key}")));
    }
    let record = Value::Object(record).to_string();
    for json in [false, true] {
        let arguments: &[&str] = if json {
            &["--json", "put", "/tasks/w"]
        } else {
            &["put", "/tasks/w"]
        };
        let (code, stdout, stderr) = scanned_run(&scenario, arguments, &record);
        let shown = format!("{stdout}{stderr}");
        assert_ne!(code, 0, "{shown}");
        assert!(shown.contains("board::record::invalid"), "{shown}");
        assert!(lists_at(&shown, "/a7"), "every fault is listed: {shown}");
        for (escaped, key) in ESCAPED.iter().zip(&keys) {
            assert!(
                !shown.contains(&key[4..]),
                "{escaped:?}, json {json}: {shown}"
            );
            if json {
                json_holds_faults_and_no(&stdout, &key[4..], &format!("{escaped:?}"));
            }
        }
    }
    // The write scan sees a key after each escape in a record that passes
    // its schema, and its twin with no key is written.
    for escaped in ESCAPED {
        let key = aws_key();
        let record =
            serde_json::json!({"$type": "lr/task/v1", "title": format!("x{escaped}{key}")})
                .to_string();
        let (code, stdout, stderr) = scanned_run(&scenario, &["put", "/tasks/k"], &record);
        assert_ne!(code, 0, "{escaped:?}: {stdout}{stderr}");
        assert!(
            stderr.contains("board::put::credential"),
            "{escaped:?}: {stderr}"
        );
        assert!(!stderr.contains(&key[4..]), "{stderr}");
        assert!(!scenario.workdir().join("tasks/k.json").exists());
    }
    let plain = serde_json::json!({"$type": "lr/task/v1", "title": "x\u{c}plain"}).to_string();
    let (code, _, stderr) = scanned_run(&scenario, &["put", "/tasks/k"], &plain);
    assert_eq!(code, 0, "{stderr}");
}

/// A GitHub token that gitleaks's github-pat rule flags, made for this run.
fn github_token() -> String {
    let tail = random(
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
        36,
    );
    format!("{}{tail}", ["gh", "p_"].concat())
}

/// `text` as `\uXXXX` escapes with each backslash doubled, as a JSON
/// string holds an escape written out: `\\u0067`.
fn doubled_escapes(text: &str) -> String {
    use std::fmt::Write as _;
    text.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "\\\\u{:04x}", u32::from(c));
        out
    })
}

#[test]
fn a_token_written_as_doubled_u_escapes_is_masked_in_a_refusal() {
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/wide/v1.schema.json",
        Item::File(&wide_schema().to_string()),
    );
    let token = github_token();
    let value = doubled_escapes(&token);
    // What any output would show of the token's last 20 characters: as the
    // refusal's text quotes the value, and as a JSON field decodes it.
    let tail = doubled_escapes(&token[20..]);
    let quoted = serde_json::to_string(&tail).unwrap();
    let quoted = quoted.trim_matches('"');
    let record = serde_json::json!({"$type": "lr/wide/v1", "a0": value}).to_string();
    for json in [false, true] {
        let arguments: &[&str] = if json {
            &["--json", "put", "/tasks/w"]
        } else {
            &["put", "/tasks/w"]
        };
        let (code, stdout, stderr) = scanned_run(&scenario, arguments, &record);
        let shown = format!("{stdout}{stderr}");
        assert_ne!(code, 0, "{shown}");
        assert!(shown.contains("board::record::invalid"), "{shown}");
        assert!(!shown.contains(quoted), "json {json}: {shown}");
        assert!(!shown.contains(&tail), "json {json}: {shown}");
        if json {
            json_holds_faults_and_no(&stdout, &tail, "doubled");
        }
    }
}

#[test]
fn a_token_stored_as_a_key_beside_a_pointer_and_a_fix_is_masked_when_a_run_fails() {
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/o/v1.schema.json",
        Item::File(r#"{"type": "object"}"#),
    );
    let token = github_token();
    let record = serde_json::json!({
        "$type": "lr/o/v1",
        "x": {"pointer": "/a", "fix": "x", token.clone(): 1, "plain": "x"}
    });
    scenario.write("notes/e.json", Item::File(&record.to_string()));
    for json in [false, true] {
        let arguments: &[&str] = if json {
            &["--json", "get", "/notes/e", "/notes/nope"]
        } else {
            &["get", "/notes/e", "/notes/nope"]
        };
        let (code, stdout, stderr) = scanned_run(&scenario, arguments, "");
        let shown = format!("{stdout}{stderr}");
        assert_eq!(code, 1, "{shown}");
        assert!(shown.contains("plain"), "json {json}: {shown}");
        assert!(!shown.contains(&token[4..]), "json {json}: {shown}");
    }
    // Its twin with a plain key prints the key.
    let record =
        serde_json::json!({"$type": "lr/o/v1", "x": {"pointer": "/a", "fix": "x", "plainkey": 1}});
    scenario.write("notes/e.json", Item::File(&record.to_string()));
    let (_, stdout, stderr) =
        scanned_run(&scenario, &["--json", "get", "/notes/e", "/notes/nope"], "");
    assert!(stdout.contains("plainkey"), "{stdout}{stderr}");
}

#[test]
fn a_token_with_only_some_characters_written_as_doubled_u_escapes_is_masked_in_a_refusal() {
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/wide/v1.schema.json",
        Item::File(&wide_schema().to_string()),
    );
    // One token escaped at its start, one in its middle and one at its end;
    // each keeps a stretch of 15 plain characters that would show it.
    let tokens: Vec<String> = (0..3).map(|_| github_token()).collect();
    let values = [
        format!("{}{}", doubled_escapes(&tokens[0][..3]), &tokens[0][3..]),
        format!(
            "{}{}{}",
            &tokens[1][..20],
            doubled_escapes(&tokens[1][20..21]),
            &tokens[1][21..]
        ),
        format!("{}{}", &tokens[2][..38], doubled_escapes(&tokens[2][38..])),
    ];
    let plain = [&tokens[0][10..25], &tokens[1][4..19], &tokens[2][20..35]];
    let record = serde_json::json!({
        "$type": "lr/wide/v1", "a0": values[0], "a1": values[1], "a2": values[2]
    })
    .to_string();
    for json in [false, true] {
        let arguments: &[&str] = if json {
            &["--json", "put", "/tasks/w"]
        } else {
            &["put", "/tasks/w"]
        };
        let (code, stdout, stderr) = scanned_run(&scenario, arguments, &record);
        let shown = format!("{stdout}{stderr}");
        assert_ne!(code, 0, "{shown}");
        assert!(lists_at(&shown, "/a2"), "{shown}");
        for stretch in plain {
            assert!(!shown.contains(stretch), "json {json}: {stretch}: {shown}");
            if json {
                json_holds_faults_and_no(&stdout, stretch, "partly escaped");
            }
        }
    }
    // Its twin, a plain value written the same way, is quoted.
    let twin = format!("{}plainvalue", doubled_escapes("ab"));
    let record = serde_json::json!({"$type": "lr/wide/v1", "a0": twin}).to_string();
    let (_, stdout, stderr) = scanned_run(&scenario, &["put", "/tasks/w"], &record);
    assert!(
        format!("{stdout}{stderr}").contains("plainvalue"),
        "{stdout}{stderr}"
    );
}

/// Each character a refusal writes in Rust's debug form before a key in a
/// name: NUL as `\0`, whose digit leaves no word boundary before `AKIA`,
/// and a bell and U+0085 as `\u{...}`.
const DEBUG_ESCAPED: [char; 3] = ['\0', '\u{7}', '\u{85}'];

/// A schema whose `o` takes only `k` and whose other members take
/// strings, so a name in `o` is an extra property the sentence quotes and
/// a top-level name holding an integer is a failing key in the pointer.
fn named_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "o": {"type": "object", "properties": {"k": {}}, "additionalProperties": false}
        },
        "additionalProperties": {"type": "string"}
    })
}

/// An object that holds, for each of [`DEBUG_ESCAPED`], its character and
/// an AWS key as an extra name in `o` and as a failing top-level name, and
/// the keys it holds.
fn named_value() -> (serde_json::Map<String, Value>, Vec<String>) {
    let mut keys = Vec::new();
    let (mut extra, mut value) = (serde_json::Map::new(), serde_json::Map::new());
    for escaped in DEBUG_ESCAPED {
        let (named, failing) = (aws_key(), aws_key());
        extra.insert(format!("{escaped}{named}"), Value::from(1));
        value.insert(format!("{escaped}{failing}"), Value::from(1));
        keys.extend([named, failing]);
    }
    value.insert("o".to_owned(), Value::Object(extra));
    (value, keys)
}

/// Asserts that a refusal with `code` printed `stdout` and `stderr`,
/// holds every fault of [`named_value`] and shows no part of `keys`.
fn shows_no_named_key(code: u8, stdout: &str, stderr: &str, keys: &[String], at: &str) {
    let shown = format!("{stdout}{stderr}");
    assert_eq!(code, 1, "{at}: {shown}");
    assert!(lists_at(&shown, "/o"), "{at}: {shown}");
    for key in keys {
        assert!(!shown.contains(&key[4..]), "{at}: {shown}");
        if stdout.trim_start().starts_with('{') {
            json_holds_faults_and_no(stdout, &key[4..], at);
        }
    }
}

#[test]
fn a_key_after_a_nul_or_other_debug_escape_in_a_name_is_masked_in_a_put_refusal() {
    let scenario = uncommitted();
    scenario.write(
        ".board/types/lr/named/v1.schema.json",
        Item::File(&named_schema().to_string()),
    );
    let (mut record, keys) = named_value();
    record.insert("$type".to_owned(), Value::String("lr/named/v1".to_owned()));
    let record = Value::Object(record).to_string();
    for json in [false, true] {
        let arguments: &[&str] = if json {
            &["--json", "put", "--strict", "/n/a"]
        } else {
            &["put", "--strict", "/n/a"]
        };
        let (code, stdout, stderr) = scanned_run(&scenario, arguments, &record);
        assert!(
            format!("{stdout}{stderr}").contains("board::record::invalid"),
            "{stdout}{stderr}"
        );
        shows_no_named_key(code, &stdout, &stderr, &keys, &format!("json {json}"));
    }
    // Its twin with plain names quotes them.
    let plain = serde_json::json!({"$type": "lr/named/v1", "o": {"\0plainname": 1}}).to_string();
    let (_, stdout, stderr) = scanned_run(&scenario, &["put", "--strict", "/n/a"], &plain);
    assert!(
        format!("{stdout}{stderr}").contains(r"\0plainname"),
        "{stdout}{stderr}"
    );
}

/// The board with a plugin `named` whose capability `go` takes any object
/// as `input` and returns it as output checked against `output`.
fn named_plugin(scenario: &Scenario, input: &Value, output: &Value) {
    let plugin = serde_json::json!({
        "$type": "board/plugin/v1",
        "summary": "Return names.",
        "capabilities": [{
            "name": "go",
            "description": "Return names.",
            "input": input,
            "output": output,
            "read_only": true,
        }],
        "writes": [],
    });
    scenario
        .write("plugins/named/plugin.json", Item::File(&plugin.to_string()))
        .write(
            "plugins/named/main.star",
            Item::File("def go(input):\n    return input\n"),
        );
}

#[test]
fn a_key_after_a_nul_or_other_debug_escape_in_a_name_is_masked_in_a_plugins_refused_input_and_output()
 {
    let scenario = uncommitted();
    let (value, keys) = named_value();
    let input = Value::Object(value).to_string();
    let any = serde_json::json!({"type": "object"});
    for (refused, schemas) in [
        ("bad_input", (named_schema(), any.clone())),
        ("bad_output", (any.clone(), named_schema())),
    ] {
        named_plugin(&scenario, &schemas.0, &schemas.1);
        for json in [false, true] {
            let mut arguments = vec!["plugin", "run", "--name", "named", "--capability", "go"];
            arguments.extend(["--input", &input]);
            if json {
                arguments.insert(0, "--json");
            }
            let (code, stdout, stderr) = scanned_run(&scenario, &arguments, "");
            assert!(
                format!("{stdout}{stderr}").contains(&format!("board::plugin::{refused}")),
                "{stdout}{stderr}"
            );
            shows_no_named_key(
                code,
                &stdout,
                &stderr,
                &keys,
                &format!("{refused} json {json}"),
            );
        }
    }
}

/// Each control character a refusal writes as an escape before a key in a
/// name: NUL, tab, newline and carriage return.
const SWEPT: [char; 4] = ['\0', '\t', '\n', '\r'];

/// A Slack bot token that gitleaks's slack-bot-token rule flags, made for
/// this run.
fn slack_token() -> String {
    let digits = b"0123456789";
    let tail = random(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", 24);
    let (first, second) = (random(digits, 11), random(digits, 12));
    format!("{}-{first}-{second}-{tail}", ["xo", "xb"].concat())
}

/// A GitLab token that gitleaks's gitlab-pat rule flags, made for this
/// run.
fn gitlab_token() -> String {
    let tail = random(
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
        20,
    );
    format!("{}{tail}", ["gl", "pat-"].concat())
}

/// For each kind of credential, the names an object holds: the credential
/// after each of [`SWEPT`], each with 0 to 3 backslashes before it, and
/// the part of each credential that no output may show, after its prefix.
fn swept_names() -> Vec<(serde_json::Map<String, Value>, Vec<String>)> {
    let kinds: [fn() -> String; 4] = [aws_key, github_token, slack_token, gitlab_token];
    (kinds.iter())
        .map(|made| {
            let (mut names, mut hidden) = (serde_json::Map::new(), Vec::new());
            for slashes in 0..=3 {
                for escaped in SWEPT {
                    let credential = made();
                    let name = format!("{}{escaped}{credential}", "\\".repeat(slashes));
                    names.insert(name, Value::from(1));
                    hidden.push(credential[8..].to_owned());
                }
            }
            (names, hidden)
        })
        .collect()
}

/// Asserts that a refusal with `wanted` in its code printed `stdout` and
/// `stderr`, that its text or JSON names the fault at `at`, and that no
/// part of it holds any of `hidden`.
fn swept_shows_none(
    (code, stdout, stderr): (u8, String, String),
    wanted: &str,
    hidden: &[String],
    at: &str,
) {
    let shown = format!("{stdout}{stderr}");
    assert_eq!(code, 1, "{at}: {shown}");
    assert!(shown.contains(wanted), "{at}: {shown}");
    // `tasks.add` takes the names at its input's root.
    let listed = lists_at(&shown, "/o") || shown.contains("at its root: ");
    assert!(listed, "{at}: {shown}");
    for part in hidden {
        assert!(!shown.contains(part.as_str()), "{at}: {part}: {shown}");
        // An installed plugin's bad output names no faults in its JSON.
        if stdout.trim_start().starts_with('{') && !wanted.ends_with("bad_output") {
            json_holds_faults_and_no(&stdout, part, at);
        }
    }
}

/// `board <arguments>` in `scenario` as [`scanned_run`] runs it, with
/// Board's built-in plugins and the plugins installed in `plugins`.
fn swept_run(
    scenario: &Scenario,
    plugins: &Path,
    arguments: &[&str],
    stdin: &str,
) -> (u8, String, String) {
    let context = crate::config::Context {
        cache: Some(scenario.workdir().join("../cache")),
        plugins: Some(plugins.to_path_buf()),
        environment: board_plugin::Environment {
            gitleaks: Some(gitleaks()),
            ..board_plugin::Environment::default()
        },
        built_in: board_plugins::BUILT_IN,
        ..super::context_in(scenario.workdir())
    };
    let arguments = std::iter::once(board_model::BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    let ran = super::run(
        arguments,
        &context,
        &mut stdin.as_bytes(),
        &mut super::Ran::default(),
    );
    (ran.code, text(&ran.stdout), text(&ran.stderr))
}

/// A board with `lr/named/v1`, which [`named_schema`] checks, the
/// Starlark plugins `named`, whose `go` checks its input with
/// [`named_schema`], and `echoed`, whose `go` checks its output with it,
/// and tasks enabled; and the folder of installed plugins, holding
/// `printed`, whose `go` prints the output in its `output.json` and checks
/// it with [`named_schema`].
fn swept_board() -> (Scenario, Scenario) {
    let scenario = uncommitted();
    let any = serde_json::json!({"type": "object"});
    scenario
        .write(
            ".board/board.json",
            Item::File(
                r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["tasks", "printed"]}"#,
            ),
        )
        .write(
            ".board/types/lr/named/v1.schema.json",
            Item::File(&named_schema().to_string()),
        );
    named_plugin(&scenario, &named_schema(), &any);
    let echoed = serde_json::json!({
        "$type": "board/plugin/v1",
        "summary": "Return names.",
        "capabilities": [{
            "name": "go",
            "description": "Return names.",
            "input": any,
            "output": named_schema(),
            "read_only": true,
        }],
        "writes": [],
    });
    scenario
        .write(
            "plugins/echoed/plugin.json",
            Item::File(&echoed.to_string()),
        )
        .write(
            "plugins/echoed/main.star",
            Item::File("def go(input):\n    return input\n"),
        );
    let data = Scenario::new();
    let directory = data.workdir().join("plugins/printed");
    let manifest = serde_json::json!({
        "$type": "board/plugin-manifest/v1",
        "name": "printed",
        "version": "0.1.0",
        "description": "Print an output.",
        "run": ["./run"],
        "capabilities": [{
            "name": "go",
            "description": "Print an output.",
            "inputSchema": any,
            "outputSchema": named_schema()
        }]
    });
    let script = format!(
        "#!/bin/sh\ncat > /dev/null\nprintf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": '\ncat '{}/output.json'\nprintf '}}'\n",
        directory.display()
    );
    data.write(
        "plugins/printed/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write("plugins/printed/run", Item::Executable(&script));
    (scenario, data)
}

#[test]
fn a_credential_after_backslashes_and_an_escaped_control_character_in_a_name_is_masked_in_every_schema_refusal()
 {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    let run = |arguments: &[&str], stdin: &str| swept_run(&scenario, &plugins, arguments, stdin);
    for (names, hidden) in swept_names() {
        let record = serde_json::json!({"$type": "lr/named/v1", "o": names}).to_string();
        let input = serde_json::json!({"o": names}).to_string();
        let batch = serde_json::json!({
            "path": "/n/b",
            "record": {"$type": "lr/named/v1", "o": names},
        });
        let batch = format!("{batch}\n");
        let mut task = names.clone();
        task.insert("title".to_owned(), Value::from("a"));
        let task = Value::Object(task).to_string();
        data.write("plugins/printed/output.json", Item::File(&input));
        for json in [false, true] {
            let with = |arguments: &[&str]| -> Vec<String> {
                let mut all = if json {
                    vec!["--json".to_owned()]
                } else {
                    Vec::new()
                };
                all.extend(arguments.iter().map(|argument| (*argument).to_owned()));
                all
            };
            let ran = |arguments: &[&str], stdin: &str| {
                let arguments = with(arguments);
                let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
                run(&arguments, stdin)
            };
            let at = |what: &str| format!("{what}, json {json}");
            let (invalid, input_code) = ("board::record::invalid", "board::plugin::bad_input");
            let put = ran(&["put", "--strict", "/n/a"], &record);
            swept_shows_none(put, invalid, &hidden, &at("put"));
            let batched = ran(&["put", "--strict", "--batch"], &batch);
            swept_shows_none(batched, invalid, &hidden, &at("put --batch"));
            let go = |name| {
                [
                    "plugin",
                    "run",
                    "--name",
                    name,
                    "--capability",
                    "go",
                    "--input",
                    &input,
                ]
            };
            let named = ran(&go("named"), "");
            swept_shows_none(named, input_code, &hidden, &at("plugin run, its input"));
            let echoed = ran(&go("echoed"), "");
            let output = "board::plugin::bad_output";
            swept_shows_none(echoed, output, &hidden, &at("plugin run, its output"));
            let added = ran(&["call", "tasks.add"], &task);
            swept_shows_none(added, input_code, &hidden, &at("call tasks.add"));
            let printed = ran(&["call", "printed.go"], "{}");
            swept_shows_none(printed, output, &hidden, &at("call printed.go"));
        }
        // `board check` gives each record it finds degraded the reason the
        // index keeps, the first fault on one line.
        for (at, (name, _)) in names.iter().enumerate() {
            let one = serde_json::json!({"$type": "lr/named/v1", "o": {name: 1}});
            scenario.write(&format!("c/{at}.json"), Item::File(&one.to_string()));
        }
        for arguments in [
            &["check", "/c", "--all"][..],
            &["--json", "check", "/c", "--all"],
        ] {
            let (code, stdout, stderr) = run(arguments, "");
            let shown = format!("{stdout}{stderr}");
            assert_eq!(code, 1, "{arguments:?}: {shown}");
            let listed =
                shown.matches("at \"/o\": ").count() + shown.matches("at \\\"/o\\\": ").count();
            assert_eq!(listed, names.len(), "{shown}");
            for part in &hidden {
                assert!(
                    !shown.contains(part.as_str()),
                    "{arguments:?}: {part}: {shown}"
                );
            }
        }
    }
    // Its twin with plain names quotes each of them.
    let plain = serde_json::json!({"$type": "lr/named/v1", "o": {"\\\\\0plainname": 1}});
    let (_, stdout, stderr) = run(&["put", "--strict", "/n/a"], &plain.to_string());
    assert!(
        format!("{stdout}{stderr}").contains("plainname"),
        "{stdout}{stderr}"
    );
}

#[test]
fn a_put_refused_in_eight_places_under_one_long_key_prints_and_scans_the_key_about_as_often_as_one_fault()
 {
    let scenario = uncommitted();
    let schema = serde_json::json!({
        "type": "object",
        "properties": {"$type": {}},
        "additionalProperties": {"type": "object", "additionalProperties": {"type": "string"}}
    });
    scenario.write(
        ".board/types/lr/k/v1.schema.json",
        Item::File(&schema.to_string()),
    );
    let long = "K".repeat(200_000);
    let record = |names: &[&str]| {
        let inner: serde_json::Map<String, Value> = (names.iter())
            .map(|name| ((*name).to_owned(), Value::from(1)))
            .collect();
        serde_json::json!({"$type": "lr/k/v1", long.clone(): inner}).to_string()
    };
    let (eight, one) = (
        record(&["a", "b", "c", "d", "e", "f", "g", "h"]),
        record(&["a"]),
    );
    let timed = |record: &str| {
        let started = std::time::Instant::now();
        let ran = scanned_run(&scenario, &["--json", "put", "/k/a"], record);
        (started.elapsed(), ran)
    };
    let (one_took, (code, one_out, _)) = timed(&one);
    assert_eq!(code, 1, "{one_out}");
    let (eight_took, (code, eight_out, _)) = timed(&eight);
    assert_eq!(code, 1, "{eight_out}");
    let document: Value = serde_json::from_str(eight_out.trim()).unwrap();
    assert!(
        document["message"]
            .as_str()
            .unwrap()
            .contains("fails its schema in 8 places"),
        "{}",
        &eight_out[..200]
    );
    // Main printed the key in the pointer, the message and the record's
    // echo; the eight faults may add one more copy and no more.
    assert!(
        eight_out.len() <= one_out.len() + long.len() + 1_000,
        "eight faults print {} bytes, one fault {}",
        eight_out.len(),
        one_out.len()
    );
    assert!(
        eight_took <= one_took * 2 + std::time::Duration::from_millis(500),
        "eight faults took {eight_took:?}, one fault {one_took:?}"
    );
}

mod controls;
mod counts;
mod described;
mod help;
mod listed;
mod placeholders;
mod pointer;
mod straddled;
mod tilde;
mod unscanned;
