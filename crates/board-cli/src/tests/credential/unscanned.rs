//! When gitleaks cannot finish the scan of what a failed run printed,
//! because it is missing, has no scratch folder, or runs past its 30 s
//! deadline, the run prints no credential: a run refused as unscanned is
//! refused so again, and any other failed run prints the unshown refusal,
//! with the scan's reason, in place of all it printed. The run keeps its
//! exit code. The twin runs the real gitleaks and prints each refusal of a
//! plain value as main prints it, byte for byte; it also passes on main's
//! code.

use std::ffi::OsString;

use board_scenario::credentials::shapes;
use board_scenario::{Item, Scenario};
use serde_json::json;

use super::{gitleaks, scanned, uncommitted, unshown_reason};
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
) -> board_cli::report::Output {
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
/// kept its exit code, and printed the unscanned refusal, or the unshown
/// refusal alone with a reason `why` admits.
fn assert_unshown(
    failure: &str,
    values: &[String],
    line: &[String],
    output: &board_cli::report::Output,
    why: &dyn Fn(&str) -> bool,
) {
    let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
    let (code, exit) = expected(line);
    assert_eq!(held(&shown, values), None, "{failure} {line:?}: {shown}");
    assert_eq!(output.code, exit, "{failure} {line:?}: {shown}");
    if code == "board::put::unscanned" {
        assert_eq!(output.error.as_deref(), Some(code), "{failure} {line:?}");
        assert!(shown.contains(code), "{failure} {line:?}: {shown}");
        assert!(
            shown.contains("the credential scan could not finish, so nothing is written"),
            "{failure} {line:?}: {shown}"
        );
    } else {
        let reason = unshown_reason(output);
        assert!(
            reason.as_deref().is_some_and(why),
            "{failure} {line:?}: {reason:?}: {shown}"
        );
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
fn a_refused_run_whose_output_scan_cannot_finish_prints_the_unshown_refusal_and_no_shape() {
    let scenario = uncommitted();
    let missing = scenario.workdir().join("../absent/gitleaks");
    let (_held, cache) = blocked_cache();
    let values = values();
    let absent = format!("no gitleaks is installed at {}", missing.display());
    let scratch = format!(
        "Board could not make a scratch folder to scan in under {}; make that folder writable, or set XDG_CACHE_HOME to one that is",
        cache.join("board/gitleaks").display()
    );
    for (line, stdin) in refused_runs(&values) {
        let output = ran(
            scenario.workdir(),
            missing.clone().into_os_string(),
            None,
            &line,
            &stdin,
        );
        assert_unshown("missing", &values, &line, &output, &|why| why == absent);
        let output = ran(scenario.workdir(), gitleaks(), Some(&cache), &line, &stdin);
        assert_unshown("unwritable", &values, &line, &output, &|why| why == scratch);
    }
    assert!(!scenario.workdir().join("tasks/a.json").exists());
}

/// What main prints on stdout and stderr for each of
/// `refused_runs(["plain7value"])`, in its order: the `--expect` line as
/// text and as JSON, then the batch as text and as JSON.
const PLAIN_RUNS: [(&str, &str); 4] = [
    (
        "",
        "error: invalid value 'plain7value' for '--expect <EXPECT>': must be `none` or a blob id in lowercase hex\n  help:  run `board put -h`\n  code:  board::cli::usage\n",
    ),
    (
        "{\"schema\":\"board/failure/v1\",\"code\":\"board::cli::usage\",\"message\":\"invalid value 'plain7value' for '--expect <EXPECT>': must be `none` or a blob id in lowercase hex\",\"fields\":{\"argument\":\"--expect\",\"value\":\"plain7value\"},\"recovery\":{\"kind\":\"run\",\"call\":\"board put -h\"}}\n",
        "",
    ),
    (
        "",
        "error: the batch is refused\n  help:  fix each line listed, then send the whole batch again; nothing was written\n  code:  board::put::invalid\n  line 1: board::put::invalid: the line is not {path, expect, record}, {path, expect, text}, {path, expect, remove} or {new, record}: \"/tasks//plain7value\" is not a logical path\n",
    ),
    (
        "{\"schema\":\"board/failure/v1\",\"code\":\"board::put::invalid\",\"message\":\"the batch is refused\",\"fields\":{\"refusals\":[{\"code\":\"board::put::invalid\",\"line\":1,\"message\":\"the line is not {path, expect, record}, {path, expect, text}, {path, expect, remove} or {new, record}: \\\"/tasks//plain7value\\\" is not a logical path\"}]},\"recovery\":{\"kind\":\"hint\",\"text\":\"fix each line listed, then send the whole batch again; nothing was written\"}}\n",
        "",
    ),
];

#[test]
fn with_the_real_gitleaks_a_refused_run_prints_a_plain_value_as_main_does() {
    let scenario = uncommitted();
    let runs = refused_runs(&["plain7value".to_owned()]);
    let mut printed = Vec::new();
    for (line, stdin) in runs {
        let output = ran(scenario.workdir(), gitleaks(), None, &line, &stdin);
        let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
        let code = if line.iter().any(|word| word == "--batch") {
            ("board::put::invalid", 1)
        } else {
            expected(&line)
        };
        assert_eq!(output.error.as_deref(), Some(code.0), "{line:?}: {shown}");
        assert_eq!(output.code, code.1, "{line:?}: {shown}");
        let utf8 = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        printed.push((utf8(output.stdout), utf8(output.stderr)));
    }
    let main = PLAIN_RUNS.map(|(stdout, stderr)| (stdout.to_owned(), stderr.to_owned()));
    assert_eq!(printed, main);
    assert!(!scenario.workdir().join("tasks/a.json").exists());
}

/// A gitleaks that answers `version` and sleeps past Board's 30 s deadline
/// on every scan, or, when a file `fail-first` is beside it, fails the first
/// scan at once and sleeps through the later ones.
const SLOW: &str = concat!(
    "#!/bin/sh\n",
    "case \"$1\" in version) echo 8.30.1; exit 0 ;; esac\n",
    "rm \"${0%/*}/fail-first\" 2>/dev/null && exit 1\n",
    "sleep 40\n",
);

/// A refused batch is scanned twice: what its refusal quotes, then what the
/// run prints. Each batch run has a gitleaks of its own whose first scan
/// fails at once, so only the output scan waits out the deadline. Two scans
/// that both run past it take the minute the mutants profile gives a test,
/// and no test covers that.
#[test]
fn a_refused_run_whose_output_scan_runs_past_its_deadline_says_so_and_prints_no_shape() {
    const PAST: &str = "gitleaks ran past its deadline of 30 s after Board sent it ";
    let scenario = uncommitted();
    let values = values();
    std::thread::scope(|scope| {
        let runs: Vec<_> = (refused_runs(&values).into_iter())
            .map(|(line, stdin)| {
                let directory = scenario.workdir();
                scope.spawn(move || {
                    let fake = Scenario::new();
                    fake.write("gitleaks", Item::Executable(SLOW));
                    if line.iter().any(|word| word == "--batch") {
                        fake.write("fail-first", Item::File(""));
                    }
                    let program = fake.workdir().join("gitleaks").into_os_string();
                    let output = ran(directory, program, None, &line, &stdin);
                    (line, output)
                })
            })
            .collect();
        for run in runs {
            let (line, output) = run.join().unwrap();
            assert_unshown("slow", &values, &line, &output, &|why| {
                why.starts_with(PAST)
            });
            let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
            assert!(shown.contains(PAST), "{line:?}: {shown}");
        }
    });
}
