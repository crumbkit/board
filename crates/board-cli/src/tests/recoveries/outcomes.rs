//! The exit code, code and message of every start line of the recovery
//! check, pinned in each part's `outcomes.txt`, one test for each part. A change to what a refusal offers next
//! leaves this file as it is, so the file shows that no refusal changed its
//! code, its message or its exit code.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::parts::{
    EARLIER_DEGRADED_ENTRIES, KNOWN_BOARDS_AND_SYNCS, LATER_DEGRADED_ENTRIES, PLUGIN_CALLS, Part,
    REFUSALS_ON_THE_SEED, STARLARK_PLUGINS, WRITES_AND_OTHER_BOARDS,
};
use super::*;

/// Board's failures as [`BoardReader`] reads them, each with one hint as its
/// only step, so the check runs each start and follows no step.
struct Stopping;

impl FailureReader for Stopping {
    fn read(&self, out: &str, err: &str) -> Vec<ReadFailure> {
        let failures = BoardReader::default().read(out, err).into_iter();
        failures
            .map(|failure| {
                let stop = RecoveryStep::Hint("stop at the start".to_owned());
                let fields = failure.fields().to_vec();
                let message = failure.message().unwrap_or_default().to_owned();
                ReadFailure::new(failure.code().to_owned(), vec![stop])
                    .with_fields(fields)
                    .with_message(message)
            })
            .collect()
    }
}

/// A shell script that runs `binary` with its own arguments, standard input
/// and standard error, and keeps each run's arguments, standard output and
/// exit code in a folder of its own below `log`.
fn recording(binary: &str, log: &Path) -> String {
    let log = log.to_str().unwrap();
    format!(
        "#!/bin/sh\n\
         run=$(mktemp -d '{log}/run.XXXXXXXX') || exit 3\n\
         printf '%s\\0' \"$@\" > \"$run/args\"\n\
         '{binary}' \"$@\" > \"$run/out\"\n\
         code=$?\n\
         cat \"$run/out\"\n\
         echo \"$code\" > \"$run/exit\"\n\
         exit \"$code\"\n"
    )
}

/// `text` with each temporary directory written as `<tmp>`, so the file
/// reads the same on every run.
fn steady(text: &str) -> String {
    let temp = std::env::temp_dir();
    let temp = temp.to_str().unwrap().trim_end_matches('/');
    let text = text.replace(&format!("/private{temp}"), "<tmp>");
    let mut text = text.replace(temp, "<tmp>");
    while let Some(at) = text.find(".tmp") {
        let end = (text[at + 4..].char_indices())
            .find(|(_, c)| !c.is_ascii_alphanumeric())
            .map_or(text.len(), |(offset, _)| at + 4 + offset);
        text.replace_range(at..end, "<dir>");
    }
    // crumbkit-test names its fixture copies after the process and a count.
    let mut from = 0;
    while let Some(found) = text[from..].find("crumbkit-test-") {
        let at = from + found + "crumbkit-test-".len();
        let end = (text[at..].char_indices())
            .find(|(_, c)| !c.is_ascii_digit() && *c != '-')
            .map_or(text.len(), |(offset, _)| at + offset);
        text.replace_range(at..end, "<n>-");
        from = at;
    }
    text
}

/// One run's words, exit code, and the code and message of each failure its
/// standard output holds.
fn outcome(run: &Path) -> String {
    let read = |name: &str| std::fs::read(run.join(name)).unwrap();
    let words: Vec<String> = (read("args").split(|byte| *byte == 0))
        .filter(|word| !word.is_empty())
        .map(|word| {
            let word = String::from_utf8_lossy(word);
            let plain = (word.chars()).all(|c| c.is_ascii_alphanumeric() || "/._-:=,@".contains(c));
            if plain {
                word.into_owned()
            } else {
                format!("{word:?}")
            }
        })
        .collect();
    let exit = String::from_utf8(read("exit")).unwrap();
    let mut lines = vec![
        format!("board {}", words.join(" ")),
        format!("  exits {}", exit.trim()),
    ];
    let out = String::from_utf8_lossy(&read("out")).into_owned();
    match serde_json::from_str::<Value>(&out) {
        Ok(document) => {
            let failures = document["failures"].as_array().into_iter().flatten();
            let rows = document["data"].as_array().into_iter().flatten();
            let failed = std::iter::once(&document).chain(failures).chain(rows);
            for failure in failed {
                if let Some(code) = failure["code"].as_str() {
                    let message = failure["message"].as_str().unwrap_or_default();
                    lines.push(format!("  {code}: {message}"));
                }
            }
        }
        Err(_) => lines.push("  prints no JSON document".to_owned()),
    }
    steady(&lines.join("\n"))
}

/// Runs each start of `part` and compares each run's outcome with the part's
/// `outcomes.txt`.
fn keeps(part: &Part) {
    let starts = part.starts(false);
    let log = Scenario::new();
    let runs = log.workdir().join("runs");
    log.write("runs/.kept", Item::File(""))
        .write("board", Item::Executable(&recording(&binary(), &runs)));
    let wrapper = log.workdir().join("board").to_str().unwrap().to_owned();
    let stopping = Stopping;
    let examples = Examples::new(&wrapper, "")
        .env(ENV)
        .allow(part.allow)
        .failure_reader(&stopping);
    let codes = part.codes();
    let recoveries = Recoveries::new(examples, &codes).starts(&starts.failing);
    let goldens = tempfile::tempdir().unwrap();
    let goldens = goldens.path().to_str().unwrap().to_owned();
    // The check panics here, for each step it does not follow and for the
    // chains file it has no copy of, but it has run every start. The file
    // below holds each start's run, so a start the check did not run shows
    // there as a difference.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        Suite::new(build)
            .goldens(&goldens)
            .recoveries(recoveries)
            .run(Check::Recoveries);
    }));
    let mut outcomes: Vec<String> = (std::fs::read_dir(&runs).unwrap())
        .map(|run| run.unwrap().path())
        .filter(|run| run.is_dir())
        .map(|run| outcome(&run))
        .collect();
    outcomes.sort();
    let report = outcomes.join("\n\n") + "\n";
    let file = format!("{}/outcomes.txt", part.goldens());
    let pinned = std::fs::read_to_string(&file).unwrap_or_default();
    assert!(
        pinned == report,
        "a start's exit code, code or message differs from src/tests/recoveries/{}/outcomes.txt, at {}; \
         a change that adds or removes a start replaces the file with this:\n{report}",
        part.name,
        first_difference(&pinned, &report)
    );
}

#[test]
fn each_start_among_checks_and_reads_of_earlier_degraded_entries_keeps_its_exit_code_code_and_message()
 {
    keeps(&EARLIER_DEGRADED_ENTRIES);
}

#[test]
fn each_start_among_checks_and_reads_of_later_degraded_entries_keeps_its_exit_code_code_and_message()
 {
    keeps(&LATER_DEGRADED_ENTRIES);
}

#[test]
fn each_start_among_refusals_and_refused_puts_on_the_seed_keeps_its_exit_code_code_and_message() {
    keeps(&REFUSALS_ON_THE_SEED);
}

#[test]
fn each_start_among_writes_and_boards_apart_from_the_seed_keeps_its_exit_code_code_and_message() {
    keeps(&WRITES_AND_OTHER_BOARDS);
}

#[test]
fn each_start_among_plugin_calls_keeps_its_exit_code_code_and_message() {
    keeps(&PLUGIN_CALLS);
}

#[test]
fn each_start_among_known_boards_syncs_skills_and_repositories_keeps_its_exit_code_code_and_message()
 {
    keeps(&KNOWN_BOARDS_AND_SYNCS);
}

#[test]
fn each_start_among_starlark_plugins_keeps_its_exit_code_code_and_message() {
    keeps(&STARLARK_PLUGINS);
}

/// The first line where `pinned` and `report` differ, with each side.
fn first_difference(pinned: &str, report: &str) -> String {
    let (mut pinned, mut report) = (pinned.lines(), report.lines());
    for number in 1.. {
        match (pinned.next(), report.next()) {
            (None, None) => break,
            (left, right) if left != right => {
                return format!(
                    "line {number}: pinned {:?}, now {:?}",
                    left.unwrap_or("<end>"),
                    right.unwrap_or("<end>")
                );
            }
            _ => {}
        }
    }
    String::new()
}
