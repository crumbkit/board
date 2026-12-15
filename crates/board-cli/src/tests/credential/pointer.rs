//! A fault's pointer prints in quotes, as Board 0.2.0 printed it. Some
//! gitleaks rules, such as generic-api-key and stripe-access-token, match
//! a key only when a quote, a space, a semicolon or the end of the line
//! follows it, so a key in a property name that printed before a bare
//! `:` went unmasked in the reason `board check` gives a degraded record.
//! A JSON refusal's `faults[].fix` escapes a control or format character
//! as its message does.

use serde_json::Value;

use super::{api_key, random, swept_board, swept_run};
use board_scenario::Item;

/// A Stripe key that gitleaks's stripe-access-token rule flags, made for
/// this run.
fn stripe_key() -> String {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    format!("{}{}", ["sk", "_live_"].concat(), random(alphabet, 24))
}

#[test]
fn a_degraded_record_whose_property_name_holds_a_key_before_a_colon_shows_no_key_in_board_check() {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    let (generic, stripe) = (api_key(), stripe_key());
    let names = [format!("api_key={generic}"), stripe.clone()];
    for (at, name) in names.iter().enumerate() {
        // `lr/named/v1` takes only strings at the top level, so the name
        // is the pointer of the record's one fault.
        let record = serde_json::json!({"$type": "lr/named/v1", name: 1});
        scenario.write(&format!("c/{at}.json"), Item::File(&record.to_string()));
    }
    for arguments in [
        &["check", "/c", "--all"][..],
        &["--json", "check", "/c", "--all"],
    ] {
        let (code, stdout, stderr) = swept_run(&scenario, &plugins, arguments, "");
        let shown = format!("{stdout}{stderr}");
        assert_eq!(code, 1, "{arguments:?}: {shown}");
        assert_eq!(
            shown.matches("is an integer; give a string").count(),
            2,
            "{arguments:?}: {shown}"
        );
        for key in [&generic, &stripe[8..].to_owned()] {
            assert!(!shown.contains(key.as_str()), "{arguments:?}: {shown}");
        }
    }
}

#[test]
fn a_property_named_like_a_fault_line_prints_quoted_so_it_reads_as_a_name() {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    let name = "title: 42 is a number; give a string";
    let record = serde_json::json!({"$type": "lr/named/v1", name: 1});
    scenario.write("c/t.json", Item::File(&record.to_string()));
    let (code, stdout, stderr) = swept_run(&scenario, &plugins, &["check", "/c", "--all"], "");
    let shown = format!("{stdout}{stderr}");
    assert_eq!(code, 1, "{shown}");
    assert!(
        shown.contains(r#"at "/title: 42 is a number; give a string": 1 is an integer"#),
        "{shown}"
    );
}

#[test]
fn a_degraded_reason_quotes_its_pointer_and_escapes_a_format_character() {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    let record = serde_json::json!({"$type": "lr/named/v1", "o": {"a\u{202e}b": 1}});
    scenario.write("c/r.json", Item::File(&record.to_string()));
    let (code, stdout, stderr) = swept_run(&scenario, &plugins, &["--json", "check", "--all"], "");
    assert_eq!(code, 1, "{stdout}{stderr}");
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    let mut reasons = Vec::new();
    collect_reasons(&document, &mut reasons);
    assert!(
        reasons.contains(&r#"fails its schema at "/o": drop `a\u{202e}b`; it takes k"#.to_owned()),
        "{stdout}"
    );
}

#[test]
fn a_json_refusals_fix_escapes_a_format_character_del_and_nel_as_its_message_does() {
    let (scenario, data) = swept_board();
    let plugins = data.workdir().join("plugins");
    let names = ["a\u{202e}b", "c\u{7f}d", "e\u{85}f"];
    let extra: serde_json::Map<String, Value> = (names.iter())
        .map(|name| ((*name).to_owned(), Value::from(1)))
        .collect();
    let record = serde_json::json!({"$type": "lr/named/v1", "o": extra}).to_string();
    let arguments = ["--json", "put", "--strict", "/n/a"];
    let (code, stdout, stderr) = swept_run(&scenario, &plugins, &arguments, &record);
    assert_eq!(code, 1, "{stdout}{stderr}");
    let document: Value = serde_json::from_str(stdout.trim()).unwrap();
    let fix = document["fields"]["faults"][0]["fix"].as_str().unwrap();
    assert_eq!(
        fix, r"drop `a\u{202e}b`, `c\u{7f}d`, `e\u{85}f`; it takes k",
        "{stdout}"
    );
    let message = document["message"].as_str().unwrap();
    assert!(message.contains(fix), "{stdout}");
}

/// Each string under a `reason` key in `value`.
fn collect_reasons(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| collect_reasons(item, out)),
        Value::Object(members) => {
            for (key, member) in members {
                match (key.as_str(), member) {
                    ("reason", Value::String(reason)) => out.push(reason.clone()),
                    _ => collect_reasons(member, out),
                }
            }
        }
        _ => {}
    }
}

/// A scenario that holds a gitleaks that runs the real one and adds a
/// line to `runs.log` beside it for each `stdin` scan, and that gitleaks's
/// path.
fn counting_gitleaks() -> (board_scenario::Scenario, std::ffi::OsString) {
    let counting = board_scenario::Scenario::new();
    let log = counting.workdir().join("runs.log");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = stdin ]; then echo stdin >> '{}'; fi\nexec '{}' \"$@\"\n",
        log.display(),
        super::gitleaks().to_string_lossy()
    );
    counting
        .write("gitleaks", Item::Executable(&script))
        .write("runs.log", Item::File(""));
    let program = counting.workdir().join("gitleaks").into_os_string();
    (counting, program)
}

/// Main 3dca7ee8 runs gitleaks four times to refuse a record whose long
/// name holds a key: on the path, on the refusal to cut the key, on the
/// refusal again to check the cut, and on the run's output. A refusal that
/// lists faults scans them as the record holds them first, so it checks
/// that cut in its scan of the refusal, and scans a refusal it has
/// scanned once no more, so it runs gitleaks no more often than main.
#[test]
fn a_refusal_of_a_record_whose_long_name_holds_a_key_runs_gitleaks_no_more_often_than_main() {
    let (scenario, _) = swept_board();
    let (counting, program) = counting_gitleaks();
    let key = super::aws_key();
    let name = format!("{}{key}", "\u{202e}".repeat(10_000));
    let record = serde_json::json!({"$type": "lr/named/v1", name: 1}).to_string();
    for json in [false, true] {
        let log = counting.workdir().join("runs.log");
        let before = std::fs::read_to_string(&log).unwrap().lines().count();
        let mut arguments = vec!["put", "--strict", "/n/a"];
        if json {
            arguments.insert(0, "--json");
        }
        let ran = super::scanned(
            scenario.workdir(),
            program.clone(),
            None,
            &arguments,
            record.as_bytes(),
        );
        let shown = format!("{}{}", super::text(&ran.stdout), super::text(&ran.stderr));
        assert_eq!(ran.code, 1, "{shown}");
        assert!(shown.contains("board::record::invalid"), "{shown}");
        assert!(!shown.contains(&key[4..]), "{shown}");
        let runs = std::fs::read_to_string(&log).unwrap().lines().count() - before;
        assert!(runs <= 4, "json {json}: {runs} scans");
    }
}
