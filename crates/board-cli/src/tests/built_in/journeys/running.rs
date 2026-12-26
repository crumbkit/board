//! `journeys.run`, `journeys.judge` and `journeys.record`: what a run
//! decides, when it stops, how parts merge, and the batch lines a record
//! gives.

use super::*;

#[test]
fn a_passing_cli_journey_keeps_a_value_for_the_next_step() {
    let journeys = Journeys::new();
    let steps = format!(
        "{}{}",
        console(
            "1. Print JSON",
            "$ printf '{\"name\":\"%s\"}' {who}\n? 0",
            "- json: /name = \"{who}\"\n- keep: name = /name\n"
        ),
        console(
            "2. Use the kept value",
            "$ echo hello {name}\n? 0\nhello [..]",
            ""
        ),
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &["--var", "who=ana"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(summary["file"], format!("{out}/steps.json"));
    let written = steps_file(&out);
    assert_eq!(written["vars"]["name"], "ana");
    assert_eq!(written["steps"][1]["commands"][0]["stdout"], "hello ana\n");
}

#[test]
fn commands_in_one_step_share_a_shell_and_a_pipeline_fails_when_any_part_fails() {
    let journeys = Journeys::new();
    let shared = journeys.journey(
        "shared",
        "reads",
        &console("1. Two", "$ X=7\n$ echo $X\n? 0\n7", ""),
    );
    assert_eq!(
        journeys.run(&shared, &journeys.out("shared"), &[])["verdict"],
        "pass"
    );
    let piped = journeys.journey(
        "piped",
        "reads",
        &console("1. Pipe", "$ false | cat\n? 0", ""),
    );
    let summary = journeys.run(&piped, &journeys.out("piped"), &[]);
    assert_eq!(summary["steps"][0]["verdict"], "fail");
    assert_eq!(summary["steps"][0]["failed"], json!(["1: ? 0"]));
}

#[test]
fn each_json_line_checks_the_command_it_follows() {
    let journeys = Journeys::new();
    let two = format!(
        "### 1. Two\n\n{FENCE}console\n$ printf '{{\"a\":1}}'\n{FENCE}\n\n- json: /a = 1\n\n{FENCE}console\n$ printf '{{\"b\":2}}'\n{FENCE}\n\n- json: /b = 2\n"
    );
    let path = journeys.journey("j", "reads", &two);
    let summary = journeys.run(&path, &journeys.out("j"), &[]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
}

#[test]
fn a_keep_line_fills_the_next_command_of_its_own_step() {
    let journeys = Journeys::new();
    let kept = format!(
        "### 1. Keep\n\n{FENCE}console\n$ printf '{{\"n\":\"ana\"}}'\n{FENCE}\n\n- keep: name = /n\n\n{FENCE}console\n$ echo hi {{name}}\nhi ana\n{FENCE}\n"
    );
    let path = journeys.journey("j", "reads", &kept);
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    let written = steps_file(&out);
    assert_eq!(written["steps"][0]["commands"][1]["command"], "echo hi ana");
    assert_eq!(written["vars"]["name"], "ana");
}

#[test]
fn a_failed_keep_line_fails_its_step_and_the_command_that_needs_its_value_does_not_run() {
    let journeys = Journeys::new();
    let kept = format!(
        "### 1. Keep\n\n{FENCE}console\n$ printf '{{\"n\":\"ana\"}}'\n{FENCE}\n\n- keep: name = /missing\n\n{FENCE}console\n$ echo hi {{name}}\n{FENCE}\n\n- keep: dir = stdout\n\n### 2. Use\n\n{FENCE}console\n$ echo {{dir}}\n{FENCE}\n"
    );
    let path = journeys.journey("j", "reads", &kept);
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(summary["steps"][0]["verdict"], "fail", "{summary}");
    assert_eq!(
        summary["steps"][0]["failed"],
        json!([
            "2: unbound {name}",
            "keep: name = /missing",
            "keep: dir = stdout"
        ])
    );
    assert_eq!(summary["steps"][1]["verdict"], "blocked", "{summary}");
    assert_eq!(
        steps_file(&out)["steps"][0]["commands"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_shot_name_a_keep_line_rebinds_to_a_path_fails_its_check() {
    let journeys = Journeys::new();
    let shot = format!(
        "### 1. Shot\n\n{FENCE}console\n$ printf '../x'\n{FENCE}\n\n- shot: {{name}}\n- keep: name = stdout\n"
    );
    let path = journeys.journey("j", "reads", &shot);
    let summary = journeys.run(&path, &journeys.out("j"), &["--var", "name=ok"]);
    assert_eq!(summary["steps"][0]["verdict"], "fail", "{summary}");
    assert_eq!(summary["steps"][0]["failed"], json!(["shot: ../x"]));
}

fn fail_then_pass() -> String {
    format!(
        "{}{}",
        console("1. Fail", "$ false\n? 0", ""),
        console("2. Pass", "$ true", "")
    )
}

#[test]
fn a_reads_journey_goes_on_after_a_failed_step_and_stop_overrides_it() {
    let journeys = Journeys::new();
    let path = journeys.journey("j", "reads", &fail_then_pass());
    let out = journeys.out("j");
    journeys.run(&path, &out, &[]);
    assert_eq!(
        verdicts(&out),
        [
            ("fail".into(), "fail".into()),
            ("pass".into(), "pass".into())
        ]
    );
    let stopped = journeys.out("stopped");
    journeys.run(&path, &stopped, &["--stop"]);
    assert_eq!(verdicts(&stopped)[1].1, "skipped");
}

#[test]
fn a_writes_journey_stops_after_a_failed_step_and_still_runs_after_and_continue_overrides_it() {
    let journeys = Journeys::new();
    let after = format!("{FENCE}console\n$ echo cleaned\n{FENCE}\n");
    let path = journeys.journey_with("j", "writes", &fail_then_pass(), "", &after);
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(
        verdicts(&out),
        [
            ("fail".into(), "fail".into()),
            ("pass".into(), "skipped".into()),
            ("after".into(), "pass".into())
        ]
    );
    assert_eq!(summary["verdict"], "fail");
    let continued = journeys.out("continued");
    journeys.run(&path, &continued, &["--continue"]);
    assert_eq!(verdicts(&continued)[1].1, "pass");
    let both = journeys.board.refusal(
        "journeys.run",
        &["--path", &path, "--out", &continued, "--stop", "--continue"],
    );
    assert_eq!(both["code"], "journeys::run::both");
}

#[test]
fn expect_lines_wait_for_judge_which_records_the_verdict_why_and_cause() {
    let journeys = Journeys::new();
    let path = journeys.journey(
        "j",
        "reads",
        &console("1. Look", "$ echo hi", "- expect: It says hi.\n"),
    );
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(summary["verdict"], "unjudged");
    assert_eq!(summary["steps"][0]["judge"], json!(["expect: It says hi."]));
    let judged = journeys.board.call(
        "journeys.judge",
        &[
            "--out",
            &out,
            "--step",
            "look",
            "--verdict",
            "pass",
            "--why",
            "1.stdout is hi",
        ],
    );
    assert_eq!(judged["verdict"], "pass");
    assert_eq!(
        steps_file(&out)["steps"][0]["checks"][1]["why"],
        "1.stdout is hi"
    );
    let judged = journeys.board.call(
        "journeys.judge",
        &[
            "--out",
            &out,
            "--step",
            "look",
            "--verdict",
            "fail",
            "--why",
            "it says hi",
            "--cause",
            "product",
        ],
    );
    assert_eq!(
        (
            judged["steps"][0]["verdict"].clone(),
            judged["steps"][0]["cause"].clone()
        ),
        (json!("fail"), json!("product"))
    );
    let refusal = journeys.board.refusal(
        "journeys.judge",
        &["--out", &out, "--step", "nope", "--verdict", "pass"],
    );
    assert_eq!(refusal["code"], "journeys::judge::no_step");
    let empty = journeys.board.refusal(
        "journeys.judge",
        &["--out", &journeys.out("none"), "--step", "look"],
    );
    assert_eq!(empty["code"], "journeys::out::not_run");
}

#[test]
fn web_steps_check_the_snapshot_and_shot_the_agent_saved_and_parts_merge() {
    let journeys = Journeys::new();
    let before = format!("{FENCE}console\n$ echo setup\n{FENCE}\n");
    let steps = "### 1. Open the app\n\nOpen it.\n\n- see: button \"Sign in\"\n- shot: start\n";
    let path = journeys.journey_with("j", "reads", steps, &before, "");
    let out = journeys.out("j");
    journeys.run(&path, &out, &["--parts", "before"]);
    assert_eq!(verdicts(&out), [("before".into(), "pass".into())]);
    let blocked = journeys.run(&path, &out, &["--parts", "steps"]);
    assert_eq!(blocked["steps"][1]["verdict"], "blocked");
    assert!(
        blocked["steps"][1]["reason"]
            .as_str()
            .unwrap()
            .contains("open-the-app.yml")
    );
    save(&out, "open-the-app.yml", b"- button \"Sign in\" [ref=e1]\n");
    save(&out, "start.png", b"png");
    let summary = journeys.run(&path, &out, &["--parts", "steps", "--parts", "after"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(verdicts(&out).len(), 2);
}

#[test]
fn a_failed_before_skips_the_steps() {
    let journeys = Journeys::new();
    let before = format!("{FENCE}console\n$ false\n{FENCE}\n");
    let path = journeys.journey_with("j", "reads", &console("1. A", "$ true", ""), &before, "");
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(
        verdicts(&out),
        [
            ("before".into(), "fail".into()),
            ("a".into(), "skipped".into())
        ]
    );
    assert_eq!(summary["verdict"], "fail");
}

#[test]
fn record_gives_the_evidence_and_the_run_as_batch_lines_and_board_takes_them() {
    let journeys = Journeys::new();
    let passing = journeys.journey("pass-one", "reads", &console("1. S", "$ echo ok", ""));
    let failing = journeys.journey(
        "fail-one",
        "reads",
        &console("1. S", "$ false", "- shot: s\n"),
    );
    let blocked = journeys.journey(
        "blocked-one",
        "reads",
        "### 1. S\n\nLook.\n\n- see: button \"Go\"\n",
    );
    let outs: Vec<String> = ["pass-one", "fail-one", "blocked-one"]
        .iter()
        .map(|n| journeys.out(n))
        .collect();
    save(&outs[1], "s.png", b"png");
    for (path, out) in [&passing, &failing, &blocked].iter().zip(&outs) {
        journeys.run(path, out, &[]);
    }
    journeys.board.call(
        "journeys.judge",
        &["--out", &outs[1], "--step", "s", "--cause", "product"],
    );
    let recorded = journeys.board.call(
        "journeys.record",
        &[
            "--outs",
            &outs[0],
            "--outs",
            &outs[1],
            "--outs",
            &outs[2],
            "--suite",
            "/suites/journeys-app",
            "--run",
            "20261221T1000Z-abcd",
            "--session",
            "local_1",
            "--version",
            "tool=0.15.0",
            "--setup",
            "ws",
        ],
    );
    let lines = recorded["lines"].as_array().unwrap();
    let paths: Vec<&str> = lines
        .iter()
        .map(|line| line["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            "/suites/journeys-app/evidence/20261221T1000Z-abcd/pass-one/s/1.stdout",
            "/suites/journeys-app/evidence/20261221T1000Z-abcd/pass-one/steps",
            "/suites/journeys-app/evidence/20261221T1000Z-abcd/fail-one/steps",
            "/suites/journeys-app/evidence/20261221T1000Z-abcd/blocked-one/steps",
            "/suites/journeys-app/runs/20261221T1000Z-abcd",
        ]
    );
    assert_eq!(
        recorded["shots"],
        json!([{"file": format!("{}/s.png", outs[1]), "path": "/suites/journeys-app/evidence/20261221T1000Z-abcd/fail-one/s.png"}])
    );
    assert_eq!(lines[0]["text"], "ok\n");
    let evidence = &lines[1]["record"];
    assert_eq!(evidence["$type"], "journeys/evidence/v1");
    assert_eq!(
        evidence["steps"][0]["commands"][0]["stdout"],
        "/suites/journeys-app/evidence/20261221T1000Z-abcd/pass-one/s/1.stdout"
    );
    assert_eq!(evidence["steps"][0]["commands"][0]["stderr"], Value::Null);
    assert_eq!(evidence["journey_blob"].as_str().unwrap().len(), 40);
    let run = &lines[4]["record"];
    assert_eq!(run["versions"], json!({"tool": "0.15.0"}));
    assert_eq!(run["by"], json!({"session": "local_1"}));
    let results: Vec<(&str, &str)> = (run["results"].as_array().unwrap().iter())
        .map(|r| (r["case"].as_str().unwrap(), r["outcome"].as_str().unwrap()))
        .collect();
    assert_eq!(
        results,
        [
            ("pass-one", "pass"),
            ("fail-one", "fail"),
            ("blocked-one", "skipped")
        ]
    );
    notes_name_the_cause_or_the_block(run);
    puts_cleanly(&journeys, lines);
}

#[test]
fn record_refuses_a_journey_with_an_unjudged_expect_line_and_takes_it_once_judged() {
    let journeys = Journeys::new();
    let path = journeys.journey(
        "j",
        "reads",
        &console("1. Look", "$ echo hi", "- expect: It says hi.\n"),
    );
    let out = journeys.out("j");
    journeys.run(&path, &out, &[]);
    let refusal = journeys.board.refusal(
        "journeys.record",
        &["--outs", &out, "--suite", "/suites/journeys-app"],
    );
    assert_eq!(refusal["code"], "journeys::record::unjudged", "{refusal}");
    journeys.board.call(
        "journeys.judge",
        &[
            "--out",
            &out,
            "--step",
            "look",
            "--verdict",
            "pass",
            "--why",
            "hi",
        ],
    );
    let recorded = journeys.board.call(
        "journeys.record",
        &["--outs", &out, "--suite", "/suites/journeys-app"],
    );
    assert!(
        recorded["run"]
            .as_str()
            .unwrap()
            .starts_with("/suites/journeys-app/runs/")
    );
}

#[test]
fn run_refuses_a_journey_reached_through_a_mount_and_runs_the_same_one_in_its_own_board() {
    let journeys = Journeys::new();
    let text = journey_text("reads", "app list", &console("1. A", "$ true", ""), "", "");
    let (repository, commit) = repository(&["journeys"], &[("journeys/app/j.md", text)]);
    mount(&journeys.board, "repos/other.json", &repository, commit);
    let refusal = journeys.board.refusal(
        "journeys.run",
        &[
            "--path",
            "/repos/other/journeys/app/j.md",
            "--out",
            &journeys.out("m"),
        ],
    );
    assert_eq!(refusal["code"], "journeys::run::mounted", "{refusal}");
    let own = journeys.journey("j", "reads", &console("1. A", "$ true", ""));
    assert_eq!(
        journeys.run(&own, &journeys.out("own"), &[])["verdict"],
        "pass"
    );
}

/// Writes the app's suite, then `lines` with `board put --batch`, and
/// shows that every entry they wrote is whole.
fn puts_cleanly(journeys: &Journeys, lines: &[Value]) {
    journeys.board.write("suites/journeys-app.json", &json!({"$type": "runs/suite/v1", "kind": "test", "method": "Run each journey with the journeys skill."}).to_string());
    let batch: String = lines.iter().map(|line| line.to_string() + "\n").collect();
    let put = journeys.board.run_with(&["put", "--batch"], &batch);
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    assert!(
        !text(&put.stderr).contains("warning"),
        "{}",
        text(&put.stderr)
    );
    assert_eq!(
        journeys.board.checked("/suites/"),
        codes(&[
            ("/suites/journeys-app", None),
            (
                "/suites/journeys-app/evidence/20261221T1000Z-abcd/blocked-one/steps",
                None
            ),
            (
                "/suites/journeys-app/evidence/20261221T1000Z-abcd/pass-one/s/1.stdout",
                None
            ),
            (
                "/suites/journeys-app/evidence/20261221T1000Z-abcd/fail-one/steps",
                None
            ),
            (
                "/suites/journeys-app/evidence/20261221T1000Z-abcd/pass-one/steps",
                None
            ),
            ("/suites/journeys-app/runs/20261221T1000Z-abcd", None),
        ])
    );
}

/// The note of the failed journey names its cause, and the note of the
/// blocked one says so.
fn notes_name_the_cause_or_the_block(run: &Value) {
    assert!(
        run["results"][1]["note"]
            .as_str()
            .unwrap()
            .starts_with("product defect at step s"),
        "{run}"
    );
    assert!(
        run["results"][2]["note"]
            .as_str()
            .unwrap()
            .starts_with("blocked:"),
        "{run}"
    );
}

#[test]
fn run_refuses_a_journey_that_uses_a_steps_record_reached_through_a_mount_and_runs_one_that_uses_its_own()
 {
    let journeys = Journeys::new();
    let steps = format!(
        "---\n$type: journeys/steps/v1\ntitle: Shared\nsurface: cli\n---\n\n## Steps\n\n{}",
        console("1. Say", "$ echo hi", "")
    );
    let (repository, commit) = repository(&["journeys"], &[("journeys/app/steps/say.md", steps)]);
    mount(&journeys.board, "repos/other.json", &repository, commit);
    let path = journeys.journey(
        "j",
        "reads",
        "use: /repos/other/journeys/app/steps/say.md\n",
    );
    let refusal = journeys.board.refusal(
        "journeys.run",
        &["--path", &path, "--out", &journeys.out("j")],
    );
    assert_eq!(refusal["code"], "journeys::run::mounted", "{refusal}");
    journeys.steps("say", &json!({}), &console("1. Say", "$ echo hi", ""));
    let own = journeys.journey("k", "reads", "use: /journeys/app/steps/say.md\n");
    assert_eq!(
        journeys.run(&own, &journeys.out("k"), &[])["verdict"],
        "pass"
    );
}

#[test]
fn judge_refuses_a_verdict_for_a_step_with_no_expect_line_and_takes_one_that_has_one() {
    let journeys = Journeys::new();
    let steps = format!(
        "{}{}",
        console("1. Need", "$ echo {task}", ""),
        console("2. Look", "$ echo hi", "- expect: It says hi.\n")
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    journeys.run(&path, &out, &[]);
    let refusal = journeys.board.refusal(
        "journeys.judge",
        &["--out", &out, "--step", "need", "--verdict", "pass"],
    );
    assert_eq!(refusal["code"], "journeys::judge::no_expect", "{refusal}");
    assert_eq!(verdicts(&out)[0].1, "blocked");
    let judged = journeys.board.call(
        "journeys.judge",
        &[
            "--out",
            &out,
            "--step",
            "look",
            "--verdict",
            "pass",
            "--why",
            "hi",
        ],
    );
    assert_eq!(judged["steps"][1]["verdict"], "pass");
}

#[test]
fn run_refuses_a_folder_another_journey_ran_into_and_merges_into_its_own() {
    let journeys = Journeys::new();
    let first = journeys.journey("a", "reads", &console("1. A", "$ true", ""));
    let second = journeys.journey("b", "reads", &console("1. B", "$ true", ""));
    let out = journeys.out("shared");
    journeys.run(&first, &out, &[]);
    let refusal = journeys
        .board
        .refusal("journeys.run", &["--path", &second, "--out", &out]);
    assert_eq!(refusal["code"], "journeys::out::other_journey", "{refusal}");
    assert_eq!(journeys.run(&first, &out, &[])["verdict"], "pass");
}

#[test]
fn output_over_64_kib_is_cut_and_marked_truncated_and_shorter_output_is_not() {
    let journeys = Journeys::new();
    let steps = console(
        "1. Much",
        "$ head -c 70000 /dev/zero | tr '\\0' a\n$ echo little",
        "",
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    journeys.run(&path, &out, &[]);
    let commands = &steps_file(&out)["steps"][0]["commands"];
    assert_eq!(commands[0]["truncated"], true);
    assert_eq!(commands[0]["stdout"].as_str().unwrap().len(), 65_536);
    assert_eq!(commands[1]["truncated"], false);
}

#[test]
fn a_step_is_blocked_when_bash_cannot_start_and_runs_when_it_can() {
    let mut journeys = Journeys::new();
    let path = journeys.journey("j", "reads", &console("1. A", "$ true", ""));
    journeys.board.path = journeys
        .runs
        .path()
        .join("no-programs")
        .display()
        .to_string();
    let summary = journeys.run(&path, &journeys.out("j"), &[]);
    assert_eq!(summary["steps"][0]["verdict"], "blocked", "{summary}");
    assert!(
        summary["steps"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("cannot start"),
        "{summary}"
    );
    journeys.board.path = "/usr/bin:/bin".to_owned();
    assert_eq!(
        journeys.run(&path, &journeys.out("k"), &[])["verdict"],
        "pass"
    );
}

#[test]
fn a_filled_shot_name_that_is_not_a_plain_word_blocks_its_step_before_its_commands() {
    let journeys = Journeys::new();
    let steps = console("1. Shoot", "$ echo ran", "- shot: {s}\n");
    let path = journeys.journey("j", "reads", &steps);
    let summary = journeys.run(&path, &journeys.out("j"), &["--var", "s=../x"]);
    let step = &summary["steps"][0];
    assert_eq!(step["verdict"], "blocked", "{summary}");
    assert!(
        step["reason"].as_str().unwrap().contains("../x"),
        "{summary}"
    );
    assert_eq!(
        steps_file(&journeys.out("j"))["steps"][0].get("commands"),
        None,
        "the commands did not run"
    );
    let plain = journeys.run(&path, &journeys.out("k"), &["--var", "s=x"]);
    assert_eq!(plain["steps"][0]["verdict"], "blocked", "{plain}");
    assert!(
        plain["steps"][0]["reason"]
            .as_str()
            .unwrap()
            .ends_with("/x.png"),
        "{plain}"
    );
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes a folder that holds only bash, to put on PATH"
)]
fn a_shell_that_stops_before_the_first_command_blocks_and_a_first_command_that_exits_fails() {
    let mut journeys = Journeys::new();
    let path = journeys.journey("j", "reads", &console("1. A", "$ true", ""));
    let only_bash = journeys.runs.path().join("only-bash");
    std::fs::create_dir_all(&only_bash).unwrap();
    std::os::unix::fs::symlink("/bin/bash", only_bash.join("bash")).unwrap();
    journeys.board.path = only_bash.display().to_string();
    let summary = journeys.run(&path, &journeys.out("j"), &[]);
    let step = &summary["steps"][0];
    assert_eq!(step["verdict"], "blocked", "{summary}");
    let reason = step["reason"].as_str().unwrap();
    assert!(reason.contains("before its first command"), "{reason}");
    assert!(reason.contains("exit 97"), "{reason}");
    journeys.board.path = "/usr/bin:/bin".to_owned();
    assert_eq!(
        journeys.run(&path, &journeys.out("k"), &[])["verdict"],
        "pass"
    );
    let exits = journeys.journey("e", "reads", &console("1. Exit", "$ exit 3\n? 3", ""));
    let summary = journeys.run(&exits, &journeys.out("e"), &[]);
    assert_eq!(summary["steps"][0]["verdict"], "fail", "{summary}");
}
