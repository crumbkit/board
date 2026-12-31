//! How a journey's lines are read and decided: step ids, console blocks,
//! continuations, lint, trycmd output patterns, json pointers, `{name}`
//! values and see lines.

use super::*;

/// The ids `journeys.check` gives the steps of `path`.
fn ids(journeys: &Journeys, path: &str) -> Vec<String> {
    let checked = journeys.board.call("journeys.check", &["--path", path]);
    (checked["steps"].as_array().unwrap().iter())
        .map(|step| step["id"].as_str().unwrap().to_owned())
        .collect()
}

/// The verdict of the one step of a reads journey `steps`, run fresh.
fn verdict_of(journeys: &Journeys, name: &str, steps: &str) -> String {
    let path = journeys.journey(name, "reads", steps);
    let out = journeys.out(name);
    journeys.run(&path, &out, &[]);
    verdicts(&out)[0].1.clone()
}

#[test]
fn steps_take_their_id_from_the_heading_without_its_number() {
    let journeys = Journeys::new();
    let path = journeys.journey(
        "j",
        "reads",
        "### 1. Show one workspace\n\nprose\n\n### 2. Ask again!\n",
    );
    assert_eq!(ids(&journeys, &path), ["show-one-workspace", "ask-again"]);
    let checked = journeys.board.call("journeys.check", &["--path", &path]);
    assert_eq!(checked["steps"][0]["title"], "Show one workspace");
    assert_eq!(checked["problems"], json!([]));
}

#[test]
fn a_console_block_holds_commands_with_continuations_statuses_and_output() {
    let journeys = Journeys::new();
    let block = "$ echo a \\\n> b\n? 0\na b\n$ false\n? failed\n$ true";
    assert_eq!(
        verdict_of(&journeys, "j", &console("1. Run", block, "")),
        "pass"
    );
    let out = journeys.out("j");
    let step = &steps_file(&out)["steps"][0];
    assert_eq!(step["commands"][0]["command"], "echo a \\\nb");
    assert_eq!(step["commands"][1]["status"], 1);
    assert_eq!(
        step["commands"][2]["status"], 0,
        "a command with no ? line expects success"
    );
}

#[test]
fn bullet_lines_join_their_indented_continuation() {
    let journeys = Journeys::new();
    let steps = "### 1. Run\n\n- json: /a = 1\n- expect: The output names\n  every unit.\n- see: button \"Go\"\n- shot: after\n- keep: id = /id\n- other: ignored\n";
    let path = journeys.journey("j", "reads", steps);
    let checked = journeys.board.call("journeys.check", &["--path", &path]);
    assert_eq!(
        checked["steps"][0]["lines"],
        json!(["expect", "json", "keep", "see", "shot"])
    );
    let out = journeys.out("j");
    journeys.run(&path, &out, &[]);
    let written = steps_file(&out);
    let lines: Vec<&str> = (written["steps"][0]["checks"].as_array().unwrap().iter())
        .map(|check| check["line"].as_str().unwrap())
        .collect();
    assert!(
        lines.contains(&"expect: The output names every unit."),
        "{lines:?}"
    );
}

#[test]
fn an_indented_console_block_in_before_runs_before_the_steps() {
    let journeys = Journeys::new();
    let before =
        format!("- Deliver it:\n\n  {FENCE}console\n  $ echo hi\n  ? 0\n  hi\n  {FENCE}\n");
    let path = journeys.journey_with("j", "writes", "### 1. A\n", &before, "");
    let out = journeys.out("j");
    journeys.run(&path, &out, &[]);
    assert_eq!(verdicts(&out)[0], ("before".to_owned(), "pass".to_owned()));
}

#[test]
fn check_names_a_star_pointer_without_some_or_every_and_a_malformed_line_and_run_refuses_them() {
    let journeys = Journeys::new();
    let path = journeys.journey(
        "j",
        "reads",
        "### 1. Run\n\n- json: /data/*/name = \"x\"\n- json: oops\n- keep: x y\n- see: button Go\n",
    );
    let problems = journeys.board.call("journeys.check", &["--path", &path])["problems"].clone();
    assert_eq!(problems.as_array().unwrap().len(), 4, "{problems}");
    assert!(problems[0].as_str().unwrap().contains("some or every"));
    let refusal = journeys.board.refusal(
        "journeys.run",
        &["--path", &path, "--out", &journeys.out("j")],
    );
    assert_eq!(refusal["code"], "journeys::journey::invalid", "{refusal}");
    let sound = journeys.journey(
        "k",
        "reads",
        "### 1. Run\n\n- json: some /data/*/name = \"x\"\n",
    );
    assert_eq!(
        journeys.board.call("journeys.check", &["--path", &sound])["problems"],
        json!([])
    );
}

#[test]
fn check_names_a_shot_name_that_is_not_a_plain_word_and_a_reserved_heading_and_run_refuses_them() {
    let journeys = Journeys::new();
    journeys.steps("reserved", &json!({}), "### 1. After\n");
    let path = journeys.journey(
        "j",
        "reads",
        "### 1. Before\n\n### 2. !!\n\n### 3. Shoot\n\n- shot: a/b\n- shot: ../x\n\nuse: /journeys/app/steps/reserved.md\n",
    );
    let problems = journeys.board.call("journeys.check", &["--path", &path])["problems"].clone();
    let problems: Vec<&str> = (problems.as_array().unwrap().iter())
        .map(|p| p.as_str().unwrap())
        .collect();
    assert_eq!(problems.len(), 5, "{problems:?}");
    for wanted in [
        "### Before",
        "### !!",
        "### After",
        "shot: a/b",
        "shot: ../x",
    ] {
        assert!(
            problems.iter().any(|p| p.contains(wanted)),
            "{wanted} in {problems:?}"
        );
    }
    let refusal = journeys.board.refusal(
        "journeys.run",
        &["--path", &path, "--out", &journeys.out("j")],
    );
    assert_eq!(refusal["code"], "journeys::journey::invalid", "{refusal}");
    let sound = journeys.journey(
        "k",
        "reads",
        "### 1. Setup\n\n- shot: a-b\n- shot: home-{run}\n\n### 2. Before sign-in\n",
    );
    assert_eq!(
        journeys.board.call("journeys.check", &["--path", &sound])["problems"],
        json!([])
    );
    let summary = journeys.run(&sound, &journeys.out("k"), &[]);
    assert_eq!(summary["steps"][0]["verdict"], "blocked", "{summary}");
}

#[test]
fn output_patterns_match_stdout_lines_then_stderr_lines() {
    let journeys = Journeys::new();
    let text = console("1. Both", "$ printf a; printf b >&2\na\nb", "");
    assert_eq!(verdict_of(&journeys, "both", &text), "pass");
    let joined = console("1. Joined", "$ printf a; printf b >&2\nab", "");
    assert_eq!(verdict_of(&journeys, "joined", &joined), "fail");
}

#[test]
fn check_refuses_a_path_that_is_no_journey_and_names_one_that_is() {
    let journeys = Journeys::new();
    let missing = journeys
        .board
        .refusal("journeys.check", &["--path", "/journeys/app/none.md"]);
    assert_eq!(missing["code"], "journeys::journey::not_found", "{missing}");
    let steps = journeys.steps("s", &json!({}), "### 1. A\n");
    let wrong = journeys
        .board
        .refusal("journeys.check", &["--path", &steps]);
    assert_eq!(wrong["code"], "journeys::journey::wrong_type", "{wrong}");
    let path = journeys.journey("j", "reads", "### 1. A\n");
    assert_eq!(
        journeys.board.call("journeys.check", &["--path", &path])["path"],
        path
    );
}

#[test]
fn output_patterns_follow_trycmd() {
    let journeys = Journeys::new();
    let cases = [
        ("exact", "$ printf 'a\\nb\\n'\na\nb", "pass"),
        ("exact-wrong", "$ printf 'a\\nb\\n'\na\nc", "fail"),
        ("part", "$ echo path: /Users/x/ws\npath: [..]/ws", "pass"),
        (
            "part-wrong",
            "$ echo path: /Users/x/other\npath: [..]/ws",
            "fail",
        ),
        (
            "lines",
            "$ printf 'x\\nTypes:\\n  a\\n  task t/*\\nz\\n'\n...\nTypes:\n...\n  task [..]\n...",
            "pass",
        ),
        ("lines-none", "$ true\n...", "pass"),
        ("lines-missing", "$ echo x\n...\nmissing\n...", "fail"),
        ("trailing", "$ echo 'a   '\na", "pass"),
        ("stderr", "$ echo oops >&2\n? 0\noops", "pass"),
    ];
    for (name, block, want) in cases {
        assert_eq!(
            verdict_of(&journeys, name, &console("1. Run", block, "")),
            want,
            "{name}"
        );
    }
}

#[test]
fn json_lines_compare_pointer_values() {
    let journeys = Journeys::new();
    let doc = r#"{"schema":"s/v1","data":[{"name":"a","up":true},{"name":"b","up":false}],"failures":[],"a/b":1}"#;
    let cases = [
        ("/schema = \"s/v1\"", "pass"),
        ("/schema = \"s/v2\"", "fail"),
        ("/failures = []", "pass"),
        ("/data/0/name != \"b\"", "pass"),
        ("some /data/*/name = \"b\"", "pass"),
        ("every /data/*/up = true", "fail"),
        ("every /data/*/name in [\"a\", \"b\"]", "pass"),
        ("every /missing/*/x = 1", "fail"),
        ("/data is array", "pass"),
        ("/data/0/name is string", "pass"),
        ("/data/0/up is number", "fail"),
        ("/nope = \"x\"", "fail"),
        ("/a~1b = 1", "pass"),
    ];
    for (n, (line, want)) in cases.iter().enumerate() {
        let steps = console(
            "1. Read",
            &format!("$ printf '%s' '{doc}'"),
            &format!("- json: {line}\n"),
        );
        assert_eq!(
            verdict_of(&journeys, &format!("j{n}"), &steps),
            *want,
            "{line}"
        );
    }
    let text = console("1. Read", "$ echo not json", "- json: /a = 1\n");
    assert_eq!(verdict_of(&journeys, "text", &text), "fail");
}

#[test]
fn bound_names_are_filled_and_an_unbound_one_blocks_its_step() {
    let journeys = Journeys::new();
    let steps = console(
        "1. Echo",
        "$ echo {workspace} '{\"a\":1}' ${UNSET:-dflt}\n{workspace} {\"a\":1} dflt",
        "",
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &["--var", "workspace=w1"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    let path = journeys.journey(
        "k",
        "reads",
        &console("1. Need", "$ echo {task} {url:web}", ""),
    );
    let out = journeys.out("k");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(summary["steps"][0]["verdict"], "blocked");
    assert_eq!(summary["steps"][0]["reason"], "unbound {task}, {url:web}");
}

#[test]
fn see_lines_match_role_and_name_or_any_visible_text_in_the_snapshot() {
    let journeys = Journeys::new();
    let snapshot = "- generic [ref=e1]:\n  - heading \"Development sign-in\" [level=1] [ref=e2]\n  - text: Agent name\n  - textbox \"Agent name\" [ref=e4]\n  - button \"Sign in\" [disabled] [ref=e5]\n  - paragraph [ref=e6]: You took \\\"Hello\\\". It is now in Assigned to you.\n";
    let cases = [
        ("heading \"Development sign-in\"", "pass"),
        ("button \"Sign in\"", "pass"),
        ("button \"Sign out\"", "fail"),
        ("link \"Sign in\"", "fail"),
        ("text \"Agent name\"", "pass"),
        (
            "text \"You took \"Hello\". It is now in Assigned to you.\"",
            "pass",
        ),
        ("text \"No tickets\"", "fail"),
    ];
    for (n, (line, want)) in cases.iter().enumerate() {
        let name = format!("j{n}");
        let path = journeys.journey(
            &name,
            "reads",
            &format!("### 1. Look\n\nLook.\n\n- see: {line}\n"),
        );
        let out = journeys.out(&name);
        save(&out, "look.yml", snapshot.as_bytes());
        journeys.run(&path, &out, &[]);
        assert_eq!(verdicts(&out)[0].1, *want, "{line}");
    }
}

/// The verdict of a one-step journey whose only line is `- see: {line}`,
/// against `snapshot`.
fn see_verdict(journeys: &Journeys, name: &str, snapshot: &str, line: &str) -> String {
    let path = journeys.journey(
        name,
        "reads",
        &format!("### 1. Look\n\nLook.\n\n- see: {line}\n"),
    );
    let out = journeys.out(name);
    save(&out, "look.yml", snapshot.as_bytes());
    journeys.run(&path, &out, &[]);
    verdicts(&out)[0].1.clone()
}

/// Playwright writes an entry in single quotes when its name holds a colon
/// or an apostrophe, and doubles each apostrophe inside.
const QUOTED: &str = "- main [ref=e1]:\n  - 'heading \"Topic: Spring fair\" [level=3]' [ref=e2]\n  - 'heading \"Re: We''ll see you there\" [level=1]' [ref=e3]\n  - 'button \"Note: bring a hat\"': Bring\n  - text: 'It''s on: Saturday'\n  - button \"Save\" [ref=e5]\n";

#[test]
fn see_lines_match_a_name_with_a_colon_in_a_single_quoted_entry() {
    let journeys = Journeys::new();
    let line = "heading \"Topic: Spring fair\"";
    assert_eq!(see_verdict(&journeys, "j", QUOTED, line), "pass");
}

#[test]
fn see_lines_match_a_name_with_an_apostrophe_in_a_single_quoted_entry() {
    let journeys = Journeys::new();
    let line = "heading \"Re: We'll see you there\"";
    assert_eq!(see_verdict(&journeys, "j", QUOTED, line), "pass");
    let text = "text \"It's on: Saturday\"";
    assert_eq!(see_verdict(&journeys, "k", QUOTED, text), "pass");
}

#[test]
fn see_lines_match_a_quoted_role_entry_with_a_value_after_its_colon() {
    let journeys = Journeys::new();
    let line = "button \"Note: bring a hat\"";
    assert_eq!(see_verdict(&journeys, "j", QUOTED, line), "pass");
}

#[test]
fn see_lines_still_match_a_plain_entry_beside_quoted_ones() {
    let journeys = Journeys::new();
    assert_eq!(
        see_verdict(&journeys, "j", QUOTED, "button \"Save\""),
        "pass"
    );
}

#[test]
fn see_lines_fail_for_a_name_that_is_not_in_a_quoted_snapshot() {
    let journeys = Journeys::new();
    let cases = [
        "heading \"Topic: Autumn fair\"",
        "heading \"Re: We''ll see you there\"",
        "link \"Note: bring a hat\"",
        "text \"It''s on\"",
    ];
    for (n, line) in cases.iter().enumerate() {
        let name = format!("j{n}");
        assert_eq!(
            see_verdict(&journeys, &name, QUOTED, line),
            "fail",
            "{line}"
        );
    }
}
