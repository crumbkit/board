//! What `journeys.run --secret` keeps out of what a run saves and prints:
//! each secret value is `{name}` in steps.json, in the lines `record`
//! gives and in every printed line, while the same value given as a
//! `--var` is saved as it is; and the `review` list a run given `--secret`
//! ends with. The secret is a marker no command, path or blob holds by
//! chance, so finding it anywhere is the mistake.

use super::*;

mod escaped;

const SECRET: &str = "hunter2-marker-q7z";

impl Journeys {
    /// `journeys.run` of `path` into `out` with `flags`, giving its output
    /// and every line it printed on stdout and stderr.
    fn printed_run(&self, path: &str, out: &str, flags: &[&str]) -> (Value, String) {
        let (output, printed) = self.printed(path, out, flags);
        assert_eq!(output.code, 0, "{printed}");
        (json(&output)["data"]["output"].clone(), printed)
    }

    /// `journeys.run` of `path` into `out` with `flags`, which must refuse,
    /// giving the refusal and every line it printed.
    fn printed_refusal(&self, path: &str, out: &str, flags: &[&str]) -> (Value, String) {
        let (output, printed) = self.printed(path, out, flags);
        assert_ne!(output.code, 0, "{printed}");
        (json(&output), printed)
    }

    fn printed(&self, path: &str, out: &str, flags: &[&str]) -> (Output, String) {
        let mut arguments = vec!["--json", "call", "journeys.run", "--path", path];
        arguments.extend_from_slice(&["--out", out]);
        arguments.extend_from_slice(flags);
        let output = self.board.run(&arguments);
        let printed = text(&output.stdout) + &text(&output.stderr);
        (output, printed)
    }

    /// The lines `journeys.record` gives for the run in `out`, as JSON
    /// text, after showing it printed nothing else holding the secret.
    fn recorded(&self, out: &str) -> String {
        let output = self.board.run(&[
            "--json",
            "call",
            "journeys.record",
            "--outs",
            out,
            "--suite",
            "/suites/journeys-app",
        ]);
        let printed = text(&output.stdout) + &text(&output.stderr);
        assert_eq!(output.code, 0, "{printed}");
        json(&output)["data"]["output"]["lines"].to_string()
    }
}

/// Every file the run wrote into `out`, joined.
fn out_files(out: &str) -> String {
    let mut all = String::new();
    for entry in std::fs::read_dir(out).unwrap() {
        all += &String::from_utf8_lossy(&std::fs::read(entry.unwrap().path()).unwrap());
    }
    all
}

fn echoes_the_token() -> String {
    console(
        "1. Use the token",
        "$ echo token {t}\n$ echo {t} >&2\n? 0",
        "",
    )
}

#[test]
fn a_secret_is_in_no_out_file_record_line_or_printed_line_and_its_var_twin_is_in_both() {
    let journeys = Journeys::new();
    let path = journeys.journey("j", "reads", &echoes_the_token());
    let hidden = journeys.out("hidden");
    let secret = format!("t={SECRET}");
    let (summary, printed) = journeys.printed_run(&path, &hidden, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert!(!printed.contains(SECRET), "{printed}");
    assert!(!out_files(&hidden).contains(SECRET));
    let written = steps_file(&hidden);
    let commands = &written["steps"][0]["commands"];
    assert_eq!(commands[0]["command"], "echo token {t}");
    assert_eq!(commands[0]["stdout"], "token {t}\n");
    assert_eq!(commands[1]["stderr"], "{t}\n");
    assert_eq!(written["vars"].get("t"), None, "{written}");
    assert!(!journeys.recorded(&hidden).contains(SECRET));
    let shown = journeys.out("shown");
    journeys.printed_run(&path, &shown, &["--var", &secret]);
    assert!(out_files(&shown).contains(SECRET));
    assert!(journeys.recorded(&shown).contains(SECRET));
}

#[test]
fn a_later_parts_run_without_the_secret_is_blocked_on_its_name() {
    let journeys = Journeys::new();
    let before = format!("{FENCE}console\n$ true\n{FENCE}\n");
    let path = journeys.journey_with("j", "reads", &echoes_the_token(), &before, "");
    let out = journeys.out("j");
    let secret = format!("t={SECRET}");
    journeys.printed_run(&path, &out, &["--parts", "before", "--secret", &secret]);
    let (summary, _) = journeys.printed_run(&path, &out, &["--parts", "steps"]);
    assert_eq!(summary["steps"][1]["verdict"], "blocked", "{summary}");
    assert_eq!(summary["steps"][1]["reason"], "unbound {t}");
}

#[test]
fn a_secret_inside_a_longer_secret_leaves_neither_readable() {
    let journeys = Journeys::new();
    let path = journeys.journey(
        "j",
        "reads",
        &console("1. Both", "$ echo {long} {short}", ""),
    );
    let out = journeys.out("j");
    journeys.printed_run(
        &path,
        &out,
        &["--secret", "short=qrs", "--secret", "long=qrstuv"],
    );
    let command = &steps_file(&out)["steps"][0]["commands"][0];
    assert_eq!(command["command"], "echo {long} {short}");
    assert_eq!(command["stdout"], "{long} {short}\n");
}

#[test]
fn a_failing_step_that_prints_a_secret_to_stderr_shows_its_name_in_the_command_stderr_and_summary()
{
    let journeys = Journeys::new();
    let path = journeys.journey(
        "j",
        "reads",
        &console(
            "1. Fail",
            "$ echo {t} >&2; false\n? 0",
            "- json: /t = \"{t}\"\n",
        ),
    );
    let out = journeys.out("j");
    let secret = format!("t={SECRET}");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert!(!printed.contains(SECRET), "{printed}");
    assert_eq!(
        summary["steps"][0]["failed"],
        json!(["1: ? 0", "json: /t = \"{t}\""])
    );
    let command = &steps_file(&out)["steps"][0]["commands"][0];
    assert_eq!(command["command"], "echo {t} >&2; false");
    assert_eq!(command["stderr"], "{t}\n");
    assert!(!out_files(&out).contains(SECRET));
}

#[test]
fn a_secret_with_no_value_a_bad_name_or_no_equals_sign_is_refused_without_its_value_and_a_good_one_runs()
 {
    const BAD: &str = "--secret with a bad name is";
    let journeys = Journeys::new();
    let path = journeys.journey("j", "reads", &echoes_the_token());
    let out = journeys.out("j");
    for (given, name, shown) in [
        ("t=".to_owned(), json!("t"), "--secret t is"),
        (format!("Token={SECRET}"), Value::Null, BAD),
        (format!("1t={SECRET}"), Value::Null, BAD),
        (format!("_t={SECRET}"), Value::Null, BAD),
        (format!("{SECRET}=="), Value::Null, BAD),
        (
            format!("={SECRET}"),
            Value::Null,
            "--secret with no name is",
        ),
        (SECRET.to_owned(), Value::Null, "--secret with no = is"),
    ] {
        let (refusal, printed) = journeys.printed_refusal(&path, &out, &["--secret", &given]);
        assert_eq!(refusal["code"], "journeys::run::bad_secret", "{refusal}");
        assert_eq!(refusal["fields"]["name"], name, "{refusal}");
        assert!(printed.contains(shown), "{printed}");
        assert!(!printed.contains(SECRET), "{printed}");
    }
    let secret = format!("t={SECRET}");
    let (summary, _) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
}

#[test]
fn a_run_given_a_secret_lists_its_pictures_and_page_copies_to_review_and_a_var_run_does_not() {
    let journeys = Journeys::new();
    let steps = "### 1. Open\n\nOpen it.\n\n- see: button \"Go\"\n- shot: home\n";
    let path = journeys.journey("j", "reads", steps);
    let out = journeys.out("j");
    save(&out, "open.yml", b"- button \"Go\" [ref=e1]\n");
    save(&out, "home.png", b"png");
    let secret = format!("t={SECRET}");
    let (summary, _) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(
        summary["review"],
        json!({
            "note": "This run was given --secret. Pictures and page copies are saved as the page looked; look at each file below before you record or pin this run.",
            "files": [format!("{out}/home.png"), format!("{out}/open.yml")],
        })
    );
    let (summary, _) = journeys.printed_run(&path, &out, &["--var", &secret]);
    assert_eq!(summary.get("review"), None, "{summary}");
}

#[test]
fn a_secret_printed_as_a_json_number_is_in_no_out_file_record_line_or_printed_line() {
    let journeys = Journeys::new();
    let steps = console(
        "1. Read the code",
        "$ echo '{\"code\": {n}}'",
        "- json: /code = {n}\n- keep: kept = /code\n",
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", "n=918273645"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert!(!printed.contains("918273645"), "{printed}");
    assert!(!out_files(&out).contains("918273645"));
    assert!(!journeys.recorded(&out).contains("918273645"));
    let checks = &steps_file(&out)["steps"][0]["checks"];
    assert_eq!(checks[1]["got"], json!(["{n}"]), "{checks}");
    assert_eq!(checks[2]["got"], json!(["{n}"]), "{checks}");
}

#[test]
fn a_secret_inside_a_verdict_an_id_or_a_field_name_leaves_the_run_as_it_was() {
    let journeys = Journeys::new();
    let steps = format!(
        "{}{}",
        console("1. Fail", "$ false\n? 0", ""),
        console("2. Pass", "$ true", "")
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let flags = [
        "--secret", "x=ail", "--secret", "y=erdi", "--secret", "z=ass",
    ];
    let (summary, _) = journeys.printed_run(&path, &out, &flags);
    assert_eq!(summary["verdict"], "fail", "{summary}");
    assert_eq!(summary["steps"][0]["id"], "fail", "{summary}");
    assert_eq!(summary["steps"][0]["verdict"], "fail", "{summary}");
    assert_eq!(summary["steps"][1]["verdict"], "pass", "{summary}");
    assert_eq!(
        verdicts(&out),
        [
            ("fail".into(), "fail".into()),
            ("pass".into(), "pass".into())
        ]
    );
    assert_eq!(steps_file(&out)["verdict"], "fail");
}

#[test]
fn a_pinned_run_given_a_secret_lists_its_picture_once_and_the_difference_picture() {
    let journeys = Journeys::pinning();
    let path = pins::web(&journeys);
    pins::web_pin(&journeys, &path);
    let secret = format!("t={SECRET}");
    let flags = ["--pin", "/journeys/app/pins/w/p1.md", "--secret", &secret];
    let (out, summary) = pins::web_run(
        &journeys,
        &path,
        "different",
        b"- banner:\n  - button \"Sign in\" [ref=e1]\n  - link \"Help\" [ref=e2]\n",
        b"image-two",
        Some(0.2),
        &flags,
    );
    assert_eq!(summary["steps"][0]["looks"], "different", "{summary}");
    assert_eq!(
        summary["review"]["files"],
        json!([
            format!("{out}/start.png"),
            format!("{out}/start.diff.png"),
            format!("{out}/open-the-app.yml"),
        ])
    );
}

#[test]
fn a_shot_named_by_a_secret_gets_no_review_path_that_names_no_file() {
    let journeys = Journeys::new();
    let steps = "### 1. Open\n\nOpen it.\n\n- see: button \"Go\"\n- shot: {t}\n";
    let path = journeys.journey("j", "reads", steps);
    let out = journeys.out("j");
    save(&out, "open.yml", b"- button \"Go\" [ref=e1]\n");
    save(&out, "shotq7z.png", b"png");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", "t=shotq7z"]);
    assert!(!printed.contains("shotq7z"), "{printed}");
    assert_eq!(
        summary["review"]["files"],
        json!([format!("{out}/open.yml")])
    );
}

/// A journey whose one step prints an object keyed by `{t}` and one
/// holding `{t}` as a key two levels down, read by a json: line each.
const KEYED: &str = "$ echo '{\"sessions\": {\"{t}\": \"live\"}, \"deep\": {\"a\": {\"{t}\": 1}}}'";

#[test]
fn a_secret_printed_as_an_object_key_at_any_depth_is_in_no_out_file_record_line_or_printed_line() {
    let journeys = Journeys::new();
    let lines = "- json: /sessions is object\n- json: /deep is object\n";
    let path = journeys.journey("j", "reads", &console("1. Read", KEYED, lines));
    let out = journeys.out("j");
    let secret = format!("t={SECRET}");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert!(!printed.contains(SECRET), "{printed}");
    assert!(!out_files(&out).contains(SECRET));
    assert!(!journeys.recorded(&out).contains(SECRET));
    let checks = &steps_file(&out)["steps"][0]["checks"];
    assert_eq!(checks[1]["got"], json!([{"{t}": "live"}]), "{checks}");
    assert_eq!(checks[2]["got"], json!([{"a": {"{t}": 1}}]), "{checks}");
}

/// The field names of `check`, sorted.
fn names(check: &Value) -> Vec<String> {
    let mut names: Vec<String> = check.as_object().unwrap().keys().cloned().collect();
    names.sort();
    names
}

#[test]
fn a_secret_equal_to_a_field_name_leaves_every_field_name_whole() {
    let journeys = Journeys::new();
    let steps = console(
        "1. Open",
        "$ echo '{\"a\": 1}'",
        "- json: /a = 1\n- shot: open\n",
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    save(&out, "open.png", b"png");
    let flags = [
        "--secret", "g=got", "--secret", "f=file", "--secret", "l=line",
    ];
    let (summary, _) = journeys.printed_run(&path, &out, &flags);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(summary["file"], format!("{out}/steps.json"), "{summary}");
    let checks = &steps_file(&out)["steps"][0]["checks"];
    assert_eq!(names(&checks[1]), ["got", "line", "ok"], "{checks}");
    assert_eq!(names(&checks[2]), ["file", "line", "ok"], "{checks}");
}

#[test]
fn a_secret_as_an_object_key_and_one_equal_to_a_field_name_in_one_run_save_neither_change() {
    let journeys = Journeys::new();
    let lines = "- json: /sessions is object\n- json: /deep is object\n";
    let path = journeys.journey("j", "reads", &console("1. Read", KEYED, lines));
    let out = journeys.out("j");
    let secret = format!("t={SECRET}");
    let flags = [
        "--secret", &secret, "--secret", "g=got", "--secret", "l=line",
    ];
    let (summary, printed) = journeys.printed_run(&path, &out, &flags);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert!(!printed.contains(SECRET), "{printed}");
    assert!(!out_files(&out).contains(SECRET));
    assert!(!journeys.recorded(&out).contains(SECRET));
    let checks = &steps_file(&out)["steps"][0]["checks"];
    assert_eq!(names(&checks[1]), ["got", "line", "ok"], "{checks}");
    assert_eq!(checks[1]["got"], json!([{"{t}": "live"}]), "{checks}");
    assert_eq!(checks[2]["got"], json!([{"a": {"{t}": 1}}]), "{checks}");
}
