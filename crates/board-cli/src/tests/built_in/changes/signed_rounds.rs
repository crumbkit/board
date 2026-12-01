//! Signed approval rounds are a setting of each board, off by default. On a
//! board that is off, the owner checks count a labelled answer as they did
//! before signed rounds, and `changes round` asks nothing; on a board that
//! is on, only a signed round counts. `changes signed-rounds --state`
//! switches the setting only with the owner's approval, which the test
//! signer gives in place of Touch ID, and rewriting, removing or replaying
//! the record leaves an approved `on` in force. Each refusal has an
//! admitted twin.

use super::approve::{ANSWER, answered, approval, asked_off, called};
use super::phases::decision;
use super::*;

const APPROVE: &str = "Approve /changes/t as planned in /changes/t/plans/1.";

/// `changes.signed-rounds` with `flags`: its output.
fn switch(personal: &Personal, flags: &[&str]) -> Value {
    let (code, document) = called(personal, "changes.signed-rounds", flags);
    assert_eq!(code, 0, "{document}");
    document["data"]["output"].clone()
}

/// The board's state as `changes signed-rounds` says it.
fn state(personal: &Personal) -> String {
    switch(personal, &[])["state"].as_str().unwrap().to_owned()
}

/// Asks the owner for `wanted` and approves it as the owner, then reruns
/// the command, which writes the record.
fn approved(personal: &Personal, wanted: &str) -> Value {
    let asked = switch(personal, &["--state", wanted]);
    assert_eq!(asked["answer"], "asked", "{asked}");
    assert_eq!(asked["wrote"], false, "{asked}");
    personal.answer(asked["effect"].as_str().unwrap(), "approve");
    let rerun = switch(personal, &["--state", wanted]);
    assert_eq!(rerun["effect"], asked["effect"], "{rerun}");
    rerun
}

#[test]
fn a_labelled_answer_passes_owner_approval_on_an_off_board_and_stays_missing_once_it_is_on() {
    for label in [["--written_by", "plans/pane-answer"], ["--person", "pat"]] {
        let personal = asked_off(APPROVE);
        answered(&personal, &label);
        assert_eq!(approval(&personal).0, "pass", "{label:?}");
        personal.rounds_on();
        let (status, detail) = approval(&personal);
        assert_eq!(status, "missing", "{label:?}");
        assert!(
            detail.contains("signed rounds are on in this board"),
            "{detail}"
        );
    }
}

#[test]
fn an_unlabelled_answer_stays_missing_on_an_off_board_and_the_detail_and_remedy_say_it_is_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &[]);
    let (code, document) = called(&personal, "changes.next", &["--path", "/changes/t"]);
    assert_eq!(code, 0, "{document}");
    let gate = document["data"]["output"]["gate"]
        .as_array()
        .unwrap()
        .clone();
    let check = gate
        .iter()
        .find(|each| each["check"] == "owner-approval")
        .unwrap();
    assert_eq!(check["status"], "missing", "{check}");
    let detail = check["detail"].as_str().unwrap();
    assert!(
        detail.contains("signed rounds are off in this board"),
        "{detail}"
    );
    let remedy = check["remedy"].as_str().unwrap();
    assert!(
        remedy.contains("Signed rounds are off in this board"),
        "{remedy}"
    );
}

#[test]
fn round_asks_nothing_for_a_record_on_an_off_board_and_asks_once_the_board_is_on() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let (code, off) = called(&personal, "changes.round", &["--records", ANSWER]);
    assert_eq!(code, 0, "{off}");
    let output = &off["data"]["output"];
    assert_eq!(output["not_required"], json!([ANSWER]), "{output}");
    assert!(output.get("effect").is_none(), "{output}");
    assert_eq!(personal.pending(), Vec::<String>::new());
    let (_, unsigned) = called(&personal, "changes.round", &["--unsigned", "true"]);
    assert_eq!(
        unsigned["data"]["output"]["unsigned"],
        json!([]),
        "{unsigned}"
    );
    personal.rounds_on();
    let (code, on) = called(&personal, "changes.round", &["--records", ANSWER]);
    assert_eq!(code, 0, "{on}");
    assert_eq!(on["data"]["output"]["state"], "asked", "{on}");
    assert_eq!(personal.pending().len(), 1);
}

#[test]
fn turning_on_needs_the_owners_approval_and_writes_the_record_only_after_it() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "off", "{said}");
    let asked = switch(&personal, &["--state", "on"]);
    assert_eq!(
        (&asked["answer"], &asked["wrote"]),
        (&json!("asked"), &json!(false))
    );
    assert_eq!(asked["state"], "off", "{asked}");
    assert!(personal.record("/settings/signed-rounds").is_none());
    assert_eq!(approval(&personal).0, "pass");
    let rerun = approved(&personal, "on");
    assert_eq!(
        (&rerun["state"], &rerun["wrote"]),
        (&json!("on"), &json!(true))
    );
    assert_eq!(
        personal.record("/settings/signed-rounds").unwrap()["state"],
        "on"
    );
    assert_eq!(approval(&personal).0, "missing");
}

#[test]
fn removing_or_rewriting_the_record_leaves_an_approved_on_and_a_newer_approved_off_turns_it_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    approved(&personal, "on");
    let signed_on = personal.record("/settings/signed-rounds").unwrap();
    let file = "settings/signed-rounds.json";
    personal.board.write(file, Item::Deleted);
    assert_eq!(state(&personal), "on");
    assert_eq!(approval(&personal).0, "missing");
    let mut rewritten = signed_on.clone();
    rewritten["state"] = json!("off");
    personal.write("settings/signed-rounds.json", &rewritten.to_string());
    assert_eq!(state(&personal), "on");
    assert_eq!(approval(&personal).0, "missing");
    let off = approved(&personal, "off");
    assert_eq!(
        (&off["state"], &off["wrote"]),
        (&json!("off"), &json!(true))
    );
    assert_eq!(approval(&personal).0, "pass");
    // Replaying the signed `on` record makes the board stricter again.
    personal.write("settings/signed-rounds.json", &signed_on.to_string());
    assert_eq!(state(&personal), "on");
    personal.board.write(file, Item::Deleted);
    assert_eq!(state(&personal), "off");
}

#[test]
fn a_refused_switch_leaves_the_state_and_a_rerun_asks_again() {
    let personal = asked_off(APPROVE);
    let asked = switch(&personal, &["--state", "on"]);
    personal.answer(asked["effect"].as_str().unwrap(), "refuse");
    assert_eq!(state(&personal), "off");
    let again = switch(&personal, &["--state", "on"]);
    assert_eq!(again["answer"], "asked", "{again}");
    assert_ne!(again["effect"], asked["effect"], "{again}");
}

#[test]
fn an_unreadable_record_reads_on_and_a_readable_off_record_reads_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let bad = json!({"$type": "changes/signed-rounds/v1", "state": "maybe", "set": "x"});
    personal.write("settings/signed-rounds.json", &bad.to_string());
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "on", "{said}");
    let why = said["why"].as_str().unwrap();
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    let (status, detail) = approval(&personal);
    assert_eq!(status, "missing");
    assert!(
        detail.contains("changes::signed_rounds::unreadable"),
        "{detail}"
    );
    let off = json!({
        "$type": "changes/signed-rounds/v1", "state": "off", "set": "2026-11-30T00:00:00Z",
    });
    personal.write("settings/signed-rounds.json", &off.to_string());
    assert_eq!(state(&personal), "off");
    assert_eq!(approval(&personal).0, "pass");
}

/// The status and detail of the change's owner-approval check when `board`
/// runs with the known boards file and home `elsewhere`.
fn approval_elsewhere(
    personal: &Personal,
    elsewhere: (Option<PathBuf>, Option<PathBuf>),
) -> (String, String) {
    let arguments = ["--json", "call", "changes.next", "--path", "/changes/t"];
    let ran = personal.run_elsewhere(elsewhere, &arguments);
    let document = json(&ran);
    assert_eq!(ran.code, 0, "{document}");
    let gate = document["data"]["output"]["gate"].as_array().unwrap();
    let check = (gate.iter())
        .find(|each| each["check"] == "owner-approval")
        .unwrap();
    let field = |name: &str| check[name].as_str().unwrap().to_owned();
    (field("status"), field("detail"))
}

/// The board's state and why when `board` runs with the known boards file
/// and home `elsewhere`.
fn state_elsewhere(
    personal: &Personal,
    elsewhere: (Option<PathBuf>, Option<PathBuf>),
) -> (String, String) {
    let ran = personal.run_elsewhere(elsewhere, &["--json", "call", "changes.signed-rounds"]);
    let document = json(&ran);
    assert_eq!(ran.code, 0, "{document}");
    let output = &document["data"]["output"];
    let field = |name: &str| output[name].as_str().unwrap().to_owned();
    (field("state"), field("why"))
}

/// Both security reviews' high finding: an approved `on` whose record an
/// agent removed stays on when the run reads a known boards file and home
/// in an empty folder, as a caller who points `XDG_CONFIG_HOME` and `HOME`
/// there runs it, because the owner's approvals are found through the
/// known boards file in the owner's passwd home. The twin: the run with
/// the owner's own known boards file reads on through the approval.
#[test]
fn an_approved_on_stays_on_when_the_run_reads_known_boards_in_an_empty_folder() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    approved(&personal, "on");
    personal
        .board
        .write("settings/signed-rounds.json", Item::Deleted);
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "on", "{said}");
    let why = said["why"].as_str().unwrap();
    assert!(why.contains("the owner's newest approval"), "{why}");
    assert!(!why.contains("changes::signed_rounds::unreadable"), "{why}");
    assert_eq!(approval(&personal).0, "missing");
    let empty = tempfile::tempdir().unwrap();
    let elsewhere = || {
        let folder = empty.path().to_path_buf();
        (Some(folder.join("board/config.json")), Some(folder))
    };
    let (state, why) = state_elsewhere(&personal, elsewhere());
    assert_eq!(state, "on", "{why}");
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    let (status, detail) = approval_elsewhere(&personal, elsewhere());
    assert_eq!(status, "missing", "{detail}");
    assert!(
        detail.contains("changes::signed_rounds::unreadable"),
        "{detail}"
    );
}

/// A known boards file that names no personal board, for the run or in the
/// owner's home, reads on, since Board cannot read the owner's approvals.
/// The twin: with both naming the personal board and no approval, the board
/// is off and a labelled answer passes.
#[test]
fn a_known_boards_file_that_names_no_personal_board_reads_on_and_one_that_names_it_reads_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    assert_eq!(state(&personal), "off");
    assert_eq!(approval(&personal).0, "pass");
    let other = Scenario::new();
    other.write("board/config.json", Item::File(r#"{"boards": []}"#));
    let elsewhere = || (Some(other.workdir().join("board/config.json")), None);
    let (state_there, why) = state_elsewhere(&personal, elsewhere());
    assert_eq!(state_there, "on", "{why}");
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    assert_eq!(approval_elsewhere(&personal, elsewhere()).0, "missing");
    personal.signer.write("config.json", Item::File("{}"));
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "on", "{said}");
    let why = said["why"].as_str().unwrap();
    assert!(why.contains("owner's known boards file"), "{why}");
    assert_eq!(approval(&personal).0, "missing");
}

/// Both security reviews' medium finding: an approved `on` that Board can
/// no longer confirm, because the allowed signers file now lists another
/// key, keeps the board on although its record is gone. The twin: with
/// the key restored, a newer approved `off` turns the board off.
#[test]
fn an_on_board_cannot_confirm_reads_on_and_a_newer_confirmed_off_turns_it_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    approved(&personal, "on");
    let file = "settings/signed-rounds.json";
    personal.board.write(file, Item::Deleted);
    let kept = std::fs::read_to_string(personal.signer.allowed()).unwrap();
    let other = Signer::new();
    let replaced = std::fs::read_to_string(other.allowed()).unwrap();
    personal
        .signer
        .write("allowed_signers", Item::File(&replaced));
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "on", "{said}");
    let why = said["why"].as_str().unwrap();
    assert!(why.contains("of on could not be confirmed"), "{why}");
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    assert_eq!(approval(&personal).0, "missing");
    personal.signer.write("allowed_signers", Item::File(&kept));
    approved(&personal, "off");
    personal.board.write(file, Item::Deleted);
    assert_eq!(state(&personal), "off");
    assert_eq!(approval(&personal).0, "pass");
}

/// A Changes board named as the owner's personal board, off because nothing
/// turned it on, holding /changes/t in build at [`HEAD`] with a full run
/// missing, and the owner's labelled answer to a question of `version`
/// whose chosen option's text names `/changes/t#suite-run`.
fn waiving(version: &str) -> Changes {
    let board = Changes::new();
    board.own();
    for kind in ["question", "answer"] {
        board.write(
            &format!(".board/types/plans/{kind}/{version}.schema.json"),
            r#"{"type": "object"}"#,
        );
    }
    let question = json!({
        "$type": format!("plans/question/{version}"), "question": "Waive the run?",
        "blocks": "/changes/t", "by": {"session": "s"}, "asked": "2026-11-01T10:00:00Z",
        "status": "open",
        "options": [
            {"id": "waive", "text": "Waive /changes/t#suite-run"},
            {"id": "keep", "text": "Keep the run."},
        ],
    });
    board.write("questions/w.json", &question.to_string());
    let answer = json!({
        "$type": format!("plans/answer/{version}"), "question": "/questions/w", "choice": "waive",
        "words": "Waive it.", "answered": "2026-11-01T10:01:00Z",
        "written_by": "plans/pane-answer",
    });
    board.write("answers/w.json", &answer.to_string());
    board.change_at(
        "changes/t.json",
        "build",
        &json!({"head": HEAD, "plan": "/changes/t/plan.md",
                "records": ["/questions/w", "/answers/w"]}),
    );
    board.write("changes/t/plan.md", PLAN);
    board
}

/// The status of the check `id` that `next` shows for /changes/t.
fn check_status(board: &Changes, id: &str) -> Value {
    let next = board.call("next", &json!({"path": "/changes/t"}));
    let gate = next["gate"].as_array().unwrap();
    let check = gate.iter().find(|each| each["check"] == id).unwrap();
    check["status"].clone()
}

/// Review B's medium finding: on a board that is off, the owner's labelled
/// answer to a `plans/question/v1` whose option text names a waivable
/// check waives nothing, as the owner chose that only typed questions
/// count. The twin: the same answer to a `plans/question/v2` waives it.
#[test]
fn on_an_off_board_a_labelled_answer_to_a_v2_question_waives_a_check_and_one_to_a_v1_question_does_not()
 {
    let typed = waiving("v2");
    assert_eq!(check_status(&typed, "suite-run"), "pass");
    let older = waiving("v1");
    assert_eq!(check_status(&older, "suite-run"), "missing");
}

/// Review B's low finding: on a board that is off, the data-signed check
/// passes with the owner's labelled decision that signs off the data
/// understanding check, and stays missing once the board is on.
#[test]
fn on_an_off_board_a_labelled_decision_passes_data_signed_and_once_it_is_on_it_does_not() {
    let board = Changes::new();
    board.own();
    let understood = "/changes/t/understanding/data";
    board.write(
        "changes/t/understanding/data.json",
        &typed(
            "changes/understanding/v1",
            &json!({"change": "/changes/t", "subject": "data",
                    "questions": [{"question": "Q?", "answer": "A.", "design": "A."}]}),
        ),
    );
    board.write(
        "decisions/data.json",
        &decision(&json!({"refs": ["/changes/t"], "decides": understood})),
    );
    board.change_at(
        "changes/t.json",
        "plan",
        &json!({"plan": "/changes/t/plan.md", "route": "owner",
                "records": [understood, "/decisions/data"]}),
    );
    let mut plan = board.read("changes/t/plans/1.json");
    plan["answers"] = json!({"ux": "none", "data": "stored", "lifecycle": "none"});
    board.write("changes/t/plans/1.json", &plan.to_string());
    board.write("changes/t/plan.md", PLAN);
    assert_eq!(check_status(&board, "data-signed"), "pass");
    board.rounds_on();
    assert_eq!(check_status(&board, "data-signed"), "missing");
}

/// Puts `record` at `path` in the personal board with a plain `board put`,
/// as any agent may.
fn put(personal: &Personal, path: &str, record: &Value) {
    let ran = personal.run_in(
        personal.board.workdir(),
        &["put", path],
        &record.to_string(),
    );
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
}

/// Review a2's high finding: removing the record and linking `/settings` to
/// another folder, three plain Board writes, moves where
/// `/settings/signed-rounds` lands, so Board neither confirms nor refuses
/// the owner's answered `on`; the board reads on with the unreadable code.
/// The twin: the same writes with no approval leave the board off.
#[test]
fn linking_settings_elsewhere_leaves_an_approved_on_board_on_and_a_board_with_no_approval_off() {
    for approve in [true, false] {
        let personal = asked_off(APPROVE);
        answered(&personal, &["--written_by", "plans/pane-answer"]);
        if approve {
            approved(&personal, "on");
        }
        if approve {
            let removed = personal.run(&["rm", "/settings/signed-rounds"]);
            assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
        }
        let elsewhere = json!({
            "$type": "changes/signed-rounds/v1", "state": "off", "set": "2026-11-30T00:00:00Z",
        });
        put(&personal, "/elsewhere/x", &elsewhere);
        put(
            &personal,
            "/settings",
            &json!({"$type": "board/mount/v1", "path": "/elsewhere"}),
        );
        let said = switch(&personal, &[]);
        if approve {
            assert_eq!(said["state"], "on", "{said}");
            let why = said["why"].as_str().unwrap();
            assert!(why.contains("neither confirms nor refuses"), "{why}");
            assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
            assert_eq!(approval(&personal).0, "missing");
        } else {
            assert_eq!(said["state"], "off", "{said}");
            assert_eq!(approval(&personal).0, "pass");
        }
    }
}

/// Reviews a2 and b2's low finding: one unknown field in the owner's
/// answered approval of `on` makes it unparsable, so the board reads on
/// with the unreadable code rather than off. The twin: the same file edited
/// to name another board's root, a directory that exists, is not this
/// board's, and the board is off. A root that cannot be found may be this
/// board, so it reads on.
#[test]
fn an_unparsable_answered_approval_naming_this_board_reads_on_and_one_naming_another_does_not() {
    let another = uncommitted();
    let elsewhere = another.workdir().display().to_string();
    for (field, value) in [
        ("extra", json!(1)),
        ("board", json!("/no/such/board")),
        ("board", json!(elsewhere)),
    ] {
        let personal = asked_off(APPROVE);
        answered(&personal, &["--written_by", "plans/pane-answer"]);
        let effect = approved(&personal, "on")["effect"]
            .as_str()
            .unwrap()
            .to_owned();
        personal
            .board
            .write("settings/signed-rounds.json", Item::Deleted);
        let file = format!("effects/answered/{effect}.json");
        let mut body: Value = serde_json::from_str(
            &std::fs::read_to_string(personal.board.workdir().join(&file)).unwrap(),
        )
        .unwrap();
        body[field] = value.clone();
        personal.write(&file, &body.to_string());
        let said = switch(&personal, &[]);
        if value == json!("/no/such/board") {
            assert_eq!(said["state"], "on", "{said}");
            let why = said["why"].as_str().unwrap();
            assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
        } else if field == "extra" {
            assert_eq!(said["state"], "on", "{said}");
            let why = said["why"].as_str().unwrap();
            assert!(why.contains("Board cannot read it"), "{why}");
            assert!(why.contains("is not a valid board/effect/v1"), "{why}");
            assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
            assert_eq!(approval(&personal).0, "missing");
        } else {
            assert_eq!(said["state"], "off", "{said}");
            assert_eq!(approval(&personal).0, "pass");
        }
    }
}

/// Reviews a2 and b2's low finding: a run whose known boards file names
/// another real personal board than the owner's file reads on, and the
/// owner-approval check stays missing. The twin: the run with the owner's
/// file reads off and passes.
#[test]
fn a_run_naming_another_real_personal_board_reads_on_and_one_naming_the_owners_reads_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    assert_eq!(state(&personal), "off");
    assert_eq!(approval(&personal).0, "pass");
    let other = uncommitted();
    let xdg = Scenario::new();
    let known = json!({"personal": other.path()}).to_string();
    xdg.write("board/config.json", Item::File(&known));
    let elsewhere = || (Some(xdg.workdir().join("board/config.json")), None);
    let (state_there, why) = state_elsewhere(&personal, elsewhere());
    assert_eq!(state_there, "on", "{why}");
    assert!(why.contains("is not"), "{why}");
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    assert_eq!(approval_elsewhere(&personal, elsewhere()).0, "missing");
}

/// The JSON at `file` in the personal board's working tree.
fn json_file(personal: &Personal, file: &str) -> Value {
    let text = std::fs::read_to_string(personal.board.workdir().join(file)).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// An approved `on` board whose record an agent removed: its effect id.
fn approved_then_removed(personal: &Personal) -> String {
    answered(personal, &["--written_by", "plans/pane-answer"]);
    let effect = approved(personal, "on")["effect"]
        .as_str()
        .unwrap()
        .to_owned();
    personal
        .board
        .write("settings/signed-rounds.json", Item::Deleted);
    effect
}

/// Review a3's high finding: on macOS the Data volume's firmlink gives the
/// board a second path, which canonicalizing keeps. A run started under it
/// still finds the owner's approved `on`, because Board matches the
/// effect's board by device and inode, and reads on with the unreadable
/// code. The twin: the run under the usual path reads on through the
/// approval.
#[cfg(target_os = "macos")]
#[test]
fn an_approved_on_board_run_through_the_data_firmlink_reads_on_as_through_its_usual_path() {
    let personal = asked_off(APPROVE);
    approved_then_removed(&personal);
    let usual = personal.board.workdir().canonicalize().unwrap();
    let firmlink = Path::new("/System/Volumes/Data").join(usual.strip_prefix("/").unwrap());
    assert!(firmlink.is_dir(), "{}", firmlink.display());
    let called_in = |directory: &Path, arguments: &[&str]| {
        let ran = personal.run_in(directory, arguments, "");
        let document = json(&ran);
        assert_eq!(ran.code, 0, "{document}");
        document["data"]["output"].clone()
    };
    let there = called_in(&firmlink, &["--json", "call", "changes.signed-rounds"]);
    assert_eq!(there["state"], "on", "{there}");
    let why = there["why"].as_str().unwrap();
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    let next = called_in(
        &firmlink,
        &["--json", "call", "changes.next", "--path", "/changes/t"],
    );
    let gate = next["gate"].as_array().unwrap();
    let check = (gate.iter())
        .find(|each| each["check"] == "owner-approval")
        .unwrap();
    assert_eq!(check["status"], "missing", "{check}");
    let here = called_in(&usual, &["--json", "call", "changes.signed-rounds"]);
    assert_eq!(here["state"], "on", "{here}");
    let why = here["why"].as_str().unwrap();
    assert!(why.contains("the owner's newest approval"), "{why}");
    assert!(!why.contains("changes::signed_rounds::unreadable"), "{why}");
}

/// Review b3's low finding: the owner's answered approval of `on` kept
/// under a file name that is not its id parses as no effect of this
/// plugin, though it is not degraded, so the board reads on. The twin: the
/// same file under its own id reads on through the approval.
#[test]
fn an_answered_approval_kept_under_another_id_reads_on_with_the_unreadable_code() {
    let personal = asked_off(APPROVE);
    let effect = approved_then_removed(&personal);
    let said = switch(&personal, &[]);
    let why = said["why"].as_str().unwrap();
    assert!(!why.contains("changes::signed_rounds::unreadable"), "{why}");
    let body = json_file(&personal, &format!("effects/answered/{effect}.json"));
    personal
        .board
        .write(&format!("effects/answered/{effect}.json"), Item::Deleted);
    let other = format!("{}0", &effect[..effect.len() - 1]);
    let other = if other == effect {
        format!("{}1", &effect[..effect.len() - 1])
    } else {
        other
    };
    personal.write(&format!("effects/answered/{other}.json"), &body.to_string());
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "on", "{said}");
    let why = said["why"].as_str().unwrap();
    assert!(why.contains("does not parse"), "{why}");
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    assert_eq!(approval(&personal).0, "missing");
}

/// Review b3's medium finding, a stated limit: rewriting the owner's seen
/// record of an approved `on` to a refusal, a plain file edit in the
/// personal board, makes the approval count as refused, so the board reads
/// off. The twin: the unedited seen record keeps the board on.
#[test]
fn a_seen_record_rewritten_to_a_refusal_drops_the_approval_and_the_unedited_one_keeps_it() {
    let personal = asked_off(APPROVE);
    let effect = approved_then_removed(&personal);
    assert_eq!(state(&personal), "on");
    assert_eq!(approval(&personal).0, "missing");
    let file = format!("effects/seen/{effect}.json");
    let mut seen = json_file(&personal, &file);
    seen["answer"] = json!("refuse");
    seen.as_object_mut().unwrap().remove("signature");
    personal.write(&file, &seen.to_string());
    assert_eq!(state(&personal), "off");
    assert_eq!(approval(&personal).0, "pass");
}

/// Review b3's low finding: with a link at `/settings`, the setting would
/// land elsewhere, so `--state` refuses before it asks the owner. The twin:
/// without the link it asks.
#[test]
fn turning_on_refuses_while_settings_is_a_link_and_asks_once_it_is_gone() {
    let personal = asked_off(APPROVE);
    let record = json!({
        "$type": "changes/signed-rounds/v1", "state": "off", "set": "2026-11-30T00:00:00Z",
    });
    put(&personal, "/elsewhere/x", &record);
    put(
        &personal,
        "/settings",
        &json!({"$type": "board/mount/v1", "path": "/elsewhere"}),
    );
    let (code, refused) = called(&personal, "changes.signed-rounds", &["--state", "on"]);
    assert_ne!(code, 0, "{refused}");
    assert_eq!(
        refused["code"], "changes::signed_rounds::moved",
        "{refused}"
    );
    assert_eq!(personal.pending(), Vec::<String>::new());
    let removed = personal.run(&["rm", "/settings"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    let asked = switch(&personal, &["--state", "on"]);
    assert_eq!(asked["answer"], "asked", "{asked}");
}

/// Review a4's medium finding: the owner's answered approval of `on` cut
/// short, wrapped in merge conflict markers, edited to another `op` and
/// left degraded, or given another `$type`, and review a5's low finding: the
/// file replaced by a valid record of another type. None is an effect Board
/// can read, so the board reads on with the unreadable code. The twin: the
/// intact approval, beside an unrelated answered effect, reads on through
/// the approval with no unreadable code.
#[test]
fn a_broken_answered_approval_reads_on_with_the_unreadable_code_and_the_intact_one_as_before() {
    for damage in [
        "truncated",
        "conflict",
        "degraded",
        "retyped",
        "replaced",
        "intact",
    ] {
        let personal = asked_off(APPROVE);
        let effect = approved_then_removed(&personal);
        let refused = switch(&personal, &["--state", "off"]);
        personal.answer(refused["effect"].as_str().unwrap(), "refuse");
        let file = format!("effects/answered/{effect}.json");
        let mut body = json_file(&personal, &file);
        let text = body.to_string();
        let damaged = match damage {
            "truncated" => Some(text[..text.len() / 2].to_owned()),
            "conflict" => Some(format!(
                "<<<<<<< ours\n{text}\n=======\n{{}}\n>>>>>>> theirs\n"
            )),
            "degraded" => {
                body["op"] = json!("other.op");
                body["extra"] = json!(1);
                Some(body.to_string())
            }
            "retyped" => {
                body["$type"] = json!("other/thing/v1");
                Some(body.to_string())
            }
            "replaced" => Some(
                json!({
                    "$type": "changes/signed-rounds/v1", "state": "off",
                    "set": "2026-11-30T00:00:00Z",
                })
                .to_string(),
            ),
            _ => None,
        };
        if let Some(damaged) = damaged {
            personal.write(&file, &damaged);
        }
        let said = switch(&personal, &[]);
        assert_eq!(said["state"], "on", "{damage}: {said}");
        let why = said["why"].as_str().unwrap();
        if damage == "intact" {
            assert!(why.contains("the owner's newest approval"), "{why}");
            assert!(!why.contains("changes::signed_rounds::unreadable"), "{why}");
        } else {
            assert!(
                why.contains("not an effect Board can read"),
                "{damage}: {why}"
            );
            assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
        }
        assert_eq!(approval(&personal).0, "missing");
    }
}

/// Review b4's low finding: with the record's own file a symbolic link to a
/// record elsewhere in the board, the setting would land at the link's
/// target, so `--state` refuses before it asks the owner. The twin: the
/// same record kept as a plain file is asked for.
#[test]
fn turning_on_refuses_while_the_records_file_is_a_symbolic_link_and_asks_once_it_is_a_file() {
    for link in [true, false] {
        let personal = asked_off(APPROVE);
        let record = json!({
            "$type": "changes/signed-rounds/v1", "state": "off", "set": "2026-11-30T00:00:00Z",
        });
        personal.write("elsewhere/x.json", &record.to_string());
        if link {
            personal.board.write(
                "settings/signed-rounds.json",
                Item::Symlink("../elsewhere/x.json"),
            );
        } else {
            personal.write("settings/signed-rounds.json", &record.to_string());
        }
        let (code, said) = called(&personal, "changes.signed-rounds", &["--state", "on"]);
        if link {
            assert_ne!(code, 0, "{said}");
            assert_eq!(said["code"], "changes::signed_rounds::moved", "{said}");
            assert_eq!(personal.pending(), Vec::<String>::new());
        } else {
            assert_eq!(code, 0, "{said}");
            assert_eq!(said["data"]["output"]["answer"], "asked", "{said}");
        }
    }
}

/// Review b4's test gap: a mount record at `/settings/signed-rounds` itself
/// would send the setting elsewhere, so `--state` refuses before it asks.
/// The twin: once the mount is removed it asks.
#[test]
fn turning_on_refuses_while_the_setting_itself_is_a_link_and_asks_once_it_is_gone() {
    let personal = asked_off(APPROVE);
    let record = json!({
        "$type": "changes/signed-rounds/v1", "state": "off", "set": "2026-11-30T00:00:00Z",
    });
    put(&personal, "/elsewhere/x", &record);
    put(
        &personal,
        "/settings/signed-rounds",
        &json!({"$type": "board/mount/v1", "path": "/elsewhere/x"}),
    );
    let (code, refused) = called(&personal, "changes.signed-rounds", &["--state", "on"]);
    assert_ne!(code, 0, "{refused}");
    assert_eq!(
        refused["code"], "changes::signed_rounds::moved",
        "{refused}"
    );
    assert_eq!(personal.pending(), Vec::<String>::new());
    let removed = personal.run(&["rm", "/settings/signed-rounds"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    let asked = switch(&personal, &["--state", "on"]);
    assert_eq!(asked["answer"], "asked", "{asked}");
}

/// How the forged-cache test edits Board's index cache.
#[derive(Clone, Copy, Debug)]
enum Forge {
    /// The cached body of the owner's answered approval gets another `op`.
    Body,
    /// The answered approval's worktree row names another file's blob.
    Row,
}

/// The 40 hex digits right after the first `prefix` in `bytes`, and where
/// they start, as a worktree row of Board's index stores a file's path, its
/// logical path and then its blob.
fn blob_after(bytes: &[u8], prefix: &[u8]) -> Option<(usize, Vec<u8>)> {
    let start = bytes
        .windows(prefix.len())
        .position(|each| each == prefix)?
        + prefix.len();
    let blob = bytes.get(start..start + 40)?;
    blob.iter()
        .all(u8::is_ascii_hexdigit)
        .then(|| (start, blob.to_vec()))
}

/// Edits, byte for byte, every index the personal board's runs keep in its
/// cache folder, as an agent that points `XDG_CACHE_HOME` at a folder it
/// owns can. SQLite keeps no checksum of a page, so a same-length edit is
/// read back as stored. Board closes the index after each run, so the WAL
/// is already folded into the file.
#[expect(
    clippy::disallowed_methods,
    reason = "the test edits Board's index cache as an agent could"
)]
fn forge_cache(personal: &Personal, effect: &str, forge: Forge) {
    let mut forged = 0;
    for folder in std::fs::read_dir(personal.cache.path().join("board")).unwrap() {
        let folder = folder.unwrap().path();
        if !folder.is_dir() {
            continue;
        }
        for file in std::fs::read_dir(folder).unwrap() {
            let file = file.unwrap().path();
            if file
                .extension()
                .is_none_or(|extension| extension != "sqlite")
            {
                continue;
            }
            let mut bytes = std::fs::read(&file).unwrap();
            match forge {
                Forge::Body => {
                    let (from, to) = (b"changes.signed-rounds", b"changes.signed-roundz");
                    while let Some(at) = bytes.windows(from.len()).position(|each| each == from) {
                        bytes[at..at + to.len()].copy_from_slice(to);
                        forged += 1;
                    }
                }
                Forge::Row => {
                    let row = format!("effects/answered/{effect}.json/effects/answered/{effect}");
                    let (at, _) = blob_after(&bytes, row.as_bytes()).unwrap();
                    let (_, other) = blob_after(&bytes, b"changes/t.json/changes/t").unwrap();
                    bytes[at..at + 40].copy_from_slice(&other);
                    forged += 1;
                }
            }
            std::fs::write(&file, bytes).unwrap();
        }
    }
    assert!(
        forged > 0,
        "{forge:?} found nothing to edit in the cache folder"
    );
}

/// Reviews a5 and b5's high finding: the owner's approvals are read from
/// the personal board's files, not from Board's index, which lives in the
/// run's cache folder. With the cached body of the owner's answered
/// approval of `on` given another `op`, or the effect's index row pointed at
/// another file's contents, an approved board still reads on through the
/// approval. The twin: the unedited cache reads the same.
#[test]
fn a_forged_index_cache_leaves_an_approved_on_board_on_as_the_unedited_cache_does() {
    for forge in [Some(Forge::Body), Some(Forge::Row), None] {
        let personal = asked_off(APPROVE);
        let effect = approved_then_removed(&personal);
        assert_eq!(state(&personal), "on");
        if let Some(forge) = forge {
            forge_cache(&personal, &effect, forge);
        }
        let said = switch(&personal, &[]);
        assert_eq!(said["state"], "on", "{forge:?}: {said}");
        let why = said["why"].as_str().unwrap();
        assert!(why.contains("the owner's newest approval"), "{why}");
        assert!(!why.contains("changes::signed_rounds::unreadable"), "{why}");
        assert_eq!(approval(&personal).0, "missing");
    }
}

/// Reviews a4, a5 and b5's test gap: the owner's answered approval of `on`
/// for another board, which parses and names that board, keeps every board
/// read through the personal board on with the unreadable code once that
/// board is deleted, because it may be this one. The twin: while the other
/// board exists, this board reads off.
#[test]
fn an_approval_for_a_deleted_board_reads_this_board_on_and_one_for_a_board_that_exists_does_not() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let other = uncommitted();
    personal.enable(other.workdir(), &["changes"]);
    let there = |arguments: &[&str]| {
        let ran = personal.run_in(other.workdir(), arguments, "");
        let document = json(&ran);
        assert_eq!(ran.code, 0, "{document}");
        document["data"]["output"].clone()
    };
    let switching = ["--json", "call", "changes.signed-rounds", "--state", "on"];
    let asked = there(&switching);
    assert_eq!(asked["answer"], "asked", "{asked}");
    personal.answer(asked["effect"].as_str().unwrap(), "approve");
    assert_eq!(there(&switching)["effect"], asked["effect"]);
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "off", "{said}");
    assert_eq!(approval(&personal).0, "pass");
    drop(other);
    let said = switch(&personal, &[]);
    assert_eq!(said["state"], "on", "{said}");
    let why = said["why"].as_str().unwrap();
    assert!(why.contains("cannot be found"), "{why}");
    assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    assert_eq!(approval(&personal).0, "missing");
}

/// Plants a pending `changes.signed-rounds` effect showing `record`, run in
/// `directory` as the changes plugin's own process runs `board decide`, as
/// any agent can: its id.
fn planted(personal: &Personal, directory: &Path, record: &Value) -> String {
    let ran = personal.run_as(
        Some("changes"),
        directory,
        &[
            "--json",
            "decide",
            "--capability",
            "changes.signed-rounds",
            "--path",
            "/settings/signed-rounds",
            "--record",
            "-",
        ],
        &record.to_string(),
    );
    let document = json(&ran);
    document["fields"]["effect"]
        .as_str()
        .unwrap_or_else(|| panic!("{document}"))
        .to_owned()
}

/// The record the owner's answered approval `effect` shows.
fn approved_record(personal: &Personal, effect: &str) -> Value {
    json_file(personal, &format!("effects/answered/{effect}.json"))["record"].clone()
}

/// Review b6's high finding: with `/settings` linked elsewhere, an agent
/// plants a decide showing the owner's approved `on` at the new landing and
/// refuses it with a plain `board answer`, which needs no signature. That
/// refusal is not of the owner's own approval, so the board still reads on
/// with the unreadable code. The twin: with no planted refusal it reads on
/// the same way, and a refusal of the stored effect itself is the owner's
/// answer (`a_refused_switch_leaves_the_state_and_a_rerun_asks_again`).
#[test]
fn a_refusal_planted_for_a_moved_landing_leaves_an_approved_on_board_on() {
    for plant in [true, false] {
        let personal = asked_off(APPROVE);
        answered(&personal, &["--written_by", "plans/pane-answer"]);
        let effect = approved(&personal, "on")["effect"]
            .as_str()
            .unwrap()
            .to_owned();
        let removed = personal.run(&["rm", "/settings/signed-rounds"]);
        assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
        let record = approved_record(&personal, &effect);
        let elsewhere = json!({
            "$type": "changes/signed-rounds/v1", "state": "off", "set": "2026-11-30T00:00:00Z",
        });
        put(&personal, "/elsewhere/x", &elsewhere);
        put(
            &personal,
            "/settings",
            &json!({"$type": "board/mount/v1", "path": "/elsewhere"}),
        );
        if plant {
            let id = planted(&personal, personal.board.workdir(), &record);
            assert_ne!(id, effect);
            personal.answer(&id, "refuse");
        }
        let said = switch(&personal, &[]);
        assert_eq!(said["state"], "on", "{plant}: {said}");
        let why = said["why"].as_str().unwrap();
        assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
        if plant {
            assert!(why.contains("not of this approval"), "{why}");
        }
        assert_eq!(approval(&personal).0, "missing");
    }
}

/// Review b6's high finding through macOS's `/System/Volumes/Data`
/// firmlink: a decide planted from that path gets the alias root, and its
/// unsigned refusal is not of the owner's approval, so a run from that path
/// still reads on with the unreadable code. The twin: with no planted
/// refusal it reads on the same way.
#[cfg(target_os = "macos")]
#[test]
fn a_refusal_planted_through_the_data_firmlink_leaves_an_approved_on_board_on() {
    for plant in [true, false] {
        let personal = asked_off(APPROVE);
        let effect = approved_then_removed(&personal);
        let record = approved_record(&personal, &effect);
        let usual = personal.board.workdir().canonicalize().unwrap();
        let firmlink = Path::new("/System/Volumes/Data").join(usual.strip_prefix("/").unwrap());
        if plant {
            let id = planted(&personal, &firmlink, &record);
            personal.answer(&id, "refuse");
        }
        let ran = personal.run_in(&firmlink, &["--json", "call", "changes.signed-rounds"], "");
        let document = json(&ran);
        assert_eq!(ran.code, 0, "{document}");
        let said = &document["data"]["output"];
        assert_eq!(said["state"], "on", "{plant}: {said}");
        let why = said["why"].as_str().unwrap();
        assert!(why.contains("changes::signed_rounds::unreadable"), "{why}");
    }
}

/// Reviews a6 and b6's low finding: an agent plants a pending `off` whose
/// `set` is minutes after the time Board asked, which would never count
/// once approved. The owner's `--state off` asks about a new record instead
/// of reusing it. The twin: a planted `off` set no later than Board asked
/// is the record the owner is asked about, as the command's own would be.
#[test]
fn turning_off_passes_over_a_planted_off_set_after_board_asked_and_reuses_one_set_no_later() {
    for minutes in [3_u64, 0] {
        let personal = asked_off(APPROVE);
        approved_then_removed(&personal);
        let at = std::time::SystemTime::now() + std::time::Duration::from_secs(minutes * 60);
        let record = json!({
            "$type": "changes/signed-rounds/v1", "state": "off", "set": board_model::utc(at),
        });
        let id = planted(&personal, personal.board.workdir(), &record);
        let asked = switch(&personal, &["--state", "off"]);
        assert_eq!(asked["answer"], "asked", "{asked}");
        if minutes > 0 {
            assert_ne!(asked["effect"], id.as_str(), "{asked}");
        } else {
            assert_eq!(asked["effect"], id.as_str(), "{asked}");
        }
    }
}
