//! `journeys.pin`, `journeys.request-approval`, `journeys.status` and
//! `journeys.tidy`, and what `run` and `affected` do with a pin: a pin
//! keeps what a run showed, only the approver's answer approves it, and an
//! approval goes stale when the journey or a steps record it uses changes.

use super::*;

/// The person whose answers approve pins in these tests.
const APPROVER: &str = "owner";

impl Journeys {
    /// A board that enables journeys, runs and plans, which files the
    /// approval questions.
    pub(super) fn pinning() -> Self {
        Self {
            board: Fixture::enabling(&["journeys", "runs", "plans"]),
            runs: tempfile::tempdir().unwrap(),
        }
    }

    /// `journeys.pin` of the run in `out`, named `id`, with `flags`.
    fn pin(&self, out: &str, id: &str, flags: &[&str]) -> Value {
        let mut arguments = vec!["--out", out, "--id", id];
        arguments.extend_from_slice(flags);
        self.board.call("journeys.pin", &arguments)
    }

    /// Puts each of `shots` as a file, then `lines` as one batch.
    fn put_pin(&self, pinned: &Value) {
        for shot in pinned["shots"].as_array().unwrap() {
            let bytes = std::fs::read_to_string(shot["file"].as_str().unwrap()).unwrap();
            let put =
                (self.board).run_with(&["put", "--file", shot["path"].as_str().unwrap()], &bytes);
            assert_eq!(put.code, 0, "{}", text(&put.stderr));
        }
        let batch: String = (pinned["lines"].as_array().unwrap().iter())
            .map(|line| line.to_string() + "\n")
            .collect();
        let put = self.board.run_with(&["put", "--batch"], &batch);
        assert_eq!(put.code, 0, "{}", text(&put.stderr));
    }

    /// Runs `path` into a new folder `out`, pins the run as `id` and puts
    /// the pin, returning the pin's path.
    fn pinned(&self, path: &str, out: &str, id: &str) -> String {
        let out = self.out(out);
        assert_eq!(self.run(path, &out, &[])["verdict"], "pass");
        let pinned = self.pin(&out, id, &[]);
        self.put_pin(&pinned);
        pinned["pin"].as_str().unwrap().to_owned()
    }

    /// The text the board gives for `path`.
    fn get(&self, path: &str) -> String {
        let got = self.board.run_with(&["get", path], "");
        assert_eq!(got.code, 0, "{}", text(&got.stderr));
        text(&got.stdout)
    }

    /// Puts `text` at `path` through `board put`.
    fn put(&self, path: &str, body: &str) {
        let put = self.board.run_with(&["put", path], body);
        assert_eq!(put.code, 0, "{}", text(&put.stderr));
    }

    /// Files the approval question for `pin`, returning its path.
    fn ask(&self, pin: &str) -> String {
        let asked = self
            .board
            .call("journeys.request-approval", &["--pin", pin]);
        asked["question"].as_str().unwrap().to_owned()
    }

    /// Answers `question` with `option`, written by `who`, such as
    /// `["--person", "owner"]`.
    fn answer(&self, question: &str, option: &str, who: &[&str]) -> Value {
        let mut arguments = vec!["--path", question, "--option", option];
        arguments.extend_from_slice(who);
        self.board.call("plans.answer", &arguments)
    }

    /// Each journey of the app with its review state.
    fn states(&self) -> Vec<(String, String)> {
        let status = self.status();
        (status["journeys"].as_array().unwrap().iter())
            .map(|journey| {
                (
                    journey["path"].as_str().unwrap().to_owned(),
                    journey["state"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    fn status(&self) -> Value {
        (self.board).call("journeys.status", &["--app", "app", "--approver", APPROVER])
    }

    /// The review state of `path`.
    fn state(&self, path: &str) -> String {
        (self.states().into_iter())
            .find(|(journey, _)| journey == path)
            .unwrap()
            .1
    }

    /// Runs `path`, pins the run, asks and approves it as the approver.
    fn approved(&self, path: &str, name: &str, id: &str) -> String {
        let pin = self.pinned(path, name, id);
        let question = self.ask(&pin);
        self.answer(&question, "approve", &["--person", APPROVER]);
        pin
    }
}

/// A CLI journey whose own step prints the run's id and a line, and which
/// uses the steps record `/journeys/app/steps/greet.md`.
fn greeting(journeys: &Journeys) -> String {
    journeys.steps(
        "greet",
        &json!({}),
        &console("1. Shared", "$ echo shared\n? 0\nshared", ""),
    );
    journeys.journey(
        "j",
        "reads",
        &format!(
            "{}use: /journeys/app/steps/greet.md\n",
            console("1. Say", "$ echo hello {run}; echo done", "")
        ),
    )
}

#[test]
fn a_cli_pin_rewrites_the_output_first_then_pins_and_an_approval_goes_stale_when_the_journey_or_a_used_steps_record_changes()
 {
    let journeys = Journeys::pinning();
    let path = greeting(&journeys);
    let first = journeys.out("first");
    journeys.run(&path, &first, &[]);
    let rewritten = journeys.pin(&first, "p1", &[]);
    assert_eq!(rewritten["pin"], Value::Null, "{rewritten}");
    assert_eq!(rewritten["lines"], json!([]));
    let text = rewritten["rewrite"]["text"].as_str().unwrap();
    assert!(
        text.contains("$ echo hello {run}; echo done\nhello [..]\ndone\n"),
        "{text}"
    );
    assert_eq!(rewritten["rewrite"]["path"], path.as_str());
    journeys.board.write("journeys/app/j.md", text);
    let stale = journeys
        .board
        .refusal("journeys.pin", &["--out", &first, "--id", "p1"]);
    assert_eq!(stale["code"], "journeys::pin::stale_run", "{stale}");

    let second = journeys.out("second");
    assert_eq!(journeys.run(&path, &second, &[])["verdict"], "pass");
    let written = steps_file(&second);
    let uses = written["uses"].as_array().unwrap();
    assert_eq!(uses.len(), 1, "{written}");
    assert_eq!(uses[0]["record"], "/journeys/app/steps/greet.md");
    assert_eq!(uses[0]["blob"].as_str().unwrap().len(), 40);
    assert!(written["steps"][0]["ms"].is_u64(), "{written}");
    assert!(
        written["steps"][0]["commands"][0]["ms"].is_u64(),
        "{written}"
    );

    let pinned = journeys.pin(&second, "p1", &[]);
    assert_eq!(pinned["rewrite"], Value::Null, "{pinned}");
    assert_eq!(pinned["pin"], "/journeys/app/pins/j/p1.md");
    journeys.put_pin(&pinned);
    assert_eq!(
        journeys.board.checked("/journeys/app/pins/"),
        codes(&[("/journeys/app/pins/j/p1.md", None)])
    );
    assert_eq!(journeys.state(&path), "unreviewed");
    let question = journeys.ask("/journeys/app/pins/j/p1.md");
    assert_eq!(journeys.state(&path), "awaiting_review");
    journeys.answer(&question, "approve", &["--person", APPROVER]);
    assert_eq!(journeys.state(&path), "approved");

    let approved = journeys.board.read("journeys/app/j.md");
    journeys.board.write(
        "journeys/app/j.md",
        &approved.replace("Story.", "Story, edited."),
    );
    assert_eq!(journeys.state(&path), "approval_stale");
    let status = journeys.status();
    assert_eq!(status["journeys"][0]["changed"], json!([path]), "{status}");
    journeys.board.write("journeys/app/j.md", &approved);
    assert_eq!(journeys.state(&path), "approved");
    journeys.steps(
        "greet",
        &json!({}),
        &console("1. Shared", "$ echo shared\n? 0\nshared\n...", ""),
    );
    assert_eq!(journeys.state(&path), "approval_stale");
    let status = journeys.status();
    assert_eq!(
        status["journeys"][0]["changed"],
        json!(["/journeys/app/steps/greet.md"])
    );
}

#[test]
fn pin_refuses_a_run_that_failed_once_its_output_needs_no_rewrite() {
    let journeys = Journeys::pinning();
    let path = journeys.journey(
        "j",
        "reads",
        &console("1. Fail", "$ echo hi; false\n? 0\nhi", ""),
    );
    let out = journeys.out("j");
    journeys.run(&path, &out, &[]);
    let refusal = journeys
        .board
        .refusal("journeys.pin", &["--out", &out, "--id", "p1"]);
    assert_eq!(refusal["code"], "journeys::pin::not_passing", "{refusal}");
}

/// A web journey of one step that sees a button and takes a shot.
pub(super) fn web(journeys: &Journeys) -> String {
    let steps = "### 1. Open the app\n\nOpen it.\n\n- see: button \"Sign in\"\n- shot: start\n";
    journeys.journey("w", "reads", steps)
}

const SNAPSHOT: &[u8] = b"- banner:\n  - button \"Sign in\" [ref=e1]\n  - link \"Help\" [ref=e2]\n";

/// Runs the web journey into `name` with `snapshot`, a screenshot of
/// `image`, and the difference ratio the agent's browser tool measured,
/// when given, then with `flags`.
pub(super) fn web_run(
    journeys: &Journeys,
    path: &str,
    name: &str,
    snapshot: &[u8],
    image: &[u8],
    ratio: Option<f64>,
    flags: &[&str],
) -> (String, Value) {
    let out = journeys.out(name);
    save(&out, "open-the-app.yml", snapshot);
    save(&out, "start.png", image);
    if let Some(ratio) = ratio {
        save(
            &out,
            "start.diff.json",
            json!({"ratio": ratio}).to_string().as_bytes(),
        );
        save(&out, "start.diff.png", b"diff");
    }
    let summary = journeys.run(path, &out, flags);
    (out, summary)
}

/// Pins a run of the web journey at `path` as `p1` with a threshold of
/// 0.01, puts the pin, and gives the run's folder and what `pin` gave.
pub(super) fn web_pin(journeys: &Journeys, path: &str) -> (String, Value) {
    let (out, _) = web_run(journeys, path, "first", SNAPSHOT, b"image-one", None, &[]);
    let pinned = journeys.pin(
        &out,
        "p1",
        &[
            "--platform",
            "darwin-arm64 chromium-1255 1280x800",
            "--threshold",
            "0.01",
            "--mask",
            "start=text \"12:00\"",
        ],
    );
    journeys.put_pin(&pinned);
    (out, pinned)
}

#[test]
fn a_web_pin_keeps_the_snapshot_and_screenshot_and_a_rerun_missing_a_pinned_role_fails_naming_it() {
    let journeys = Journeys::pinning();
    let path = web(&journeys);
    let (out, pinned) = web_pin(&journeys, &path);
    assert_eq!(pinned["pin"], "/journeys/app/pins/w/p1.md", "{pinned}");
    assert_eq!(
        pinned["shots"],
        json!([{"file": format!("{out}/start.png"), "path": "/journeys/app/pins/w/p1/start.png"}])
    );
    let lines = pinned["lines"].as_array().unwrap();
    assert_eq!(
        lines[0]["path"],
        "/journeys/app/pins/w/p1/open-the-app.aria.md"
    );
    assert_eq!(lines[0]["text"], text(SNAPSHOT));
    let record = &lines[1]["record"];
    assert_eq!(record["steps"][0]["shot"]["threshold"], 0.01, "{record}");
    assert_eq!(
        record["steps"][0]["shot"]["mask"],
        json!(["text \"12:00\""])
    );
    assert_eq!(record["platform"], "darwin-arm64 chromium-1255 1280x800");
    assert_eq!(
        journeys.board.checked("/journeys/app/pins/"),
        codes(&[
            ("/journeys/app/pins/w/p1.md", None),
            ("/journeys/app/pins/w/p1/open-the-app.aria.md", None),
            ("/journeys/app/pins/w/p1/start.png", None),
        ])
    );
    let pin = ["--pin", "/journeys/app/pins/w/p1.md"];

    let missing = b"- banner:\n  - button \"Sign in\" [ref=e1]\n";
    let (_, failed) = web_run(
        &journeys,
        &path,
        "missing",
        missing,
        b"image-one",
        None,
        &pin,
    );
    assert_eq!(failed["verdict"], "fail", "{failed}");
    assert_eq!(failed["steps"][0]["failed"], json!(["pin: link \"Help\""]));
}

#[test]
fn a_screenshot_differing_past_the_threshold_looks_different_and_never_fails_the_step() {
    let journeys = Journeys::pinning();
    let path = web(&journeys);
    web_pin(&journeys, &path);
    let pin = ["--pin", "/journeys/app/pins/w/p1.md"];
    let (out, different) = web_run(
        &journeys,
        &path,
        "different",
        SNAPSHOT,
        b"image-two",
        Some(0.2),
        &pin,
    );
    assert_eq!(different["verdict"], "pass", "{different}");
    assert_eq!(different["steps"][0]["looks"], "different");
    let recorded = journeys.board.call(
        "journeys.record",
        &[
            "--outs",
            &out,
            "--suite",
            "/suites/journeys-app",
            "--run",
            "r1",
        ],
    );
    let shots: Vec<&str> = (recorded["shots"].as_array().unwrap().iter())
        .map(|shot| shot["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        shots,
        [
            "/suites/journeys-app/evidence/r1/w/start.png",
            "/suites/journeys-app/evidence/r1/w/start.diff.png"
        ]
    );

    let (_, close) = web_run(
        &journeys,
        &path,
        "close",
        SNAPSHOT,
        b"image-two",
        Some(0.001),
        &pin,
    );
    assert_eq!(close["steps"][0]["looks"], Value::Null, "{close}");
    let (_, same) = web_run(&journeys, &path, "same", SNAPSHOT, b"image-one", None, &pin);
    assert_eq!(same["steps"][0]["looks"], Value::Null, "{same}");
    let (unmeasured_out, unmeasured) = web_run(
        &journeys,
        &path,
        "unmeasured",
        SNAPSHOT,
        b"image-two",
        None,
        &pin,
    );
    assert_eq!(
        unmeasured["steps"][0]["looks"], "not measured",
        "{unmeasured}"
    );
    assert_eq!(unmeasured["verdict"], "pass");
    let steps = steps_file(&unmeasured_out)["steps"].clone();
    let mut checks = steps
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["checks"].as_array().unwrap().clone());
    assert!(
        checks.all(|c| c.get("ratio") != Some(&Value::Null)),
        "{steps}"
    );
}

#[test]
fn a_run_against_a_pin_whose_files_are_gone_is_blocked() {
    let journeys = Journeys::pinning();
    let path = web(&journeys);
    let (out, _) = web_run(&journeys, &path, "first", SNAPSHOT, b"image-one", None, &[]);
    journeys.put_pin(&journeys.pin(&out, "p1", &[]));
    journeys
        .board
        .delete("journeys/app/pins/w/p1/open-the-app.aria.md");
    let (_, blocked) = web_run(
        &journeys,
        &path,
        "again",
        SNAPSHOT,
        b"image-one",
        None,
        &["--pin", "/journeys/app/pins/w/p1.md"],
    );
    assert_eq!(blocked["steps"][0]["verdict"], "blocked", "{blocked}");
    assert!(
        (blocked["steps"][0]["reason"].as_str().unwrap()).contains("open-the-app.aria.md"),
        "{blocked}"
    );
}

#[test]
fn only_the_approvers_answer_approves_and_changes_gives_changes_asked() {
    let journeys = Journeys::pinning();
    let path = journeys.journey("j", "reads", &console("1. Say", "$ echo hi\n? 0\nhi", ""));
    let pin = journeys.pinned(&path, "j", "p1");
    let question = journeys.ask(&pin);
    journeys.answer(&question, "approve", &["--session", "local_1"]);
    assert_eq!(journeys.state(&path), "awaiting_review");
    journeys.answer(&question, "approve", &["--person", "ana"]);
    assert_eq!(journeys.state(&path), "awaiting_review");
    journeys.answer(&question, "changes", &["--person", APPROVER]);
    assert_eq!(journeys.state(&path), "changes_asked");
    let status = journeys.status();
    assert_eq!(status["journeys"][0]["pin"], pin.as_str(), "{status}");
    assert_eq!(status["journeys"][0]["question"], question.as_str());
}

#[test]
fn affected_names_each_approved_journey_a_change_edits_directly_or_through_a_steps_record() {
    let journeys = Journeys::pinning();
    journeys.steps(
        "s",
        &json!({}),
        &console("1. Shared", "$ echo s\n? 0\ns", ""),
    );
    let direct = journeys.journey("a", "reads", &console("1. A", "$ echo a\n? 0\na", ""));
    let through = journeys.journey("b", "reads", "use: /journeys/app/steps/s.md\n");
    let unapproved = journeys.journey("c", "reads", "use: /journeys/app/steps/s.md\n");
    let untouched = journeys.journey("d", "reads", &console("1. D", "$ echo d\n? 0\nd", ""));
    journeys.approved(&direct, "a", "p1");
    journeys.approved(&through, "b", "p1");
    journeys.approved(&untouched, "d", "p1");
    journeys.pinned(&unapproved, "c", "p1");
    let affected = journeys.board.call(
        "journeys.affected",
        &[
            "--paths",
            &direct,
            "--paths",
            "/journeys/app/steps/s.md",
            "--approver",
            APPROVER,
        ],
    );
    assert_eq!(
        affected["reapprove"],
        json!([direct, through]),
        "{affected}"
    );
    let plain = journeys
        .board
        .call("journeys.affected", &["--paths", &direct]);
    assert_eq!(plain["reapprove"], Value::Null, "{plain}");
    assert_eq!(plain["approval"], Value::Null, "{plain}");
}

impl Journeys {
    /// The blob `board get --json` gives for `path`.
    fn blob(&self, path: &str) -> String {
        let report = self.board.json(&["get", path]);
        report["data"][0]["blob"].as_str().unwrap().to_owned()
    }

    /// Files a question with `text` and `refs`, asked by a person who is
    /// not the approver, returning its path.
    fn ask_text(&self, text: &str, refs: &[&str]) -> String {
        let mut arguments = vec!["--question", text];
        for path in refs {
            arguments.extend_from_slice(&["--refs", path]);
        }
        arguments.extend_from_slice(&[
            "--option",
            "approve=Yes.",
            "--option",
            "changes=No.",
            "--person",
            "ana",
        ]);
        let asked = self.board.call("plans.ask", &arguments);
        asked["path"].as_str().unwrap().to_owned()
    }

    /// Two journeys, `a` and `b`, each pinned as `p1` and never asked
    /// about, with each pin's path.
    fn two_pinned(&self) -> [(String, String); 2] {
        ["a", "b"].map(|name| {
            let path = self.journey(
                name,
                "reads",
                &console("1. Say", &format!("$ echo {name}\n? 0\n{name}"), ""),
            );
            let pin = self.pinned(&path, name, "p1");
            (path, pin)
        })
    }
}

#[test]
fn one_question_approves_each_pin_its_text_names_and_only_on_the_approvers_answer() {
    let journeys = Journeys::pinning();
    let [(a, pin_a), (b, pin_b)] = journeys.two_pinned();
    let text = format!(
        "Merge the change?\n- {a}, pinned as {pin_a} at blob {}\n- {b}, pinned as {pin_b} at blob {}",
        journeys.blob(&pin_a),
        journeys.blob(&pin_b)
    );
    let question = journeys.ask_text(&text, &[&a, &pin_a, &b, &pin_b]);
    journeys.answer(&question, "approve", &["--session", "local_1"]);
    assert_eq!(journeys.state(&a), "awaiting_review");
    assert_eq!(journeys.state(&b), "awaiting_review");
    journeys.answer(&question, "approve", &["--person", APPROVER]);
    assert_eq!(journeys.state(&a), "approved");
    assert_eq!(journeys.state(&b), "approved");
}

#[test]
fn a_pin_in_a_questions_refs_whose_blob_its_text_never_names_is_not_approved() {
    let journeys = Journeys::pinning();
    let [(a, pin_a), (b, pin_b)] = journeys.two_pinned();
    let text = format!(
        "Merge the change?\n- {a}, pinned as {pin_a} at blob {}\n- /mounted{pin_b} at blob {}",
        journeys.blob(&pin_a),
        journeys.blob(&pin_b)
    );
    let question = journeys.ask_text(&text, &[&a, &pin_a, &b, &pin_b]);
    journeys.answer(&question, "approve", &["--person", APPROVER]);
    assert_eq!(journeys.state(&a), "approved");
    assert_eq!(journeys.state(&b), "awaiting_review");
}

#[test]
fn a_question_in_the_first_approval_wording_still_approves_its_pin() {
    let journeys = Journeys::pinning();
    let path = journeys.journey("j", "reads", &console("1. Say", "$ echo hi\n? 0\nhi", ""));
    let pin = journeys.pinned(&path, "j", "p1");
    let text = format!(
        "Do the steps of {path} and the run pinned as {pin} at blob {} show the journey working as you expect?",
        journeys.blob(&pin)
    );
    let question = journeys.ask_text(&text, &[&path, &pin]);
    journeys.answer(&question, "approve", &["--person", APPROVER]);
    assert_eq!(journeys.state(&path), "approved");
}

#[test]
fn affected_gives_the_text_and_refs_that_reapprove_an_edited_journey_once_it_has_a_current_pin() {
    let journeys = Journeys::pinning();
    let path = journeys.journey("a", "reads", &console("1. A", "$ echo a\n? 0\na", ""));
    journeys.approved(&path, "a", "p1");
    let approved = journeys.board.read("journeys/app/a.md");
    journeys.board.write(
        "journeys/app/a.md",
        &approved.replace("Story.", "Story, edited."),
    );
    let affected = || {
        (journeys.board).call(
            "journeys.affected",
            &["--paths", &path, "--approver", APPROVER],
        )
    };
    let unpinned = affected();
    assert_eq!(unpinned["reapprove"], json!([path]), "{unpinned}");
    let approval = &unpinned["approval"];
    assert_eq!(approval["ready"], false, "{unpinned}");
    assert_eq!(approval["text"], Value::Null, "{unpinned}");
    assert_eq!(approval["refs"], json!([]), "{unpinned}");
    let missing = &approval["missing"];
    assert_eq!(missing.as_array().unwrap().len(), 1, "{unpinned}");
    assert_eq!(missing[0]["journey"], path.as_str());
    assert_eq!(
        missing[0]["run"],
        format!("board call journeys.run --path {path} --out <out>")
    );
    assert_eq!(
        missing[0]["pin"],
        format!("board call journeys.pin --out <out> --approver {APPROVER}")
    );

    let pin = journeys.pinned(&path, "a2", "p2");
    let pinned = affected();
    let approval = &pinned["approval"];
    assert_eq!(approval["ready"], true, "{pinned}");
    assert_eq!(approval["missing"], json!([]), "{pinned}");
    assert_eq!(approval["refs"], json!([path, pin]), "{pinned}");
    let text = approval["text"].as_str().unwrap();
    assert!(
        text.contains(&format!("{pin} at blob {}", journeys.blob(&pin))),
        "{text}"
    );
    let refs: Vec<&str> = (approval["refs"].as_array().unwrap().iter())
        .map(|r| r.as_str().unwrap())
        .collect();
    let question = journeys.ask_text(text, &refs);
    assert_eq!(journeys.state(&path), "awaiting_review");
    journeys.answer(&question, "approve", &["--person", APPROVER]);
    assert_eq!(journeys.state(&path), "approved");
    assert_eq!(journeys.status()["journeys"][0]["pin"], pin.as_str());
}

#[test]
fn tidy_lists_an_old_unapproved_pin_and_its_files_and_never_an_approved_one() {
    let journeys = Journeys::pinning();
    let path = web(&journeys);
    let (out, _) = web_run(&journeys, &path, "first", SNAPSHOT, b"image-one", None, &[]);
    journeys.put_pin(&journeys.pin(&out, "p1", &[]));
    let question = journeys.ask("/journeys/app/pins/w/p1.md");
    journeys.answer(&question, "approve", &["--person", APPROVER]);
    let (out, _) = web_run(
        &journeys,
        &path,
        "second",
        SNAPSHOT,
        b"image-two",
        None,
        &[],
    );
    let second = journeys.pin(&out, "p2", &["--approver", APPROVER]);
    assert_eq!(
        second["lines"][1]["record"]["supersedes"],
        "/journeys/app/pins/w/p1.md"
    );
    journeys.put_pin(&second);
    let tidy = |days: &str| {
        (journeys.board).call(
            "journeys.tidy",
            &["--app", "app", "--approver", APPROVER, "--days", days],
        )
    };
    assert_eq!(tidy("14")["lines"], json!([]));
    let lines = tidy("0")["lines"].clone();
    assert_eq!(
        lines,
        json!([
            {"path": "/journeys/app/pins/w/p2.md", "remove": true},
            {"path": "/journeys/app/pins/w/p2/open-the-app.aria.md", "remove": true},
            {"path": "/journeys/app/pins/w/p2/start.png", "remove": true}
        ])
    );
    let batch: String = (lines.as_array().unwrap().iter())
        .map(|line| line.to_string() + "\n")
        .collect();
    let put = journeys.board.run_with(&["put", "--batch"], &batch);
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    assert_eq!(journeys.state(&path), "approved");
}

#[test]
fn an_approval_goes_stale_when_the_pin_or_a_pinned_file_changes_and_run_blocks_a_changed_file() {
    let journeys = Journeys::pinning();
    let path = web(&journeys);
    web_pin(&journeys, &path);
    let question = journeys.ask("/journeys/app/pins/w/p1.md");
    journeys.answer(&question, "approve", &["--person", APPROVER]);
    assert_eq!(journeys.state(&path), "approved");
    let file = "/journeys/app/pins/w/p1/open-the-app.aria.md";
    let kept = journeys.get(file);
    journeys.put(file, &kept.replace("  - link \"Help\" [ref=e2]\n", ""));
    assert_eq!(journeys.state(&path), "approval_stale");
    assert_eq!(journeys.status()["journeys"][0]["changed"], json!([file]));
    let missing = b"- banner:\n  - button \"Sign in\" [ref=e1]\n";
    let pin = ["--pin", "/journeys/app/pins/w/p1.md"];
    let (_, blocked) = web_run(
        &journeys,
        &path,
        "edited",
        missing,
        b"image-one",
        None,
        &pin,
    );
    assert_eq!(blocked["steps"][0]["verdict"], "blocked", "{blocked}");
    assert!(
        (blocked["steps"][0]["reason"].as_str().unwrap()).contains("open-the-app.aria.md"),
        "{blocked}"
    );
    journeys.put(file, &kept);
    assert_eq!(journeys.state(&path), "approved");
    let record = journeys.get("/journeys/app/pins/w/p1.md");
    assert!(record.contains("\"threshold\": 0.01"), "{record}");
    journeys.put(
        "/journeys/app/pins/w/p1.md",
        &record.replace("\"threshold\": 0.01", "\"threshold\": 1"),
    );
    assert_eq!(journeys.state(&path), "approval_stale");
    assert_eq!(
        journeys.status()["journeys"][0]["changed"],
        json!(["/journeys/app/pins/w/p1.md"])
    );
}

#[test]
fn an_approve_answer_to_a_question_that_names_no_pin_blob_never_approves() {
    let journeys = Journeys::pinning();
    let path = journeys.journey("j", "reads", &console("1. Say", "$ echo hi\n? 0\nhi", ""));
    let pin = journeys.pinned(&path, "j", "p1");
    let asked = journeys.board.call(
        "plans.ask",
        &[
            "--question",
            "Is this journey right?",
            "--refs",
            &path,
            "--refs",
            &pin,
            "--option",
            "approve=Yes.",
            "--option",
            "changes=No.",
            "--person",
            "ana",
        ],
    );
    let question = asked["path"].as_str().unwrap();
    journeys.answer(question, "approve", &["--person", APPROVER]);
    assert_eq!(journeys.state(&path), "awaiting_review");
    let named = journeys.ask(&pin);
    let got = text(&journeys.board.run(&["get", &named]).stdout);
    assert!(got.contains("at blob "), "{got}");
}

#[test]
fn record_keeps_a_snapshot_diff_for_each_step_and_the_whole_snapshot_of_a_failed_step() {
    let journeys = Journeys::pinning();
    let steps = "### 1. Open\n\nOpen.\n\n- see: button \"A\"\n\n### 2. Next\n\nNext.\n\n- see: button \"B\"\n\n### 3. Last\n\nLast.\n\n- see: button \"Z\"\n";
    let path = journeys.journey("j", "reads", steps);
    let out = journeys.out("j");
    let two = "- button \"A\" [ref=e1]\n- button \"B\" [ref=e2]\n";
    save(&out, "open.yml", b"- button \"A\" [ref=e1]\n");
    save(&out, "next.yml", two.as_bytes());
    save(&out, "last.yml", two.as_bytes());
    assert_eq!(journeys.run(&path, &out, &[])["verdict"], "fail");
    let recorded = journeys.board.call(
        "journeys.record",
        &[
            "--outs",
            &out,
            "--suite",
            "/suites/journeys-app",
            "--run",
            "r1",
        ],
    );
    let base = "/suites/journeys-app/evidence/r1/j";
    let texts: Vec<(String, String)> = (recorded["lines"].as_array().unwrap().iter())
        .filter(|line| line.get("text").is_some())
        .map(|line| {
            (
                line["path"].as_str().unwrap().to_owned(),
                line["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        texts,
        [
            (
                format!("{base}/open.aria.diff"),
                "--- /dev/null\n+++ open.yml\n@@ -0,0 +1,1 @@\n+- button \"A\" [ref=e1]\n"
                    .to_owned()
            ),
            (
                format!("{base}/next.aria.diff"),
                "--- open.yml\n+++ next.yml\n@@ -1,0 +2,1 @@\n+- button \"B\" [ref=e2]\n"
                    .to_owned()
            ),
            (format!("{base}/last.yml"), two.to_owned()),
        ]
    );
    let evidence = &recorded["lines"].as_array().unwrap()[3]["record"];
    assert_eq!(
        evidence["steps"][2]["snapshot"],
        json!({"kind": "full", "file": format!("{base}/last.yml"), "against": null})
    );
    assert_eq!(
        evidence["steps"][1]["snapshot"],
        json!({"kind": "diff", "file": format!("{base}/next.aria.diff"), "against": "open"})
    );
    let batch: String = (recorded["lines"].as_array().unwrap().iter())
        .map(|line| line.to_string() + "\n")
        .collect();
    journeys.board.write(
        "suites/journeys-app.json",
        &json!({"$type": "runs/suite/v1", "kind": "test", "method": "Run each journey."})
            .to_string(),
    );
    let put = journeys.board.run_with(&["put", "--batch"], &batch);
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
}
