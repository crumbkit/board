//! When gitleaks cannot finish the scan of what a failed run printed,
//! because it is missing, has no scratch folder, or runs past its 30 s
//! deadline, the run prints no credential: a run refused as unscanned is
//! refused so again, and any other failed run prints `*` for each text.
//! The run keeps its exit code. Each twin runs the real gitleaks and
//! prints the refusal as main does.

use std::ffi::OsString;

use board_scenario::credentials::shapes;
use board_scenario::{Item, Scenario};
use serde_json::json;

use super::{gitleaks, scanned, uncommitted};
use crate::tests::text;

/// Each shape's value, drawn once for a test.
fn values() -> Vec<String> {
    shapes().into_iter().map(|(_, value)| value).collect()
}

/// The first of `values` that `shown` holds, if any.
fn held<'a>(shown: &str, values: &'a [String]) -> Option<&'a str> {
    (values.iter())
        .find(|value| shown.contains(value.as_str()))
        .map(String::as_str)
}

/// A batch whose every line names a path that does not parse, with a
/// shape in it, so the put refuses it as it is read, quoting each path.
fn unparsed_batch(values: &[String]) -> String {
    let mut batch = String::new();
    for value in values {
        let line = json!({"path": format!("/tasks//{value}"), "record": {"$type": "lr/task/v1"}});
        batch.push_str(&line.to_string());
        batch.push('\n');
    }
    batch
}

/// A command line refused for its `--expect`, which quotes `values` on
/// one line, and a put refused for the batch it reads, a line for each of
/// `values`, as text and as JSON, with the batch each reads.
fn refused_runs(values: &[String]) -> Vec<(Vec<String>, String)> {
    let (expect, batch) = (values.join(" "), unparsed_batch(values));
    let lines = [
        (vec!["put", "/tasks/a", "--expect", &expect], String::new()),
        (vec!["put", "--batch"], batch),
    ];
    (lines.into_iter())
        .flat_map(|(line, stdin)| {
            let json: Vec<&str> = std::iter::once("--json")
                .chain(line.iter().copied())
                .collect();
            [(line, stdin.clone()), (json, stdin)]
        })
        .map(|(line, stdin)| (line.into_iter().map(str::to_owned).collect(), stdin))
        .collect()
}

/// What a refused run prints, and the code it reports, by whether it read
/// a batch.
fn expected(line: &[String]) -> (&'static str, u8) {
    if line.iter().any(|word| word == "--batch") {
        ("board::put::unscanned", 1)
    } else {
        ("board::cli::usage", 2)
    }
}

/// `board <line>` in `directory` with `stdin`, running the gitleaks at `program`, with
/// the cache folder `cache` when one is given.
fn ran(
    directory: &std::path::Path,
    program: OsString,
    cache: Option<&std::path::Path>,
    line: &[String],
    stdin: &str,
) -> crate::report::Output {
    let arguments: Vec<&str> = line.iter().map(String::as_str).collect();
    match cache {
        None => scanned(directory, program, None, &arguments, stdin.as_bytes()),
        Some(cache) => {
            let environment = board_plugin::Environment {
                gitleaks: Some(program),
                ..board_plugin::Environment::default()
            };
            crate::tests::board_environment(
                directory,
                Some(cache),
                None,
                environment,
                &arguments,
                stdin.as_bytes(),
            )
        }
    }
}

/// Checks that a run whose output scan could not finish printed no shape,
/// kept its exit code, and printed the unscanned refusal or only `*`.
fn assert_unshown(
    failure: &str,
    values: &[String],
    line: &[String],
    output: &crate::report::Output,
) {
    let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
    let (code, exit) = expected(line);
    assert_eq!(held(&shown, values), None, "{failure} {line:?}: {shown}");
    assert_eq!(output.code, exit, "{failure} {line:?}: {shown}");
    assert_eq!(output.error.as_deref(), Some(code), "{failure} {line:?}");
    if code == "board::put::unscanned" {
        assert!(shown.contains(code), "{failure} {line:?}: {shown}");
        assert!(
            shown.contains("the credential scan could not finish, so nothing is written"),
            "{failure} {line:?}: {shown}"
        );
    } else {
        let printed = shown.replace(['*', '"', '{', '}', ':', ',', ' ', '\n'], "");
        assert_eq!(printed, "", "{failure} {line:?}: {shown}");
    }
}

/// A cache folder whose scratch folder for gitleaks is a file, so no scan
/// can make its scratch directory, and the scratch board that holds it.
fn blocked_cache() -> (Scenario, std::path::PathBuf) {
    let held = Scenario::new();
    held.write("cache/board/gitleaks", Item::File("not a folder"));
    let cache = held.workdir().join("cache");
    (held, cache)
}

#[test]
fn a_refused_run_whose_output_scan_cannot_finish_prints_no_shape_and_its_twin_prints_main_refusal()
{
    let scenario = uncommitted();
    let missing = scenario.workdir().join("../absent/gitleaks");
    let (_held, cache) = blocked_cache();
    let values = values();
    for (line, stdin) in refused_runs(&values) {
        let output = ran(
            scenario.workdir(),
            missing.clone().into_os_string(),
            None,
            &line,
            &stdin,
        );
        assert_unshown("missing", &values, &line, &output);
        let output = ran(scenario.workdir(), gitleaks(), Some(&cache), &line, &stdin);
        assert_unshown("unwritable", &values, &line, &output);
    }
    for (line, stdin) in refused_runs(&["plain7value".to_owned()]) {
        let output = ran(scenario.workdir(), gitleaks(), None, &line, &stdin);
        let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
        let code = if line.iter().any(|word| word == "--batch") {
            ("board::put::invalid", 1)
        } else {
            expected(&line)
        };
        assert_eq!(output.error.as_deref(), Some(code.0), "{line:?}: {shown}");
        assert_eq!(output.code, code.1, "{line:?}: {shown}");
        assert!(shown.contains("plain7value"), "{line:?}: {shown}");
    }
    assert!(!scenario.workdir().join("tasks/a.json").exists());
}

/// A gitleaks that answers `version` and then sleeps past Board's 30 s
/// deadline.
const SLOW: &str = concat!(
    "#!/bin/sh\n",
    "case \"$1\" in version) echo 8.30.1; exit 0 ;; esac\n",
    "sleep 40\n",
);

#[test]
fn a_refused_run_whose_output_scan_runs_past_its_deadline_prints_no_shape() {
    let scenario = uncommitted();
    let fake = Scenario::new();
    fake.write("gitleaks", Item::Executable(SLOW));
    let program = fake.workdir().join("gitleaks").into_os_string();
    let values = values();
    std::thread::scope(|scope| {
        let runs: Vec<_> = (refused_runs(&values).into_iter())
            .map(|(line, stdin)| {
                let (directory, program) = (scenario.workdir(), program.clone());
                scope.spawn(move || {
                    let output = ran(directory, program, None, &line, &stdin);
                    (line, output)
                })
            })
            .collect();
        for run in runs {
            let (line, output) = run.join().unwrap();
            assert_unshown("slow", &values, &line, &output);
        }
    });
}
