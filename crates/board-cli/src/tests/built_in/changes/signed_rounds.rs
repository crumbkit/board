//! Signed approval rounds are on only for a board the owner lists in the
//! signed-rounds file beside the allowed signers file. On a board the file
//! does not list, the owner checks count a labelled answer as they did
//! before signed rounds, and `changes round` asks nothing; on a listed
//! board, only a signed round counts. Nothing inside a board, no variable
//! and no other path to the board turns a listed board off. Each refusal
//! has an admitted twin.

#![expect(
    clippy::disallowed_methods,
    reason = "the tests flip links and swap folders of their own fixture boards"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::approve::{ANSWER, answered, approval, asked_off, called};
use super::phases::decision;
use super::*;

const APPROVE: &str = "Approve /changes/t as planned in /changes/t/plans/1.";

/// `changes.signed-rounds` in the personal board: its output.
fn said(personal: &Personal) -> Value {
    let (code, document) = called(personal, "changes.signed-rounds", &[]);
    assert_eq!(code, 0, "{document}");
    document["data"]["output"].clone()
}

/// The owner-approval check `changes next` shows for /changes/t, run in
/// `directory` with the personal board's owner.
fn approval_in(personal: &Personal, directory: &Path) -> Value {
    let ran = personal.run_in(
        directory,
        &["--json", "call", "changes.next", "--path", "/changes/t"],
        "",
    );
    let document = json(&ran);
    assert_eq!(ran.code, 0, "{document}");
    let gate = document["data"]["output"]["gate"]
        .as_array()
        .unwrap()
        .clone();
    (gate.into_iter())
        .find(|each| each["check"] == "owner-approval")
        .unwrap()
}

#[test]
fn a_labelled_answer_passes_owner_approval_on_an_unlisted_board_and_stays_missing_once_it_is_listed()
 {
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
fn an_unlabelled_answer_stays_missing_on_an_unlisted_board_and_the_detail_and_remedy_say_it_is_off()
{
    let personal = asked_off(APPROVE);
    answered(&personal, &[]);
    let check = approval_in(&personal, personal.board.workdir());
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
fn round_asks_nothing_for_a_record_on_an_unlisted_board_and_asks_once_the_board_is_listed() {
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

/// `changes signed-rounds` writes nothing: it prints the board's state, why,
/// and the line that lists this board. The owner adds that line to the file
/// and the board reads on; an entry whose board moved away is stale.
#[test]
fn signed_rounds_prints_this_boards_line_and_the_board_reads_on_once_the_owner_adds_it() {
    let personal = asked_off(APPROVE);
    let off = said(&personal);
    assert_eq!(off["state"], "off", "{off}");
    assert!(off["why"].as_str().unwrap().contains("no file at"), "{off}");
    let entry = off["entry"].clone();
    let canonical = personal.board.workdir().canonicalize().unwrap();
    assert_eq!(entry["path"], json!(canonical), "{off}");
    assert!(entry["device"].is_u64() && entry["inode"].is_u64(), "{off}");
    let gone = json!({"path": "/nowhere/at/all", "device": 1, "inode": 2});
    let file = json!({"$type": "changes/signed-rounds/v1", "boards": [entry, gone]});
    personal
        .signer
        .write("signed-rounds.json", Item::File(&file.to_string()));
    let on = said(&personal);
    assert_eq!(on["state"], "on", "{on}");
    assert_eq!(on["stale"], json!([gone]), "{on}");
    assert_eq!(personal.pending(), Vec::<String>::new());
    assert!(personal.record("/settings/signed-rounds").is_none());
}

/// A listed board stays on when the run names another known boards file,
/// another `HOME`, an empty index cache, and the board holds a stray
/// `/settings/signed-rounds` record saying off: none of them is read.
#[test]
fn a_listed_board_stays_on_whatever_home_known_boards_cache_or_settings_record_the_run_has() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    personal.rounds_on();
    personal.write(
        "settings/signed-rounds.json",
        &json!({"$type": "changes/signed-rounds/v1", "state": "off", "set": "2026-11-30T00:00:00Z"})
            .to_string(),
    );
    let elsewhere = tempfile::tempdir().unwrap();
    let empty = elsewhere.path().to_path_buf();
    let ran = personal.run_adjusted(
        None,
        personal.board.workdir(),
        &["--json", "call", "changes.next", "--path", "/changes/t"],
        "",
        &|context| {
            context.home = Some(empty.clone());
            context.boards = Some(empty.join("config.json"));
            context.cache = Some(empty.join("cache"));
            context.environment.home = Some(empty.clone().into_os_string());
            context.environment.config = Some(empty.clone().into_os_string());
            context.environment.cache = Some(empty.join("cache").into_os_string());
        },
    );
    let document = json(&ran);
    assert_eq!(ran.code, 0, "{document}");
    let gate = document["data"]["output"]["gate"].as_array().unwrap();
    let check = (gate.iter())
        .find(|each| each["check"] == "owner-approval")
        .unwrap();
    assert_eq!(check["status"], "missing", "{check}");
    // The twin: the same run with the file gone passes on the label.
    std::fs::remove_file(signed_rounds_file(&personal.signer)).unwrap();
    assert_eq!(approval(&personal).0, "pass");
}

/// A run from a path that is not the board's canonical root, such as
/// `/var/folders` in place of `/private/var/folders`, still matches the
/// entry by path and by identity.
#[test]
fn a_run_from_another_spelling_of_the_root_reads_on_by_path_and_by_identity_and_unlisted_reads_off()
{
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let canonical = personal.board.workdir().canonicalize().unwrap();
    let found = board_plugin::descriptor::identity(&canonical).unwrap();
    let other = std::path::PathBuf::from("/var").join(
        canonical
            .strip_prefix("/private/var")
            .unwrap_or_else(|_| canonical.strip_prefix("/").unwrap()),
    );
    let spelled = if other.is_dir() {
        other
    } else {
        canonical.clone()
    };
    let list = |entry: Value| {
        let file = json!({"$type": "changes/signed-rounds/v1", "boards": [entry]});
        personal
            .signer
            .write("signed-rounds.json", Item::File(&file.to_string()));
    };
    list(json!({"path": canonical, "device": 0, "inode": 0}));
    assert_eq!(approval_in(&personal, &spelled)["status"], "missing");
    list(json!({"path": "/nowhere", "device": found.device, "inode": found.inode}));
    assert_eq!(approval_in(&personal, &spelled)["status"], "missing");
    list(json!({"path": "/nowhere", "device": 0, "inode": 0}));
    assert_eq!(approval_in(&personal, &spelled)["status"], "pass");
}

/// On macOS the Data volume's firmlink gives the board a second path that
/// canonicalising keeps. The entry matches it by device and inode.
#[cfg(target_os = "macos")]
#[test]
fn a_run_through_the_data_firmlink_reads_on_by_identity_and_an_unlisted_board_reads_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let usual = personal.board.workdir().canonicalize().unwrap();
    let firmlink = Path::new("/System/Volumes/Data").join(usual.strip_prefix("/").unwrap());
    assert!(firmlink.is_dir(), "{}", firmlink.display());
    personal.rounds_on();
    assert_eq!(approval_in(&personal, &firmlink)["status"], "missing");
    assert_eq!(approval_in(&personal, &usual)["status"], "missing");
    let file = json!({"$type": "changes/signed-rounds/v1", "boards": []});
    personal
        .signer
        .write("signed-rounds.json", Item::File(&file.to_string()));
    assert_eq!(approval_in(&personal, &firmlink)["status"], "pass");
}

/// A board `B` that mounts at /p the board `A` holding /changes/t, whose
/// records name each other under /p, as B reads them through the mount.
/// A's records are committed so the mount reads them at its pin.
fn mounting() -> (Changes, Changes) {
    mount(data_signed_change())
}

/// A board that mounts `held` at /p, as [`mounting`] says.
fn mount(held: Changes) -> (Changes, Changes) {
    let root = held.root().to_path_buf();
    for file in [
        "changes/t.json",
        "changes/t/plans/1.json",
        "decisions/data.json",
        "changes/t/understanding/data.json",
    ] {
        let text = held.text(file);
        let moved = text
            .replace("\"/changes/t", "\"/p/changes/t")
            .replace("\"/decisions/", "\"/p/decisions/")
            .replace("\"/flows/", "\"/p/flows/");
        held.write(file, &moved);
    }
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "fixture", "--allow-empty"]);
    let mounting = Changes::new();
    let pointer = json!({
        "$type": "board/mount/v1", "repo": root, "follow": "HEAD",
        "commit": git(&root, &["rev-parse", "HEAD"]),
    });
    mounting.write("p.json", &pointer.to_string());
    (held, mounting)
}

/// A change reached through a mount reads on while the owner's file lists
/// any board, and the detail names `board -C` with the holding board's
/// root. The twin: with no file, the labelled decision passes through the
/// mount as it does in the holding board.
#[test]
fn a_change_through_a_mount_reads_on_naming_the_holding_board_and_with_no_file_reads_off() {
    let (held, mounting) = mounting();
    mounting.own();
    let next = |board: &Changes, path: &str| {
        let next = board.call("next", &json!({"path": path}));
        let gate = next["gate"].as_array().unwrap();
        (gate.iter())
            .find(|each| each["check"] == "data-signed")
            .unwrap()
            .clone()
    };
    let first = next(&mounting, "/p/changes/t");
    assert_eq!(first["status"], "pass", "{first}");
    {
        let owner = mounting.owner.borrow();
        list_boards(&owner.as_ref().unwrap().signer, &[held.root()]);
    }
    let check = next(&mounting, "/p/changes/t");
    assert_eq!(check["status"], "missing", "{check}");
    let detail = check["detail"].as_str().unwrap();
    let holder = held.root().canonicalize().unwrap();
    assert!(
        detail.contains(&format!("board -C {}", holder.display())),
        "{detail}"
    );
}

/// The change /changes/t in plan, whose data the owner signs off with a
/// labelled decision that decides its understanding check.
fn data_signed_change() -> Changes {
    let board = Changes::new();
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
    board
}

/// The status of the check `id` that `next` shows for /changes/t.
fn check_status(board: &Changes, id: &str) -> Value {
    let next = board.call("next", &json!({"path": "/changes/t"}));
    let gate = next["gate"].as_array().unwrap();
    let check = gate.iter().find(|each| each["check"] == id).unwrap();
    check["status"].clone()
}

#[test]
fn on_an_unlisted_board_a_labelled_decision_passes_data_signed_and_once_it_is_listed_it_does_not() {
    let board = data_signed_change();
    board.own();
    assert_eq!(check_status(&board, "data-signed"), "pass");
    board.rounds_on();
    assert_eq!(check_status(&board, "data-signed"), "missing");
}

/// The fixture board with /changes/t in build, its suite-run check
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

/// On an unlisted board, the owner's labelled answer to a
/// `plans/question/v1` whose option text names a waivable check waives
/// nothing, as only typed questions count. The twin: the same answer to a
/// `plans/question/v2` waives it.
#[test]
fn on_an_unlisted_board_a_labelled_answer_to_a_v2_question_waives_a_check_and_one_to_a_v1_question_does_not()
 {
    let typed = waiving("v2");
    assert_eq!(check_status(&typed, "suite-run"), "pass");
    let older = waiving("v1");
    assert_eq!(check_status(&older, "suite-run"), "missing");
}

/// What one run of `changes next` started in `link` gave: the
/// owner-approval status, or the refusal's code.
fn outcome_in(personal: &Personal, link: &Path) -> String {
    let ran = personal.run_in(
        link,
        &["--json", "call", "changes.next", "--path", "/changes/t"],
        "",
    );
    let Ok(document) = serde_json::from_slice::<Value>(&ran.stdout) else {
        return format!("unparsed exit {}", ran.code);
    };
    if ran.code != 0 {
        return document["error"]["code"]
            .as_str()
            .or_else(|| document["data"]["code"].as_str())
            .unwrap_or("refused")
            .to_owned();
    }
    let gate = document["data"]["output"]["gate"]
        .as_array()
        .unwrap()
        .clone();
    let check = (gate.into_iter())
        .find(|each| each["check"] == "owner-approval")
        .unwrap();
    let status = check["status"].as_str().unwrap().to_owned();
    let detail = check["detail"].as_str().unwrap_or_default();
    match ["on", "off"]
        .into_iter()
        .find(|state| detail.contains(&format!("signed rounds are {state}")))
    {
        Some(state) => format!("{status} {state}"),
        None => status,
    }
}

/// Reviewer B's probe: the listed board's own folder, which holds the
/// labelled answer, is renamed aside and a link to an unlisted board that
/// holds the change takes its path for a moment, then the folder is put
/// back, over and over, while runs start in the listed board's path. A run
/// may read the setting through the link and the records from the listed
/// board, or the other way round, but none may judge the listed board's
/// records as off: the owner-approval check is missing or the run refuses.
/// The twin: with nothing flipping, the listed board reads `missing on`.
#[test]
fn runs_in_a_listed_board_whose_folder_is_swapped_for_a_link_and_back_never_pass_owner_approval() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    personal.rounds_on();
    let scratch = asked_off(APPROVE);
    let listed = personal.board.workdir().canonicalize().unwrap();
    assert_eq!(outcome_in(&personal, &listed), "missing on");
    let aside = listed.with_file_name("listed-aside");
    let unlisted = scratch.board.workdir().canonicalize().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let flipper = {
        let (stop, listed, aside) = (stop.clone(), listed.clone(), aside.clone());
        std::thread::spawn(move || {
            let mut turn: u64 = 0;
            while !stop.load(Ordering::Relaxed) {
                turn = turn.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                std::fs::rename(&listed, &aside).unwrap();
                std::os::unix::fs::symlink(&unlisted, &listed).unwrap();
                std::thread::sleep(std::time::Duration::from_micros(50 + (turn >> 33) % 300));
                std::fs::remove_file(&listed).unwrap();
                std::fs::rename(&aside, &listed).unwrap();
                std::thread::sleep(std::time::Duration::from_micros(
                    3_000 + (turn >> 40) % 30_000,
                ));
            }
        })
    };
    let outcomes: Vec<String> = (0..RUNS).map(|_| outcome_in(&personal, &listed)).collect();
    stop.store(true, Ordering::Relaxed);
    flipper.join().unwrap();
    let passed = outcomes.iter().filter(|outcome| *outcome == "pass").count();
    assert_eq!(passed, 0, "{outcomes:?}");
}

/// How many runs the swap test makes: reviewer B saw a listed board pass
/// in 4 to 8 of 400 before the root was checked through its own path.
const RUNS: usize = 400;

/// The board `held` with /changes/t done, on a flow whose last phase owes
/// the data sign-off without blocking, so `changes owed` lists it while the
/// labelled decision does not count.
fn done_data_signed() -> Changes {
    let held = data_signed_change();
    let flow = json!({
        "$type": "changes/flow/v1", "name": "own", "summary": "A flow for a test.",
        "stop": {"through": "land"},
        "phases": [{"name": "land", "agent": "lead", "instruction": "Land it.", "checks": [
            {"id": "data-signed", "kind": "understood", "actor": "owner", "subject": "data",
             "blocks": false},
        ]}],
    });
    held.write("flows/own.json", &flow.to_string());
    let mut change = held.read("changes/t.json");
    change["$type"] = json!("changes/change/v2");
    change["phase"] = json!("done");
    change["flow"] = json!("/flows/own");
    change["touched"] = json!(today());
    held.write("changes/t.json", &change.to_string());
    held
}

/// The paths `changes owed` lists in `board`.
fn owed_paths(board: &Changes) -> Vec<String> {
    let owed = board.call("owed", &json!({}));
    (owed["changes"].as_array().unwrap().iter())
        .map(|each| each["path"].as_str().unwrap().to_owned())
        .collect()
}

/// `changes owed`, run in an unlisted board that mounts a listed one,
/// judges the mounted done change with the setting of the board that holds
/// it, as the gates do, so the labelled decision does not settle its owner
/// check. The twin: with no file, every board is off and it owes nothing.
#[test]
fn owed_in_an_unlisted_board_lists_a_mounted_listed_boards_change_and_with_no_file_lists_nothing() {
    let (held, mounting) = mount(done_data_signed());
    mounting.own();
    assert_eq!(owed_paths(&mounting), Vec::<String>::new());
    {
        let owner = mounting.owner.borrow();
        list_boards(&owner.as_ref().unwrap().signer, &[held.root()]);
    }
    assert_eq!(owed_paths(&mounting), vec!["/p/changes/t".to_owned()]);
}

/// `changes round --unsigned true`, run in an unlisted board that mounts
/// a listed one, lists the mounted change's labelled decision, since the
/// board that holds it needs a signed round. The twin: with no file it
/// lists nothing.
#[test]
fn unsigned_in_an_unlisted_board_lists_a_mounted_listed_boards_records_and_with_no_file_lists_nothing()
 {
    let (held, mounting) = mounting();
    mounting.own();
    let unsigned = |board: &Changes| {
        let output = board.call("round", &json!({"unsigned": true}));
        output["unsigned"].clone()
    };
    assert_eq!(unsigned(&mounting), json!([]));
    {
        let owner = mounting.owner.borrow();
        list_boards(&owner.as_ref().unwrap().signer, &[held.root()]);
    }
    let listed = unsigned(&mounting);
    let changes = &listed[0]["changes"];
    assert_eq!(changes[0]["change"], "/p/changes/t", "{listed}");
    assert!(
        (changes[0]["records"].as_array().unwrap().iter()).any(|each| each == "/p/decisions/data"),
        "{listed}"
    );
}

/// The personal board's files committed, so a linked worktree or a folder
/// that shares its git directory checks them out.
fn committed(personal: &Personal) -> std::path::PathBuf {
    let root = personal.board.workdir().canonicalize().unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "fixture", "--allow-empty"]);
    root
}

/// Reviewer A3's probe: a linked worktree of the listed board reads and
/// writes the listed board's repository, so it reads on and its gates do
/// not count the labelled answer. The twin: with the file listing another
/// board, the worktree reads off and the answer passes.
#[test]
fn a_linked_worktree_of_a_listed_board_reads_on_and_with_another_board_listed_reads_off() {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let root = committed(&personal);
    let elsewhere = tempfile::tempdir().unwrap();
    let linked = elsewhere.path().canonicalize().unwrap().join("linked");
    git(
        &root,
        &["worktree", "add", "-q", "-b", "w", linked.to_str().unwrap()],
    );
    personal.rounds_on();
    assert_eq!(outcome_in(&personal, &linked), "missing on");
    let file = json!({"$type": "changes/signed-rounds/v1",
                      "boards": [{"path": "/nowhere", "device": 0, "inode": 0}]});
    personal
        .signer
        .write("signed-rounds.json", Item::File(&file.to_string()));
    assert_eq!(outcome_in(&personal, &linked), "pass");
}

/// Reviewer A3's probe: a folder whose `.git` file names the listed
/// board's git directory, holding a copy of the board's files, reads on.
/// The twin: with the file listing another board, it reads off.
#[test]
fn a_folder_whose_git_file_names_the_listed_boards_git_directory_reads_on_and_with_another_board_listed_reads_off()
 {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let root = committed(&personal);
    let elsewhere = tempfile::tempdir().unwrap();
    let alias = elsewhere.path().canonicalize().unwrap().join("alias");
    std::fs::create_dir(&alias).unwrap();
    std::fs::write(
        alias.join(".git"),
        format!("gitdir: {}\n", root.join(".git").display()),
    )
    .unwrap();
    git(&alias, &["checkout", "--", "."]);
    personal.rounds_on();
    assert_eq!(outcome_in(&personal, &alias), "missing on");
    let file = json!({"$type": "changes/signed-rounds/v1",
                      "boards": [{"path": "/nowhere", "device": 0, "inode": 0}]});
    personal
        .signer
        .write("signed-rounds.json", Item::File(&file.to_string()));
    assert_eq!(outcome_in(&personal, &alias), "pass");
}

/// Reviewer A3's probe: `DYLD_INSERT_LIBRARIES` can load code that answers
/// the passwd lookup with another home. With it in Board's environment,
/// every board reads on and the detail names it. The twin: the same run
/// without it reads off, as no file lists the board.
#[test]
fn a_loader_variable_in_boards_environment_reads_the_board_on_and_the_same_run_without_it_reads_off()
 {
    let personal = asked_off(APPROVE);
    answered(&personal, &["--written_by", "plans/pane-answer"]);
    let ran = |inherited: &[(&str, &str)]| {
        let inherited: board_plugin::Inherited = (inherited.iter())
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect();
        let ran = personal.run_adjusted(
            None,
            personal.board.workdir(),
            &["--json", "call", "changes.next", "--path", "/changes/t"],
            "",
            &|context| context.environment.inherited = inherited.clone(),
        );
        let document = json(&ran);
        assert_eq!(ran.code, 0, "{document}");
        let gate = document["data"]["output"]["gate"].as_array().unwrap();
        (gate.iter())
            .find(|each| each["check"] == "owner-approval")
            .unwrap()
            .clone()
    };
    let loaded = ran(&[("DYLD_INSERT_LIBRARIES", "/tmp/interpose.dylib")]);
    assert_eq!(loaded["status"], "missing", "{loaded}");
    let detail = loaded["detail"].as_str().unwrap();
    assert!(detail.contains("DYLD_INSERT_LIBRARIES"), "{detail}");
    let plain = ran(&[("LANG", "C")]);
    assert_eq!(plain["status"], "pass", "{plain}");
}
