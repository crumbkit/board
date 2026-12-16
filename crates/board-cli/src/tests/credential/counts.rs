//! How many times a refusal runs gitleaks. A refusal that lists every
//! fault runs it no more often than main a841ddbe runs it to refuse the
//! same record with one fault, which this module's counts were measured
//! against by running the same tests on main.

use std::ffi::OsString;

use board_model::canonical_json;
use board_scenario::{Item, Scenario};
use serde_json::Value;

/// A scenario that holds a gitleaks that runs the real one and adds a
/// line to `runs.log` beside it for each `stdin` scan, and that gitleaks's
/// path.
pub(super) fn counting_gitleaks() -> (Scenario, OsString) {
    let counting = Scenario::new();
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

/// The schema of `lr/counted/v1` and of the plugin `counted`'s output: an
/// object whose every property is a string.
fn counted_schema() -> Value {
    serde_json::json!({"type": "object", "additionalProperties": {"type": "string"}})
}

/// A board with `lr/counted/v1` and the Starlark plugin `counted`, whose
/// `go` returns its input and checks its output with the type's schema.
fn counted_board() -> Scenario {
    let scenario = super::uncommitted();
    let plugin = serde_json::json!({
        "$type": "board/plugin/v1",
        "summary": "Return the input.",
        "capabilities": [{
            "name": "go",
            "description": "Return the input.",
            "input": {"type": "object"},
            "output": counted_schema(),
            "read_only": true,
        }],
        "writes": [],
    });
    scenario
        .write(
            ".board/types/lr/counted/v1.schema.json",
            Item::File(&counted_schema().to_string()),
        )
        .write(
            "plugins/counted/plugin.json",
            Item::File(&plugin.to_string()),
        )
        .write(
            "plugins/counted/main.star",
            Item::File("def go(input):\n    return input\n"),
        );
    scenario
}

/// The gitleaks runs of `board <arguments>` with `stdin` on `scenario`,
/// counted by the gitleaks at `program` in its `runs.log`, and what the
/// run printed.
fn runs(
    scenario: &Scenario,
    (counting, program): &(Scenario, OsString),
    arguments: &[&str],
    stdin: &str,
) -> (usize, String) {
    let log = counting.workdir().join("runs.log");
    let before = std::fs::read_to_string(&log).unwrap().lines().count();
    let ran = super::scanned(
        scenario.workdir(),
        program.clone(),
        None,
        arguments,
        stdin.as_bytes(),
    );
    let shown = format!("{}{}", super::text(&ran.stdout), super::text(&ran.stderr));
    let after = std::fs::read_to_string(&log).unwrap().lines().count();
    (after - before, shown)
}

/// Each refusal measured, with the code it prints, and the runs main
/// a841ddbe made for it with a plain property name and with an AWS key as
/// the name. At f7eff3fd the batch ran 6 and 6, and `plugin run` 2 and 3.
fn refusals(name: &str) -> Vec<(Vec<String>, String, &'static str, [usize; 2])> {
    let record = serde_json::json!({"$type": "lr/counted/v1", name: 1});
    let input = serde_json::json!({name: 1}).to_string();
    let batch = format!(
        "{}\n",
        serde_json::json!({"path": "/n/b", "record": record})
    );
    let owned = |arguments: &[&str]| arguments.iter().map(|each| (*each).to_owned()).collect();
    vec![
        (
            owned(&["put", "--strict", "/n/a"]),
            record.to_string(),
            "board::record::invalid",
            [4, 4],
        ),
        (
            owned(&["put", "--strict", "--batch"]),
            batch,
            "board::record::invalid",
            [4, 5],
        ),
        (
            owned(&[
                "plugin",
                "run",
                "--name",
                "counted",
                "--capability",
                "go",
                "--input",
                &input,
            ]),
            String::new(),
            "board::plugin::bad_output",
            [1, 2],
        ),
    ]
}

#[test]
fn a_refusal_runs_gitleaks_no_more_often_than_main_in_text_and_json() {
    let scenario = counted_board();
    let counting = counting_gitleaks();
    let key = super::aws_key();
    for (keyed, name) in [(0, "plain".to_owned()), (1, key.clone())] {
        for (arguments, stdin, code, most) in refusals(&name) {
            for json in [false, true] {
                let mut all: Vec<&str> = arguments.iter().map(String::as_str).collect();
                if json {
                    all.insert(0, "--json");
                }
                let (ran, shown) = runs(&scenario, &counting, &all, &stdin);
                assert!(shown.contains(code), "{all:?}: {shown}");
                assert!(!shown.contains("committed"), "{all:?}: {shown}");
                assert!(!shown.contains(&key[4..]), "{all:?}: {shown}");
                assert!(
                    ran <= most[keyed],
                    "{all:?} with name {name}: {ran} gitleaks runs, main {}",
                    most[keyed]
                );
            }
        }
    }
}

/// A warned put reads the record's faults as the record holds them, then
/// the warning that quotes them, then the write, with one process each. A
/// fault that holds a key costs the second round that checks its cut. A
/// batch reads each warned line's faults and warning in the same way and
/// the write once.
#[test]
fn a_warned_put_runs_gitleaks_twice_for_its_warning_and_once_for_its_write() {
    let record = |name: &str| serde_json::json!({"$type": "lr/counted/v1", name: 1});
    let line = |at: usize, name: &str| {
        let path = format!("/n/{at}");
        format!(
            "{}\n",
            serde_json::json!({"path": path, "record": record(name)})
        )
    };
    let key = super::aws_key();
    let counting = counting_gitleaks();
    for (name, single, triple) in [("plain", 3, 7), (key.as_str(), 4, 10)] {
        let scenario = counted_board();
        let held = canonical_json(&record(name));
        let schema = counted_schema().to_string();
        let files: Vec<(String, &str)> = std::iter::once((
            ".board/types/lr/counted/v1.schema.json".to_owned(),
            schema.as_str(),
        ))
        .chain((0..3).map(|at| (format!("n/{at}.json"), held.as_str())))
        .collect();
        for (at, text) in &files {
            scenario.write(at, Item::File(text));
        }
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(at, text)| (at.as_str(), *text))
            .collect();
        scenario.commit(&files);
        let lines: String = (0..3).map(|at| line(at, name)).collect();
        for (arguments, stdin, most) in [
            (vec!["put", "/n/0"], record(name).to_string(), single),
            (vec!["put", "--batch"], lines, triple),
        ] {
            for json in [false, true] {
                let mut all = arguments.clone();
                if json {
                    all.insert(0, "--json");
                }
                let (ran, shown) = runs(&scenario, &counting, &all, &stdin);
                assert!(
                    shown.contains("warning: board::record::invalid: "),
                    "{shown}"
                );
                assert!(!shown.contains(&key[4..]), "{shown}");
                assert_eq!(ran, most, "{all:?} with name {name}: {shown}");
            }
        }
    }
}
