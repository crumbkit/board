//! The bypass plugin through the binary, in the owner's personal board
//! with the test signer: what `grant` writes and refuses, and when `check`
//! admits a gate's retried action through a grant. Each refusal has an
//! admitted twin. The forgery tests are the security reviews' reproductions.

use std::time::{Duration, SystemTime};

use board_model::utc_seconds;

use super::*;

/// The session the environment names in most calls.
const SESSION: &str = "local_0a1b";

/// A reason of `words` words.
fn reason(words: usize) -> String {
    vec!["word"; words].join(" ")
}

/// `bypass.grant` flags for `gate` and `scope` with a 20-word reason and
/// the exact confirmation.
fn flags(gate: &str, scope: &str) -> Vec<String> {
    [
        "--gate",
        gate,
        "--scope",
        scope,
        "--reason",
        &reason(20),
        "--confirm",
        &format!("I bypass {gate} for {scope}"),
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Now, moved by `minutes`, as a record's timestamp.
fn minutes_from_now(minutes: i64) -> String {
    let now = SystemTime::now();
    let by = Duration::from_secs(minutes.unsigned_abs() * 60);
    utc_seconds(if minutes < 0 { now - by } else { now + by })
}

/// A grant record for `gate` and `scope` of `class`, as `bypass.grant`
/// would write it a minute ago for an hour in [`SESSION`], with `fields`
/// over it: the change its scope names, a question for a signed class, and
/// for a leak grant the finding its scope pins.
fn grant_record(gate: &str, scope: &str, class: &str, fields: &Value) -> String {
    let mut record = json!({
        "$type": "bypass/grant/v1",
        "gate": gate,
        "scope": scope,
        "class": class,
        "reason": reason(20),
        "by": {"session": SESSION},
        "at": minutes_from_now(-1),
        "until": minutes_from_now(59),
    });
    if let Some(name) = scope.strip_prefix("/changes/") {
        let name = name.split(['/', '#', '@']).next().unwrap();
        record["change"] = json!(format!("/changes/{name}"));
    }
    if class != "process" {
        record["question"] = json!("/projects/bypass/questions/q");
    }
    if class == "leak" {
        record["finding"] = json!(scope.rsplit_once('@').unwrap().1);
    }
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    record.to_string()
}

impl Personal {
    /// The personal board enabling each of `plugins`, set to commit each
    /// put, with every file it holds committed, since a grant counts only
    /// once the board's git history holds it.
    fn committing(plugins: &[&str]) -> Self {
        let personal = Self::enabling(plugins);
        let file = personal.board.workdir().join(".board/board.json");
        let mut config: Value =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        config["commit_on_put"] = json!(true);
        personal.write(".board/board.json", &config.to_string());
        personal.commit_all();
        personal
    }

    /// Commits every file in the board's working tree, as an agent's own
    /// `git commit` does.
    #[expect(
        clippy::disallowed_methods,
        reason = "a hand-written grant is committed with git, as an agent outside Board would"
    )]
    fn commit_all(&self) {
        for arguments in [
            ["config", "user.name", "t"].as_slice(),
            &["config", "user.email", "t@t"],
            &["add", "-A"],
            &["-c", "commit.gpgsign=false", "commit", "-qm", "fixture"],
        ] {
            let done = std::process::Command::new("git")
                .args(arguments)
                .current_dir(self.board.workdir())
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        }
    }

    /// `board --json call bypass.<capability>` with `flags` and `stdin`,
    /// with the session variable set to `session` when given: its exit code
    /// and its one document.
    fn call_bypass(
        &self,
        capability: &str,
        flags: &[String],
        session: Option<&str>,
        stdin: &str,
    ) -> (u8, Value) {
        let inherited: Vec<(&str, &str)> = (session.map(|session| ("BOARD_SESSION", session)))
            .into_iter()
            .collect();
        self.call_bypass_with(capability, flags, &inherited, stdin)
    }

    /// [`Personal::call_bypass`] with `inherited` as the variables Board
    /// inherited.
    fn call_bypass_with(
        &self,
        capability: &str,
        flags: &[String],
        inherited: &[(&str, &str)],
        stdin: &str,
    ) -> (u8, Value) {
        let target = format!("bypass.{capability}");
        let mut arguments = vec!["--json", "call", &target];
        arguments.extend(flags.iter().map(String::as_str));
        let ran = self.run_inheriting(None, self.board.workdir(), &arguments, stdin, inherited);
        (ran.code, json(&ran))
    }

    /// Writes `record` at `path` and commits it, as an agent with git can.
    fn commit_grant(&self, path: &str, record: &str) {
        self.write(path, record);
        self.commit_all();
    }

    /// [`Personal::call_bypass`] in the session [`SESSION`].
    fn bypass(&self, capability: &str, flags: &[String]) -> (u8, Value) {
        self.call_bypass(capability, flags, Some(SESSION), "")
    }

    /// The output of a `bypass.grant` that must write.
    fn grant(&self, flags: &[String]) -> Value {
        let (code, document) = self.bypass("grant", flags);
        assert_eq!(code, 0, "{document}");
        document["data"]["output"].clone()
    }

    /// The output of `bypass.check` for `gate` and `scope`.
    fn check(&self, gate: &str, scope: &str) -> Value {
        let given = ["--gate", gate, "--scope", scope].map(str::to_owned);
        let (code, document) = self.bypass("check", &given);
        assert_eq!(code, 0, "{document}");
        document["data"]["output"].clone()
    }

    /// The paths under `/bypasses` in the working tree.
    fn bypasses(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.board.workdir().join("bypasses")) else {
            return Vec::new();
        };
        let mut paths: Vec<String> = (entries.map(|entry| entry.unwrap().path()))
            .filter_map(|path| Some(format!("/bypasses/{}", path.file_stem()?.to_str()?)))
            .collect();
        paths.sort();
        paths.dedup();
        paths
    }

    /// How many questions are filed under the bypass project.
    fn questions(&self) -> usize {
        let folder = self.board.workdir().join("projects/bypass/questions");
        std::fs::read_dir(folder).map_or(0, Iterator::count)
    }

    /// Writes an answer by `person` to `question` choosing `choice`, as any
    /// writer of the board can.
    fn choose(&self, question: &str, choice: &str, person: &str, file: &str) {
        let answer = json!({
            "$type": "plans/answer/v2",
            "question": question,
            "choice": choice,
            "words": "As I chose.",
            "answered": "2026-12-03T10:00:00Z",
            "by": {"person": person},
        });
        self.write(
            &format!("projects/bypass/answers/{file}.json"),
            &answer.to_string(),
        );
    }

    /// `bypass.grant` with `input` as JSON on stdin in [`SESSION`]: its
    /// exit code and its one document.
    fn grant_json(&self, input: &Value) -> (u8, Value) {
        let stdin = ["--stdin".to_owned()];
        self.call_bypass("grant", &stdin, Some(SESSION), &input.to_string())
    }

    /// The output of a `bypass.grant` of `input` that must write.
    fn granted(&self, input: &Value) -> Value {
        let (code, document) = self.grant_json(input);
        assert_eq!(code, 0, "{document}");
        document["data"]["output"].clone()
    }
}

/// The `bypass.grant` input for `gate` and `scope` as JSON, with a
/// 20-word reason and the exact confirmation.
fn input(gate: &str, scope: &str) -> Value {
    json!({
        "gate": gate,
        "scope": scope,
        "reason": reason(20),
        "confirm": format!("I bypass {gate} for {scope}"),
    })
}

const WIP: &str = "changes::wip::full";
const CHANGE: &str = "/changes/a";
const UNMET: &str = "changes::gate::unmet";
const OWNER_APPROVAL: &str = "/changes/a#owner-approval@r1";
const CREDENTIAL: &str = "board::put::credential";
const NOTE: &str = "/notes/today@fingerprint-1";

#[test]
fn grant_refuses_a_19_word_reason_and_writes_a_process_grant_with_20() {
    let personal = Personal::committing(&["bypass"]);
    let mut short = flags(WIP, CHANGE);
    short[5] = reason(19);
    let (code, refused) = personal.bypass("grant", &short);
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::reason_short", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let granted = personal.grant(&flags(WIP, CHANGE));
    assert_eq!(
        (&granted["class"], &granted["state"]),
        (&json!("process"), &json!("active"))
    );
    let path = granted["path"].as_str().unwrap();
    let record = personal.record(path).unwrap();
    assert_eq!(
        (
            &record["$type"],
            &record["gate"],
            &record["scope"],
            &record["reason"]
        ),
        (
            &json!("bypass/grant/v1"),
            &json!(WIP),
            &json!(CHANGE),
            &json!(reason(20))
        )
    );
    assert_eq!(personal.pending(), Vec::<String>::new());
}

#[test]
fn grant_refuses_a_confirmation_one_character_off_and_writes_with_the_exact_one() {
    let personal = Personal::committing(&["bypass"]);
    let mut off = flags(WIP, CHANGE);
    off[7] = format!("I bypass {WIP} for {CHANGE}.");
    let (code, refused) = personal.bypass("grant", &off);
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::unconfirmed", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    personal.grant(&flags(WIP, CHANGE));
    assert_eq!(personal.bypasses().len(), 1);
}

#[test]
fn grant_refuses_a_code_board_gives_when_it_cannot_act_and_writes_for_a_gate() {
    let personal = Personal::committing(&["bypass"]);
    let (code, refused) = personal.bypass("grant", &flags("board::json::parse", CHANGE));
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::not_a_gate", "{refused}");
    let (code, refused) = personal.bypass("grant", &flags(UNMET, CHANGE));
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::not_a_gate", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let granted = personal.grant(&flags(UNMET, "/changes/a#plan-sections"));
    assert_eq!(granted["class"], "process");
}

#[test]
fn grant_refuses_a_bound_check_whose_scope_names_no_pin_and_writes_one_that_names_it() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let (code, refused) = personal.bypass("grant", &flags(UNMET, "/changes/a#owner-approval"));
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::not_a_gate", "{refused}");
    assert!(
        refused["message"].as_str().unwrap().contains('@'),
        "{refused}"
    );
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let granted = personal.grant(&flags(UNMET, OWNER_APPROVAL));
    assert_eq!(granted["class"], "owner");
}

#[test]
fn the_merge_gate_needs_a_land_check_in_its_scope_and_takes_that_checks_class() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let merge = "github::merge::gate";
    let (code, refused) = personal.bypass("grant", &flags(merge, CHANGE));
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::not_a_gate", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let owner = personal.grant(&flags(merge, OWNER_APPROVAL));
    assert_eq!(
        (&owner["class"], &owner["state"]),
        (&json!("owner"), &json!("pending"))
    );
    assert_eq!(personal.check(merge, OWNER_APPROVAL)["admitted"], false);
    let process = personal.grant(&flags(merge, "/changes/a#pull-request"));
    assert_eq!(process["class"], "process");
    assert_eq!(
        personal.check(merge, "/changes/a#pull-request")["admitted"],
        true
    );
}

#[test]
fn check_admits_only_a_grant_of_the_same_code_and_scope() {
    let personal = Personal::committing(&["bypass"]);
    let granted = personal.grant(&flags(WIP, CHANGE));
    let admitted = personal.check(WIP, CHANGE);
    assert_eq!(
        (&admitted["admitted"], &admitted["grant"]),
        (&json!(true), &granted["path"])
    );
    for (gate, scope) in [(WIP, "/changes/b"), ("changes::plan::too_long", CHANGE)] {
        let other = personal.check(gate, scope);
        assert_eq!(other["admitted"], false, "{gate} {scope}: {other}");
    }
}

#[test]
fn check_admits_nothing_through_a_grant_past_its_until() {
    let personal = Personal::committing(&["bypass"]);
    let fields = json!({"at": "2020-01-01T00:00:00Z", "until": "2020-01-01T01:00:00Z"});
    personal.commit_grant(
        "bypasses/old.json",
        &grant_record(WIP, CHANGE, "process", &fields),
    );
    let expired = personal.check(WIP, CHANGE);
    assert_eq!(expired["admitted"], false, "{expired}");
    personal.grant(&flags(WIP, CHANGE));
    assert_eq!(personal.check(WIP, CHANGE)["admitted"], true);
}

#[test]
fn grant_refuses_a_window_over_24_hours_and_list_shows_each_grant_with_its_state() {
    let personal = Personal::committing(&["bypass"]);
    let mut long = flags(WIP, CHANGE);
    long.extend(["--for".to_owned(), "1441".to_owned()]);
    let (code, refused) = personal.bypass("grant", &long);
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    long[9] = "1440".to_owned();
    let granted = personal.grant(&long);
    let (code, listed) = personal.bypass("list", &[]);
    assert_eq!(code, 0, "{listed}");
    let rows = &listed["data"]["output"]["grants"];
    assert_eq!(rows.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(
        (&rows[0]["path"], &rows[0]["state"], &rows[0]["gate"]),
        (&granted["path"], &json!("active"), &json!(WIP))
    );
}

#[test]
fn grant_refuses_a_by_in_its_input_and_takes_by_from_the_session_variable() {
    let personal = Personal::committing(&["bypass"]);
    let mut claimed = input(WIP, CHANGE);
    claimed["by"] = json!({"person": "owner"});
    let (code, refused) = personal.grant_json(&claimed);
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let named = personal.granted(&input(WIP, CHANGE));
    let record = personal.record(named["path"].as_str().unwrap()).unwrap();
    assert_eq!(
        (&record["by"], &record["claimed"]),
        (&json!({"session": SESSION}), &json!(true))
    );
    let (code, bare) = personal.call_bypass("grant", &flags(WIP, "/changes/b"), None, "");
    assert_eq!(code, 0, "{bare}");
    let record = personal.record(bare["data"]["output"]["path"].as_str().unwrap());
    assert_eq!(record.unwrap().get("by"), None);
}

#[test]
fn a_grant_outside_bypasses_admits_nothing_and_the_same_grant_at_bypasses_admits() {
    let personal = Personal::committing(&["bypass"]);
    let record = grant_record(WIP, CHANGE, "process", &json!({}));
    personal.write("notes/forged.json", &record);
    personal.commit_grant("bypasses/deeper/forged.json", &record);
    assert_eq!(personal.check(WIP, CHANGE)["admitted"], false);
    personal.commit_grant("bypasses/forged.json", &record);
    let admitted = personal.check(WIP, CHANGE);
    assert_eq!(
        (&admitted["admitted"], &admitted["grant"]),
        (&json!(true), &json!("/bypasses/forged"))
    );
}

#[test]
fn a_grant_whose_class_is_not_the_registrys_admits_nothing_and_check_says_why() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let forged = [
        (UNMET, OWNER_APPROVAL),
        (UNMET, "/changes/a#data-signed@r1"),
        (UNMET, "/changes/a#signing-approval@r1"),
        ("autosync::board::unsigned", "/settings@sha256:0a1b"),
        ("board::settings::unsigned", "/settings@sha256:0a1b"),
        (CREDENTIAL, NOTE),
        ("github::merge::gate", OWNER_APPROVAL),
    ];
    for (at, (gate, scope)) in forged.iter().enumerate() {
        let record = grant_record(gate, scope, "process", &json!({}));
        personal.commit_grant(&format!("bypasses/forged-{at}.json"), &record);
        let check = personal.check(gate, scope);
        assert_eq!(check["admitted"], false, "{gate} {scope}: {check}");
        let why = check["ignored"][0]["why"].as_str().unwrap_or_default();
        assert!(why.contains("class"), "{gate} {scope}: {check}");
    }
    assert_eq!(personal.pending(), Vec::<String>::new());
}

#[test]
fn a_grant_with_a_window_over_24_hours_a_future_at_or_a_short_reason_admits_nothing() {
    let personal = Personal::committing(&["bypass"]);
    let bad = [
        json!({"until": minutes_from_now(1441)}),
        json!({"at": minutes_from_now(10)}),
        json!({"reason": reason(19)}),
        json!({"until": minutes_from_now(-2)}),
    ];
    for (at, fields) in bad.iter().enumerate() {
        let scope = format!("/changes/bad-{at}");
        let record = grant_record(WIP, &scope, "process", fields);
        personal.commit_grant(&format!("bypasses/bad-{at}.json"), &record);
        let check = personal.check(WIP, &scope);
        assert_eq!(check["admitted"], false, "{fields}: {check}");
    }
    let ok = grant_record(WIP, "/changes/ok", "process", &json!({}));
    personal.commit_grant("bypasses/ok.json", &ok);
    assert_eq!(personal.check(WIP, "/changes/ok")["admitted"], true);
}

#[test]
fn a_grant_in_a_mounted_repository_admits_nothing_and_the_same_grant_in_this_board_admits() {
    let personal = Personal::committing(&["bypass"]);
    let process = grant_record(WIP, "/changes/m", "process", &json!({}));
    let repository = Scenario::new();
    let commit = repository.commit(&[
        ("bypasses/grant.json", &process),
        ("tests/fixtures/grant.json", &process),
    ]);
    personal.write("repos/r.json", &mount_of(&repository.path(), commit));
    assert_eq!(
        personal.run(&["get", "/repos/r/bypasses/grant"]).code,
        0,
        "the mount is read"
    );
    let check = personal.check(WIP, "/changes/m");
    assert_eq!(check["admitted"], false, "{check}");
    personal.commit_grant("bypasses/grant.json", &process);
    assert_eq!(personal.check(WIP, "/changes/m")["admitted"], true);
}

/// A leak grant for a credential in `/notes/today`: its output.
fn leak(personal: &Personal) -> Value {
    let mut given = input(CREDENTIAL, NOTE);
    given["finding"] = json!("fingerprint-1");
    personal.granted(&given)
}

#[test]
fn a_leak_grant_that_names_no_session_is_refused_and_one_that_names_a_session_asks() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let (code, refused) = personal.call_bypass("grant", &flags(CREDENTIAL, NOTE), None, "");
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::no_asker", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    assert_eq!(personal.pending(), Vec::<String>::new());
    let granted = personal.grant(&flags(CREDENTIAL, NOTE));
    assert_eq!(granted["state"], "pending");
}

#[test]
fn a_leak_grant_waits_for_the_owner_and_admits_once_he_signs_its_effect() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let granted = leak(&personal);
    assert_eq!(
        (&granted["class"], &granted["state"]),
        (&json!("leak"), &json!("pending"))
    );
    let effect = granted["effect"].as_str().unwrap();
    assert_eq!(personal.pending(), [effect]);
    let record = personal.record(granted["path"].as_str().unwrap()).unwrap();
    assert_eq!(
        (&record["finding"], &record["question"]),
        (&json!("fingerprint-1"), &granted["question"])
    );
    let waiting = personal.check(CREDENTIAL, NOTE);
    assert_eq!(waiting["admitted"], false, "{waiting}");
    assert_eq!(
        (
            &waiting["waiting"][0]["state"],
            &waiting["waiting"][0]["effect"]
        ),
        (&json!("pending"), &json!(effect))
    );
    personal.answer(effect, "approve");
    let signed = personal.check(CREDENTIAL, NOTE);
    assert_eq!(
        (&signed["admitted"], &signed["how"], &signed["grant"]),
        (&json!(true), &json!("signed"), &granted["path"])
    );
}

#[test]
fn a_leak_grant_whose_effect_the_owner_refuses_admits_nothing() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let granted = leak(&personal);
    personal.answer(granted["effect"].as_str().unwrap(), "refuse");
    let refused = personal.check(CREDENTIAL, NOTE);
    assert_eq!(refused["admitted"], false, "{refused}");
    assert_eq!(refused["waiting"][0]["state"], "refused");
}

#[test]
fn an_answer_any_writer_can_make_admits_no_leak_grant_and_the_owners_signature_does() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let granted = leak(&personal);
    let question = granted["question"].as_str().unwrap();
    for (file, choice) in ["break-glass", "signed", "approve"].iter().enumerate() {
        personal.choose(question, choice, "owner", &format!("a{file}"));
    }
    assert_eq!(personal.check(CREDENTIAL, NOTE)["admitted"], false);
    personal.answer(granted["effect"].as_str().unwrap(), "approve");
    let admitted = personal.check(CREDENTIAL, NOTE);
    assert_eq!(
        (&admitted["admitted"], &admitted["how"]),
        (&json!(true), &json!("signed")),
        "{admitted}"
    );
    assert_eq!(personal.bypasses().len(), 1, "check writes no record");
}

#[test]
fn an_answered_owner_grant_admits_nothing_until_the_owner_signs_its_effect() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let granted = personal.grant(&flags(UNMET, OWNER_APPROVAL));
    assert_eq!(granted["class"], "owner");
    let question = granted["question"].as_str().unwrap();
    personal.choose(question, "signed", "owner", "a");
    assert_eq!(personal.check(UNMET, OWNER_APPROVAL)["admitted"], false);
    personal.answer(granted["effect"].as_str().unwrap(), "approve");
    let signed = personal.check(UNMET, OWNER_APPROVAL);
    assert_eq!(
        (&signed["admitted"], &signed["how"]),
        (&json!(true), &json!("signed"))
    );
}

#[test]
fn a_signed_grant_edited_after_the_signature_admits_nothing() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let granted = leak(&personal);
    personal.answer(granted["effect"].as_str().unwrap(), "approve");
    assert_eq!(personal.check(CREDENTIAL, NOTE)["admitted"], true);
    let path = granted["path"].as_str().unwrap();
    let mut record = personal.record(path).unwrap();
    record["reason"] = json!(vec!["other"; 20].join(" "));
    personal.commit_grant(&format!("{}.json", &path[1..]), &record.to_string());
    let edited = personal.check(CREDENTIAL, NOTE);
    assert_eq!(edited["admitted"], false, "{edited}");
}

#[test]
fn list_shows_a_backdated_grant_that_cannot_count_first_and_says_why() {
    let personal = Personal::committing(&["bypass"]);
    let granted = personal.grant(&flags(WIP, CHANGE));
    let fields = json!({"at": "2000-01-01T00:00:00Z", "until": "2099-01-01T00:00:00Z"});
    personal.commit_grant(
        "bypasses/old.json",
        &grant_record("boundary::check::failed", "/hidden", "process", &fields),
    );
    let (code, listed) = personal.bypass("list", &["--days".to_owned(), "1".to_owned()]);
    assert_eq!(code, 0, "{listed}");
    let rows = &listed["data"]["output"]["grants"];
    assert_eq!(
        (&rows[0]["path"], &rows[0]["state"]),
        (&json!("/bypasses/old"), &json!("invalid")),
        "{listed}"
    );
    assert!(rows[0]["why"].as_str().is_some(), "{listed}");
    assert_eq!(
        (&rows[1]["path"], &rows[1]["state"]),
        (&granted["path"], &json!("active"))
    );
}

#[test]
fn board_refuses_to_remove_or_overwrite_a_grant_and_writes_a_new_one() {
    let personal = Personal::committing(&["bypass"]);
    let granted = personal.grant(&flags(WIP, CHANGE));
    let path = granted["path"].as_str().unwrap();
    let removed = personal.run(&["--json", "rm", path]);
    assert_ne!(removed.code, 0);
    assert_eq!(json(&removed)["code"], "board::put::written_once");
    let record = personal.record(path).unwrap().to_string();
    let over = personal.run_in(personal.board.workdir(), &["--json", "put", path], &record);
    assert_eq!(json(&over)["code"], "board::put::written_once");
    personal.grant(&flags(WIP, CHANGE));
    assert_eq!(personal.bypasses().len(), 2);
}

#[expect(
    clippy::disallowed_methods,
    reason = "the fault test removes the file it put where the folder goes, which no Board command writes"
)]
#[test]
fn a_grant_whose_write_fails_after_its_question_was_filed_admits_nothing_and_a_retry_writes() {
    let personal = Personal::committing(&["bypass", "plans"]);
    // A file where the folder goes makes the grant's write fail after
    // plans.ask filed the question.
    personal.write("bypasses", "not a folder");
    let (code, failed) = personal.bypass("grant", &flags(CREDENTIAL, NOTE));
    assert_ne!(code, 0, "{failed}");
    assert_eq!(personal.questions(), 1, "the question was filed first");
    assert_eq!(personal.pending(), Vec::<String>::new());
    std::fs::remove_file(personal.board.workdir().join("bypasses")).unwrap();
    assert_eq!(personal.check(CREDENTIAL, NOTE)["admitted"], false);
    let granted = personal.grant(&flags(CREDENTIAL, NOTE));
    assert_eq!(granted["state"], "pending");
    assert_eq!(personal.bypasses().len(), 1);
}

#[test]
fn a_grant_written_before_its_pending_effect_gets_one_from_the_next_check() {
    let personal = Personal::committing(&["bypass", "plans"]);
    personal.commit_grant(
        "bypasses/orphan.json",
        &grant_record(CREDENTIAL, NOTE, "leak", &json!({})),
    );
    assert_eq!(personal.pending(), Vec::<String>::new());
    let check = personal.check(CREDENTIAL, NOTE);
    assert_eq!(check["admitted"], false, "{check}");
    let effect = check["waiting"][0]["effect"].as_str().unwrap();
    assert_eq!(personal.pending(), [effect]);
    personal.answer(effect, "approve");
    assert_eq!(personal.check(CREDENTIAL, NOTE)["admitted"], true);
}

#[test]
fn a_retry_after_the_admitted_action_died_is_admitted_again_and_check_writes_nothing() {
    let personal = Personal::committing(&["bypass"]);
    personal.grant(&flags(WIP, CHANGE));
    let before = personal.bypasses();
    assert_eq!(personal.check(WIP, CHANGE)["admitted"], true);
    assert_eq!(personal.check(WIP, CHANGE)["admitted"], true);
    assert_eq!(personal.bypasses(), before);
    assert_eq!(personal.pending(), Vec::<String>::new());
}

#[test]
fn an_uncommitted_grant_admits_nothing_and_the_same_grant_committed_admits() {
    let personal = Personal::committing(&["bypass"]);
    let record = grant_record(WIP, CHANGE, "process", &json!({}));
    personal.write("bypasses/handmade.json", &record);
    let uncommitted = personal.check(WIP, CHANGE);
    assert_eq!(uncommitted["admitted"], false, "{uncommitted}");
    let why = uncommitted["ignored"][0]["why"]
        .as_str()
        .unwrap_or_default();
    assert!(why.contains("committed"), "{uncommitted}");
    let (code, listed) = personal.bypass("list", &[]);
    assert_eq!(code, 0, "{listed}");
    let rows = &listed["data"]["output"]["grants"];
    assert_eq!(
        (&rows[0]["path"], &rows[0]["state"]),
        (&json!("/bypasses/handmade"), &json!("invalid")),
        "{listed}"
    );
    personal.commit_all();
    let committed = personal.check(WIP, CHANGE);
    assert_eq!(
        (&committed["admitted"], &committed["grant"]),
        (&json!(true), &json!("/bypasses/handmade")),
        "{committed}"
    );
}

#[test]
fn a_committed_grant_whose_fields_grant_would_not_write_admits_nothing_and_writes_no_effect() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let bad = [
        (
            WIP,
            "/changes/b0",
            "process",
            json!({"by": {"person": "owner"}}),
        ),
        (
            WIP,
            "/changes/b1",
            "process",
            json!({"by": {"session": SESSION, "person": "owner"}}),
        ),
        (
            WIP,
            "/changes/b2",
            "process",
            json!({"question": "/projects/bypass/questions/q"}),
        ),
        (
            WIP,
            "/changes/b3",
            "process",
            json!({"change": "/changes/z"}),
        ),
        (
            UNMET,
            "/changes/b4#owner-approval@r1",
            "owner",
            json!({"by": {"person": "owner"}}),
        ),
        (
            UNMET,
            "/changes/b5#owner-approval@r1",
            "owner",
            json!({"question": null}),
        ),
        (
            CREDENTIAL,
            "/notes/b6@fingerprint-1",
            "leak",
            json!({"finding": "fingerprint-2"}),
        ),
    ];
    for (at, (gate, scope, class, fields)) in bad.iter().enumerate() {
        let mut record: Value =
            serde_json::from_str(&grant_record(gate, scope, class, fields)).unwrap();
        record
            .as_object_mut()
            .unwrap()
            .retain(|_, value| !value.is_null());
        personal.commit_grant(&format!("bypasses/bad-{at}.json"), &record.to_string());
        let check = personal.check(gate, scope);
        assert_eq!(check["admitted"], false, "{fields}: {check}");
        assert!(check["ignored"][0]["why"].is_string(), "{fields}: {check}");
        assert_eq!(check["waiting"], json!([]), "{fields}: {check}");
    }
    assert_eq!(personal.pending(), Vec::<String>::new());
    let (code, listed) = personal.bypass("list", &[]);
    assert_eq!(code, 0, "{listed}");
    let rows = listed["data"]["output"]["grants"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rows.len(), bad.len(), "{listed}");
    assert!(rows.iter().all(|row| row["state"] == "invalid"), "{listed}");
    let ok = grant_record(WIP, "/changes/ok", "process", &json!({}));
    personal.commit_grant("bypasses/ok.json", &ok);
    assert_eq!(personal.check(WIP, "/changes/ok")["admitted"], true);
    let leak = grant_record(CREDENTIAL, "/notes/ok@fingerprint-1", "leak", &json!({}));
    personal.commit_grant("bypasses/leak.json", &leak);
    let waiting = personal.check(CREDENTIAL, "/notes/ok@fingerprint-1");
    assert_eq!(waiting["waiting"][0]["state"], "pending", "{waiting}");
    assert_eq!(personal.pending().len(), 1);
}

#[test]
fn a_forged_approval_leaves_its_grant_pending_and_list_still_lists_every_grant() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let process = personal.grant(&flags(WIP, CHANGE));
    let leaked = leak(&personal);
    let effect = leaked["effect"].as_str().unwrap();
    let forged = json!({
        "$type": "board/seen/v1",
        "effect": format!("/effects/answered/{effect}"),
        "answer": "approve",
        // Any text that is not the owner's signature; the lint keeps the
        // armour's header in the signing owners.
        "signature": "AAAA forged by an agent",
    });
    personal.commit_grant(&format!("effects/seen/{effect}.json"), &forged.to_string());
    let (code, listed) = personal.bypass("list", &[]);
    assert_eq!(code, 0, "{listed}");
    let rows = listed["data"]["output"]["grants"]
        .as_array()
        .unwrap()
        .clone();
    let state = |path: &Value| {
        let row = rows.iter().find(|row| &row["path"] == path).unwrap();
        (row["state"].clone(), row["why"].is_string())
    };
    assert_eq!(
        state(&process["path"]),
        (json!("active"), false),
        "{listed}"
    );
    assert_eq!(state(&leaked["path"]), (json!("pending"), true), "{listed}");
    let check = personal.check(CREDENTIAL, NOTE);
    assert_eq!(check["admitted"], false, "{check}");
    assert_eq!(check["waiting"][0]["state"], "pending", "{check}");
    assert_eq!(personal.check(WIP, CHANGE)["admitted"], true);
}

#[test]
fn a_signed_leak_grant_admits_only_the_finding_its_scope_pins() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let granted = leak(&personal);
    personal.answer(granted["effect"].as_str().unwrap(), "approve");
    let other = personal.check(CREDENTIAL, "/notes/today@fingerprint-2");
    assert_eq!(other["admitted"], false, "{other}");
    let pinned = personal.check(CREDENTIAL, NOTE);
    assert_eq!(pinned["admitted"], true, "{pinned}");
}

#[test]
fn grant_refuses_a_finding_that_is_not_the_scopes_pin_and_records_the_pin_as_the_finding() {
    let personal = Personal::committing(&["bypass", "plans"]);
    let mut differs = input(CREDENTIAL, NOTE);
    differs["finding"] = json!("fingerprint-2");
    let (code, refused) = personal.grant_json(&differs);
    assert_ne!(code, 0);
    assert_eq!(
        refused["code"], "bypass::grant::finding_differs",
        "{refused}"
    );
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let granted = personal.granted(&input(CREDENTIAL, NOTE));
    let record = personal.record(granted["path"].as_str().unwrap()).unwrap();
    assert_eq!(record["finding"], "fingerprint-1");
}

#[test]
fn grant_refuses_a_change_that_is_not_the_scopes_and_records_the_scopes_change() {
    let personal = Personal::committing(&["bypass"]);
    let scope = "/changes/a#tasks";
    let mut differs = input(UNMET, scope);
    differs["change"] = json!("/changes/z");
    let (code, refused) = personal.grant_json(&differs);
    assert_ne!(code, 0);
    assert_eq!(
        refused["code"], "bypass::grant::change_differs",
        "{refused}"
    );
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let mut same = input(UNMET, scope);
    same["change"] = json!(CHANGE);
    personal.granted(&same);
    let granted = personal.granted(&input(UNMET, scope));
    let record = personal.record(granted["path"].as_str().unwrap()).unwrap();
    assert_eq!(record["change"], CHANGE);
}

#[test]
fn grant_refuses_a_board_session_that_is_not_the_host_session_and_records_the_host_session() {
    let personal = Personal::committing(&["bypass"]);
    let host = ("CLAUDE_CODE_HOST_SESSION_ID", SESSION);
    let (code, refused) = personal.call_bypass_with(
        "grant",
        &flags(WIP, CHANGE),
        &[("BOARD_SESSION", "local_ffff"), host],
        "",
    );
    assert_ne!(code, 0);
    assert_eq!(
        refused["code"], "bypass::grant::session_differs",
        "{refused}"
    );
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let (code, granted) = personal.call_bypass_with(
        "grant",
        &flags(WIP, CHANGE),
        &[("BOARD_SESSION", SESSION), host],
        "",
    );
    assert_eq!(code, 0, "{granted}");
    let path = granted["data"]["output"]["path"].as_str().unwrap();
    let record = personal.record(path).unwrap();
    assert_eq!(
        (&record["by"], record.get("claimed")),
        (&json!({"session": SESSION}), None)
    );
}

#[test]
fn a_process_grant_on_a_board_that_does_not_commit_says_so_and_admits_once_committed() {
    let personal = Personal::enabling(&["bypass"]);
    let granted = personal.grant(&flags(WIP, CHANGE));
    assert_eq!(granted["state"], "uncommitted", "{granted}");
    assert!(
        granted["next"].as_str().unwrap().contains("commit"),
        "{granted}"
    );
    assert_eq!(personal.check(WIP, CHANGE)["admitted"], false);
    personal.commit_all();
    assert_eq!(personal.check(WIP, CHANGE)["admitted"], true);
}
