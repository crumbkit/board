//! The suite-loop skill that the runs plugin ships: the files it embeds,
//! and its weekly prompt's commands run against a board that enables runs
//! and tasks, week after week. Each week does what the prompt's steps 5 to 9
//! say, with the prompt's own query and task template, so a change to either
//! is tested here.

use super::*;
use crate::skills::SKILLS;

/// The text of `file` in the embedded suite-loop skill.
fn shipped_file(file: &str) -> String {
    let skill = (SKILLS.iter())
        .find(|skill| skill.name == "suite-loop")
        .expect("suite-loop is embedded");
    let (_, bytes) = (skill.files.iter())
        .find(|(path, _)| *path == file)
        .unwrap_or_else(|| panic!("suite-loop embeds no {file}"));
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The one fenced block of `language` in `text`.
fn block(text: &str, language: &str) -> String {
    let fence = format!("```{language}");
    let mut blocks = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line.trim() != fence {
            continue;
        }
        let body: Vec<&str> = (lines.by_ref())
            .take_while(|line| line.trim() != "```")
            .collect();
        blocks.push(body.join("\n"));
    }
    assert_eq!(
        blocks.len(),
        1,
        "weekly-suite.md holds one {language} block"
    );
    blocks.remove(0)
}

/// Each `{{name}}` placeholder `text` holds, in order of first use.
fn placeholders(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let end = rest[start..].find("}}").expect("a placeholder is closed") + start;
        let name = rest[start + 2..end].to_owned();
        if !found.contains(&name) {
            found.push(name);
        }
        rest = &rest[end + 2..];
    }
    found
}

#[test]
fn the_skill_ships_its_procedure_and_the_weekly_prompt_with_three_placeholders() {
    let skill = (SKILLS.iter())
        .find(|skill| skill.name == "suite-loop")
        .expect("suite-loop is embedded");
    assert_eq!(skill.plugin, "runs");
    let files: Vec<&str> = skill.files.iter().map(|(path, _)| *path).collect();
    assert_eq!(files, ["SKILL.md", "weekly-suite.md"]);
    let mut names = placeholders(&shipped_file("weekly-suite.md"));
    names.sort();
    assert_eq!(names, ["board", "checkout", "suite"]);
    assert_eq!(placeholders(&shipped_file("SKILL.md")).len(), 3);
}

#[test]
fn the_prompt_routes_by_the_typed_runner_and_never_by_the_method() {
    let prompt = shipped_file("weekly-suite.md");
    for field in ["`runner`", "`command`", "`standard`", "`cases`", "`task`"] {
        assert!(prompt.contains(field), "the prompt never names {field}");
    }
    assert!(
        prompt.contains("Never read the suite's `method`"),
        "the prompt must forbid routing by method"
    );
}

/// A board that enables runs and tasks, holding the suite `/suites/app-tests`
/// that lists the cases `login` and `signup`.
fn board() -> Fixture {
    let board = Fixture::enabling(&["runs", "tasks"]);
    board.write(SUITE_FILE, &suite(&["login", "signup"]));
    board
}

const SUITE: &str = "/suites/app-tests";
const SUITE_FILE: &str = "suites/app-tests.json";
const OTHER: &str = "/projects/x/suites/app-tests";
const OTHER_FILE: &str = "projects/x/suites/app-tests.json";

/// A suite the loop runs by its command, listing `cases`.
fn suite(cases: &[&str]) -> String {
    let cases: Vec<Value> = cases.iter().map(|id| json!({"id": id})).collect();
    json!({
        "$type": "runs/suite/v1",
        "kind": "test",
        "method": "Run bin/test.",
        "runner": "command",
        "command": "bin/test",
        "cases": cases,
    })
    .to_string()
}

/// Each case of `suite` and the open task that tracks it, from the prompt's
/// query.
fn tracked(board: &Fixture, suite: &str) -> Vec<(String, String)> {
    let sql = block(&shipped_file("weekly-suite.md"), "sql").replace("{{suite}}", suite);
    let report = board.json(&["query", &sql]);
    let rows = report["data"]
        .as_array()
        .unwrap_or_else(|| panic!("{report}"));
    (rows.iter())
        .map(|row| {
            let text = |n: usize| row[n].as_str().unwrap().to_owned();
            (text(0), text(1))
        })
        .collect()
}

/// The task the prompt's template gives a failed `case` of `suite` in the
/// run at `run`.
fn task_text(suite: &str, case: &str, run: &str, note: &str) -> String {
    let today = day_text();
    block(&shipped_file("weekly-suite.md"), "markdown")
        .replace("<suite path>", suite)
        .replace("<case>", case)
        .replace("<run path>", run)
        .replace("<today>", &today)
        .replace("<note>", note)
        + "\n"
}

/// The time `minutes` ago in UTC, as RFC 3339.
fn minutes_ago(minutes: i64) -> String {
    let now = jiff::Timestamp::now();
    let then = now.checked_sub(jiff::Span::new().minutes(minutes)).unwrap();
    then.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Today in UTC, as `YYYY-MM-DD`.
fn day_text() -> String {
    (jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::UTC))
        .date()
        .to_string()
}

/// What a week's run gave: each case it gives a result and that result's
/// outcome.
type Outcomes<'a> = &'a [(&'a str, &'a str)];

/// What one week of the loop wrote and changed.
#[derive(Debug, Default)]
struct Week {
    run: String,
    added: Vec<String>,
    closed: Vec<String>,
    dropped: Vec<String>,
}

/// Runs the prompt's steps 5 to 9 for `suite`, whose run `id` gave
/// `outcomes`. `cases` is the suite's listed cases now.
fn week(board: &Fixture, suite: &str, id: &str, cases: &[&str], outcomes: Outcomes) -> Week {
    let name = suite.rsplit('/').next().unwrap();
    let run = format!("{suite}/runs/{id}");
    let before = tracked(board, suite);
    let task_of = |case: &str| {
        (before.iter())
            .find(|(tracked, _)| tracked == case)
            .map(|(_, task)| task.clone())
    };
    let mut week = Week {
        run: run.clone(),
        ..Week::default()
    };
    let mut lines = Vec::new();
    let mut results = Vec::new();
    for (case, outcome) in outcomes {
        let mut result = json!({"case": case, "outcome": outcome});
        if *outcome != "pass" {
            result["note"] = json!(format!("{case} failed in week {id}"));
        }
        let task = task_of(case).or_else(|| {
            (["fail", "error"].contains(outcome)).then(|| {
                let path = format!("/tasks/{name}-{case}-{id}.md");
                let note = result["note"].as_str().unwrap();
                lines.push(json!({
                    "path": path, "expect": "none",
                    "text": task_text(suite, case, &run, note),
                }));
                week.added.push(path.clone());
                path
            })
        });
        if let Some(task) = task {
            result["task"] = json!(task);
        }
        results.push(result);
    }
    let record = json!({
        "$type": "runs/run/v1",
        "suite": suite,
        "by": {"program": "claude-code"},
        "started": minutes_ago(10),
        "finished": minutes_ago(5),
        "scope": "full",
        "dirty": false,
        "versions": {"example/app": "38a3b7e0c2d14f5a6b7c8d9e0f1a2b3c4d5e6f70"},
        "results": results,
        "setup": "Weekly scheduled task in Claude Code Desktop.",
    });
    lines.insert(0, json!({"path": run, "expect": "none", "record": record}));
    let batch: Vec<String> = lines.iter().map(Value::to_string).collect();
    let put = board.run_with(&["put", "--batch"], &(batch.join("\n") + "\n"));
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    for (case, task) in &before {
        let outcome = (outcomes.iter()).find(|(given, _)| given == case);
        if !cases.contains(&case.as_str()) {
            board.call("tasks.ref", &["--path", task, "--add", &run]);
            board.call("tasks.drop", &["--path", task]);
            week.dropped.push(task.clone());
        } else if outcome.is_some_and(|(_, outcome)| *outcome == "pass") {
            board.call("tasks.done", &["--path", task]);
            week.closed.push(task.clone());
        }
    }
    week
}

/// The `status` a Markdown task's frontmatter holds.
fn status(board: &Fixture, task: &str) -> String {
    let text = board.read(task.trim_start_matches('/'));
    let line = (text.lines())
        .find(|line| line.starts_with("status:"))
        .unwrap_or_else(|| panic!("{task} has no status:\n{text}"));
    line["status:".len()..].trim().trim_matches('"').to_owned()
}

/// The results of the run at `run`, read from its file.
fn results(board: &Fixture, run: &str) -> Value {
    let file = format!("{}.json", run.trim_start_matches('/'));
    let record: Value = serde_json::from_str(&board.read(&file)).unwrap();
    record["results"].clone()
}

#[test]
fn a_failing_case_gets_one_task_that_the_next_failure_names_again() {
    let board = board();
    let first = week(
        &board,
        SUITE,
        "1",
        &["login", "signup"],
        &[("login", "fail"), ("signup", "pass")],
    );
    assert_eq!(first.added, ["/tasks/app-tests-login-1.md"]);
    let task = first.added[0].clone();
    assert_eq!(tracked(&board, SUITE), [("login".to_owned(), task.clone())]);
    assert_eq!(status(&board, &task), "open");
    let second = week(
        &board,
        SUITE,
        "2",
        &["login", "signup"],
        &[("login", "fail"), ("signup", "pass")],
    );
    assert!(second.added.is_empty(), "{second:?}");
    assert_eq!(results(&board, &second.run)[0]["task"], json!(task));
    assert_eq!(tracked(&board, SUITE), [("login".to_owned(), task)]);
}

#[test]
fn retitling_the_task_changes_nothing_and_a_hand_written_task_is_never_tracked() {
    let board = board();
    let first = week(&board, SUITE, "1", &["login"], &[("login", "fail")]);
    let task = first.added[0].clone();
    let file = task.trim_start_matches('/');
    let retitled = board.read(file).replace(
        "title: \"/suites/app-tests: login fails\"",
        "title: \"Fix the login page\"",
    );
    assert!(retitled.contains("Fix the login page"), "{retitled}");
    board.write(file, &retitled).write(
        "tasks/by-hand.md",
        "---\n$type: \"tasks/task/v3\"\ntitle: \"/suites/app-tests: login fails\"\n\
         status: \"open\"\n---\n\nWritten by hand.\n",
    );
    assert_eq!(tracked(&board, SUITE), [("login".to_owned(), task.clone())]);
    let second = week(&board, SUITE, "2", &["login"], &[("login", "pass")]);
    assert_eq!(second.closed, [task.as_str()]);
    assert_eq!(status(&board, &task), "done");
    assert_eq!(status(&board, "/tasks/by-hand.md"), "open");
}

#[test]
fn two_suites_whose_paths_end_alike_keep_their_own_tasks() {
    let board = board();
    board.write(OTHER_FILE, &suite(&["login"]));
    let ours = week(&board, SUITE, "1", &["login"], &[("login", "fail")]);
    let theirs = week(&board, OTHER, "1x", &["login"], &[("login", "fail")]);
    assert_eq!(theirs.added.len(), 1, "{theirs:?}");
    assert_ne!(ours.added, theirs.added);
    assert_eq!(
        tracked(&board, SUITE),
        [("login".to_owned(), ours.added[0].clone())]
    );
    assert_eq!(
        tracked(&board, OTHER),
        [("login".to_owned(), theirs.added[0].clone())]
    );
}

#[test]
fn a_task_closes_only_when_its_case_passes_and_a_run_without_the_case_leaves_it_open() {
    let board = board();
    let first = week(
        &board,
        SUITE,
        "1",
        &["login", "signup"],
        &[("login", "fail"), ("signup", "pass")],
    );
    let task = first.added[0].clone();
    let silent = week(
        &board,
        SUITE,
        "2",
        &["login", "signup"],
        &[("signup", "pass")],
    );
    assert!(silent.closed.is_empty(), "{silent:?}");
    let skipped = week(
        &board,
        SUITE,
        "3",
        &["login", "signup"],
        &[("login", "skipped"), ("signup", "pass")],
    );
    assert!(skipped.closed.is_empty(), "{skipped:?}");
    assert_eq!(results(&board, &skipped.run)[0]["task"], json!(task));
    assert_eq!(status(&board, &task), "open");
    let passed = week(
        &board,
        SUITE,
        "4",
        &["login", "signup"],
        &[("login", "pass"), ("signup", "pass")],
    );
    assert_eq!(passed.closed, [task.as_str()]);
    assert_eq!(status(&board, &task), "done");
    assert_eq!(tracked(&board, SUITE), Vec::<(String, String)>::new());
}

#[test]
fn a_case_the_suite_no_longer_lists_has_its_task_dropped_naming_the_run_that_left_it_out() {
    let board = board();
    let first = week(
        &board,
        SUITE,
        "1",
        &["login", "signup"],
        &[("login", "fail")],
    );
    let task = first.added[0].clone();
    board.write(SUITE_FILE, &suite(&["signup"]));
    let later = week(&board, SUITE, "2", &["signup"], &[("signup", "pass")]);
    assert_eq!(later.dropped, [task.as_str()]);
    assert_eq!(status(&board, &task), "dropped");
    let refs = format!("refs:[\"{SUITE}\",\"{}\",\"{}\"]", first.run, later.run);
    let text = board.read(task.trim_start_matches('/')).replace(' ', "");
    assert!(text.contains(&refs), "{text}");
    assert_eq!(tracked(&board, SUITE), Vec::<(String, String)>::new());
}

#[test]
fn a_batch_whose_run_is_invalid_writes_neither_the_run_nor_the_task() {
    let board = board();
    let run = format!("{SUITE}/runs/1");
    let task = "/tasks/app-tests-login-1.md";
    let invalid = json!({
        "$type": "runs/run/v1", "suite": SUITE, "started": "2026-11-30T09:00:00Z",
        "scope": "full", "dirty": false,
        "results": [{"case": "login", "outcome": "fail", "task": task}],
    });
    let lines = [
        json!({"path": run, "expect": "none", "record": invalid}),
        json!({"path": task, "expect": "none",
               "text": task_text(SUITE, "login", &run, "login failed")}),
    ];
    let batch: Vec<String> = lines.iter().map(Value::to_string).collect();
    let put = board.run_with(&["put", "--batch"], &(batch.join("\n") + "\n"));
    assert_ne!(put.code, 0, "{}", text(&put.stdout));
    assert!(
        text(&put.stderr).contains("board::record::invalid"),
        "{}",
        text(&put.stderr)
    );
    let missing = board.run(&["get", &run]);
    assert_ne!(missing.code, 0);
    assert!(
        !board
            .board
            .workdir()
            .join("tasks/app-tests-login-1.md")
            .exists()
    );
}

/// How a session of the weekly prompt was started.
#[derive(Clone, Copy, Debug)]
enum Start {
    /// The scheduled task started it with the prompt alone.
    Schedule,
    /// A person started it, with the prompt's hand-start line above it.
    Hand,
}

/// The line a person puts above the prompt to start a run by hand.
const BY_HAND: &str = "Started by hand.";

/// Whether the prompt's step 1 stops a session started by `start`: the
/// scheduled start stops while `runs latest` gives a run younger than the
/// prompt's limit, and a hand start never stops there.
fn stops(board: &Fixture, start: Start) -> bool {
    let prompt = shipped_file("weekly-suite.md");
    let step = (prompt.lines())
        .skip_while(|line| !line.starts_with("1. "))
        .take_while(|line| !line.starts_with("2. "))
        .collect::<Vec<_>>()
        .join(" ");
    let (_, after) = step
        .split_once("`age_s` is below ")
        .expect("step 1 gives a limit");
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    let limit: u64 = digits.parse().unwrap();
    assert_eq!(limit, 6 * 24 * 60 * 60);
    assert!(step.contains(&format!("`{BY_HAND}`")), "{step}");
    match start {
        Start::Hand => false,
        Start::Schedule => {
            let latest = board.call("runs.latest", &["--suite", SUITE]);
            (latest["run"]["age_s"].as_u64()).is_some_and(|age| age < limit)
        }
    }
}

/// The paths of `suite`'s runs in the board.
fn runs(board: &Fixture, suite: &str) -> Vec<String> {
    let sql = format!(
        "SELECT logical FROM records WHERE type = 'runs/run/v1' \
         AND json_extract(body, '$.suite') = '{suite}' ORDER BY logical"
    );
    let report = board.json(&["query", &sql]);
    (report["data"].as_array().unwrap().iter())
        .map(|row| row[0].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_scheduled_start_within_six_days_of_a_run_stops_and_a_hand_start_records() {
    let board = board();
    assert!(!stops(&board, Start::Schedule), "no run yet");
    let first = week(&board, SUITE, "1", &["login"], &[("login", "fail")]);
    assert!(stops(&board, Start::Schedule));
    assert!(!stops(&board, Start::Hand));
    let by_hand = week(&board, SUITE, "2", &["login"], &[("login", "pass")]);
    assert_eq!(
        runs(&board, SUITE),
        [first.run.as_str(), by_hand.run.as_str()]
    );
    assert_eq!(by_hand.closed, first.added);
    let latest = board.call("runs.latest", &["--suite", SUITE]);
    assert_eq!(latest["run"]["path"], json!(by_hand.run));
    assert!(
        stops(&board, Start::Schedule),
        "a hand run counts as recorded"
    );
}

#[test]
fn a_scheduled_start_after_six_days_records_as_a_hand_start_does() {
    let board = board();
    let old = json!({
        "$type": "runs/run/v1", "suite": SUITE, "by": {"program": "claude-code"},
        "started": minutes_ago(7 * 24 * 60), "finished": minutes_ago(7 * 24 * 60 - 5),
        "scope": "full", "dirty": false, "results": [],
    });
    board.write("suites/app-tests/runs/0.json", &old.to_string());
    assert!(!stops(&board, Start::Schedule));
    assert!(!stops(&board, Start::Hand));
}

#[test]
fn the_skill_says_how_to_start_a_run_by_hand() {
    let skill = shipped_file("SKILL.md");
    assert!(skill.contains(&format!("`{BY_HAND}`")), "{skill}");
}
