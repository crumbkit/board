//! A plan kept in a repository file, judged by the gates over real git
//! repositories: the sections checks read the file only at a head that
//! holds the blob its record names, and the owner's approval carries over
//! a later revision only when the files' texts differ in routine parts.
//! Each refusal has an admitted twin.

use serde_json::{Value, json};

use super::review_head::Repo;
use super::{PATH, PERSON, PLAN, Records, STORES, TESTS, approving, given};
use crate::gates::{Observed, Revision, Status, gate};
use crate::plan::file::{
    FILE_DIFFERS, FILE_MISSING, NO_HEAD, PlanFile, at_head, blob_text, checked, fill,
};

/// The plan file, by logical path under the fixture change's mount.
const FILE: &str = "/repos/x/docs/plans/t.md";
/// The plan file in the repository.
const IN_REPO: &str = "docs/plans/t.md";
const EARLIER: &str = "/changes/t/plans/0";
const CURRENT: &str = "/changes/t/plans/1";

/// A repository whose head commits `text` as the plan file, that head and
/// the plan record's file.
fn planned(name: &str, text: &str) -> (Repo, String, PlanFile) {
    let repo = Repo::new(&format!("gate-plan-file-{name}"));
    let head = repo.commit(IN_REPO, text, "plan");
    let (file, _) = at_head(&repo.host, &repo.mounted(""), PATH, Some(&head), FILE).unwrap();
    (repo, head, file)
}

/// `observed` with its plan read from `file` at `head`, as observe reads a
/// file plan.
fn read_at(repo: &Repo, mut observed: Observed, head: Option<&str>, file: &PlanFile) -> Observed {
    match checked(&repo.host, &repo.mounted(""), PATH, head, file) {
        Ok(text) => observed.plan = Some(text),
        Err(unread) => {
            observed.plan = None;
            observed.plan_unread = Some(unread);
        }
    }
    observed.plan_kept_in = Some(file.path.clone());
    observed
}

/// The status, code and detail of the check `id`.
fn check(observed: &Observed, id: &str) -> (Status, &'static str, String) {
    let found = (gate(observed).into_iter())
        .find(|each| each.check == id)
        .unwrap_or_else(|| panic!("no check {id}"));
    (found.status, found.code, found.detail)
}

#[test]
fn plan_sections_pass_at_the_head_that_holds_the_blob_and_fail_naming_both_blobs_after_an_edit() {
    let (repo, head, file) = planned("sections", PLAN);
    let passing = read_at(&repo, given("plan").observed(), Some(&head), &file);
    assert_eq!(check(&passing, "plan-sections").0, Status::Pass);
    let later = repo.commit(
        IN_REPO,
        &PLAN.replace("Suites hang.", "Suites stall."),
        "edit",
    );
    let now = repo.git(&["rev-parse", &format!("HEAD:{IN_REPO}")]);
    let failing = read_at(&repo, given("plan").observed(), Some(&later), &file);
    let (status, code, detail) = check(&failing, "plan-sections");
    assert_eq!((status, code), (Status::Missing, FILE_DIFFERS));
    for named in [file.blob.as_str(), now.as_str()] {
        assert!(detail.contains(named), "{named}: {detail}");
    }
}

#[test]
fn plan_sections_fail_with_no_head_and_with_the_file_gone_beside_a_head_that_holds_it() {
    let (repo, head, file) = planned("gone", PLAN);
    let headless = read_at(&repo, given("plan").observed(), None, &file);
    let (status, code, _) = check(&headless, "plan-sections");
    assert_eq!((status, code), (Status::Missing, NO_HEAD));
    repo.git(&["rm", "-q", IN_REPO]);
    repo.git(&["commit", "-q", "-m", "drop"]);
    let dropped = repo.git(&["rev-parse", "HEAD"]);
    let gone = read_at(&repo, given("plan").observed(), Some(&dropped), &file);
    let (status, code, detail) = check(&gone, "plan-sections");
    assert_eq!((status, code), (Status::Missing, FILE_MISSING));
    assert!(detail.contains(FILE), "{detail}");
    let kept = read_at(&repo, given("plan").observed(), Some(&head), &file);
    let (status, code, _) = check(&kept, "plan-sections");
    assert_eq!((status, code), (Status::Pass, "changes::gate::unmet"));
}

#[test]
fn a_file_plan_missing_a_section_fails_plan_sections_as_a_board_plan_does() {
    let thin = PLAN.replace("## Consumers\n\nNone: nothing reads it.\n\n", "");
    let (repo, head, file) = planned("thin", &thin);
    let observed = read_at(&repo, given("plan").observed(), Some(&head), &file);
    let (status, _, detail) = check(&observed, "plan-sections");
    assert_eq!(status, Status::Missing);
    assert!(detail.ends_with("has no text under: Consumers"), "{detail}");
    let board = given("plan").plan(Some(&thin)).observed();
    assert_eq!(check(&board, "plan-sections").2, detail);
}

#[test]
fn test_sections_at_land_read_the_file_and_fail_once_it_differs() {
    let text = format!("{PLAN}{TESTS}");
    let (repo, head, file) = planned("land", &text);
    let observed = read_at(&repo, given("land").observed(), Some(&head), &file);
    assert_eq!(check(&observed, "test-sections").0, Status::Pass);
    let later = repo.commit(
        IN_REPO,
        &text.replace("It stops.", "It stops fast."),
        "edit",
    );
    let observed = read_at(&repo, given("land").observed(), Some(&later), &file);
    let (status, code, _) = check(&observed, "test-sections");
    assert_eq!((status, code), (Status::Missing, FILE_DIFFERS));
    let empty = format!("{PLAN}\n## What the tests prove\n\n## What the tests do not prove\n");
    let (repo, head, file) = planned("land-empty", &empty);
    let observed = read_at(&repo, given("land").observed(), Some(&head), &file);
    assert_eq!(check(&observed, "test-sections").0, Status::Missing);
}

/// The owner's answer, with its question, choosing the option that
/// approves the earlier revision.
fn owners_answer() -> Records {
    let options = json!([
        {"id": "approve", "text": format!("Approve {PATH} as planned in {EARLIER}."), "approves": EARLIER},
        {"id": "revise", "text": "Revise the plan, then ask again."},
    ]);
    let question = json!({"question": "Approve?", "options": options, "blocks": PATH});
    let body = json!({"question": "/q/1", "choice": "approve", "by": {"person": PERSON}});
    vec![
        ("/q/1", ("plans/question/v2", question)),
        ("/a/1", ("plans/answer/v2", body)),
    ]
}

/// A revision at `path` whose record keeps `file` when given, with the text
/// Board holds at its record's `text` and the text of its file's blob.
fn revision(
    path: &str,
    file: Option<&PlanFile>,
    held: &str,
    file_text: Option<String>,
    records: &[&str],
) -> Revision {
    let mut record = json!({
        "text": format!("{path}.md"), "uses": [], "answers": serde_json::from_str::<Value>(STORES).unwrap(),
        "records": records,
    });
    if let Some(file) = file {
        record["file"] = serde_json::to_value(file).unwrap();
    }
    Revision {
        path: path.to_owned(),
        record: record.as_object().unwrap().clone(),
        text: Some(held.to_owned()),
        file_text,
    }
}

/// The owner-approval check of a change in `phase` whose owner approved
/// `earlier` and whose plan is now `current`, read with `plan`.
fn approval(
    phase: &'static str,
    earlier: Revision,
    current: Revision,
    plan: &str,
) -> (Status, String) {
    let mut observed = approving(phase)
        .with(json!({"route": "owner"}))
        .plan(Some(plan))
        .records(owners_answer())
        .revisions(Ok(vec![earlier, current]))
        .observed();
    observed.plan_kept_in = Some(FILE.to_owned());
    let found = (gate(&observed).into_iter()).find(|each| each.check == "owner-approval");
    found.map_or((Status::Pass, String::new()), |each| {
        (each.status, each.detail)
    })
}

/// Two file revisions of one repository: the approved one holds `was` and
/// the current one `now`, each read from its blob as observe fills it.
fn file_revisions(name: &str, was: &str, now: &str) -> (Revision, Revision) {
    let repo = Repo::new(&format!("gate-plan-file-{name}"));
    let at = repo.mounted("");
    let first = repo.commit(IN_REPO, was, "plan");
    let (earlier_file, _) = at_head(&repo.host, &at, PATH, Some(&first), FILE).unwrap();
    let second = repo.commit(IN_REPO, now, "revise");
    let (current_file, _) = at_head(&repo.host, &at, PATH, Some(&second), FILE).unwrap();
    let mut revisions = vec![
        revision(
            EARLIER,
            Some(&earlier_file),
            "note 0",
            None,
            &["/q/1", "/a/1"],
        ),
        revision(
            CURRENT,
            Some(&current_file),
            "note 1",
            None,
            &["/q/1", "/a/1"],
        ),
    ];
    fill(&repo.host, &at, &mut revisions);
    let current = revisions.pop().unwrap();
    (revisions.pop().unwrap(), current)
}

#[test]
fn an_outcome_edit_in_the_file_lapses_the_approval_and_a_test_sections_edit_keeps_it() {
    let outcome = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let (earlier, current) = file_revisions("outcome", PLAN, &outcome);
    let (status, detail) = approval("plan", earlier, current, &outcome);
    assert_eq!(status, Status::Missing);
    assert!(detail.contains("changes its Outcome section"), "{detail}");
    let tested = format!("{PLAN}{TESTS}");
    let (earlier, current) = file_revisions("tested", PLAN, &tested);
    let (status, detail) = approval("plan", earlier, current, &tested);
    assert_eq!(status, Status::Pass, "{detail}");
}

#[test]
fn file_revisions_are_judged_by_their_files_text_and_never_by_the_note_the_record_holds() {
    let outcome = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let file = PlanFile {
        path: FILE.to_owned(),
        blob: "ab".repeat(20),
    };
    let same_note = |text: &str, path: &str| {
        revision(
            path,
            Some(&file),
            "one note",
            Some(text.to_owned()),
            &["/q/1", "/a/1"],
        )
    };
    let (status, detail) = approval(
        "plan",
        same_note(PLAN, EARLIER),
        same_note(&outcome, CURRENT),
        &outcome,
    );
    assert_eq!(status, Status::Missing, "{detail}");
    let (status, detail) = approval(
        "plan",
        same_note(PLAN, EARLIER),
        same_note(PLAN, CURRENT),
        PLAN,
    );
    assert_eq!(status, Status::Pass, "{detail}");
}

#[test]
fn an_approved_file_revision_whose_blob_cannot_be_read_lapses_and_a_readable_one_counts() {
    let file = PlanFile {
        path: FILE.to_owned(),
        blob: "ab".repeat(20),
    };
    let current = || {
        revision(
            CURRENT,
            Some(&file),
            "n",
            Some(PLAN.to_owned()),
            &["/q/1", "/a/1"],
        )
    };
    let unread = revision(EARLIER, Some(&file), PLAN, None, &["/q/1", "/a/1"]);
    let (status, detail) = approval("plan", unread, current(), PLAN);
    assert_eq!(status, Status::Missing);
    assert!(
        detail.contains("which Board can no longer read"),
        "{detail}"
    );
    let read = revision(
        EARLIER,
        Some(&file),
        PLAN,
        Some(PLAN.to_owned()),
        &["/q/1", "/a/1"],
    );
    assert_eq!(approval("plan", read, current(), PLAN).0, Status::Pass);
}

#[test]
fn a_current_file_revision_whose_blob_cannot_be_read_lapses_the_approval_even_after_plan() {
    let file = PlanFile {
        path: FILE.to_owned(),
        blob: "ab".repeat(20),
    };
    let earlier = || {
        revision(
            EARLIER,
            Some(&file),
            "n",
            Some(PLAN.to_owned()),
            &["/q/1", "/a/1"],
        )
    };
    for phase in ["plan", "build"] {
        let unread = revision(CURRENT, Some(&file), PLAN, None, &["/q/1", "/a/1"]);
        let (status, detail) = approval(phase, earlier(), unread, PLAN);
        assert_eq!(status, Status::Missing, "{phase}");
        assert!(detail.contains(&file.blob), "{phase}: {detail}");
        let read = revision(
            CURRENT,
            Some(&file),
            "n",
            Some(PLAN.to_owned()),
            &["/q/1", "/a/1"],
        );
        let (status, detail) = approval(phase, earlier(), read, PLAN);
        assert_eq!(status, Status::Pass, "{phase}: {detail}");
    }
}

#[test]
fn a_board_plan_approved_then_moved_into_a_file_carries_only_while_the_texts_agree() {
    let file = PlanFile {
        path: FILE.to_owned(),
        blob: "ab".repeat(20),
    };
    let board = || revision(EARLIER, None, PLAN, None, &["/q/1", "/a/1"]);
    let outcome = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let moved = |text: &str| {
        revision(
            CURRENT,
            Some(&file),
            "n",
            Some(text.to_owned()),
            &["/q/1", "/a/1"],
        )
    };
    assert_eq!(
        approval("plan", board(), moved(&outcome), &outcome).0,
        Status::Missing
    );
    assert_eq!(approval("plan", board(), moved(PLAN), PLAN).0, Status::Pass);
}

#[test]
fn a_board_plan_is_judged_by_the_text_board_holds_as_before() {
    let outcome = PLAN.replace("A suite stops.", "A suite stops and retries.");
    let board = |path: &str, text: &str| revision(path, None, text, None, &["/q/1", "/a/1"]);
    assert_eq!(
        approval(
            "plan",
            board(EARLIER, PLAN),
            board(CURRENT, &outcome),
            &outcome
        )
        .0,
        Status::Missing
    );
    assert_eq!(
        approval("plan", board(EARLIER, PLAN), board(CURRENT, PLAN), PLAN).0,
        Status::Pass
    );
}

#[test]
fn fill_reads_each_file_revisions_blob_and_leaves_a_board_revision_alone() {
    let repo = Repo::new("gate-plan-file-fill");
    let at = repo.mounted("");
    let head = repo.commit(IN_REPO, PLAN, "plan");
    let (file, _) = at_head(&repo.host, &at, PATH, Some(&head), FILE).unwrap();
    repo.commit(IN_REPO, "# Later\n", "edit");
    let gone = PlanFile {
        path: FILE.to_owned(),
        blob: "ab".repeat(20),
    };
    let mut revisions = vec![
        revision(EARLIER, Some(&file), "n", None, &[]),
        revision(CURRENT, Some(&gone), "n", Some("stale".to_owned()), &[]),
        revision("/changes/t/plans/2", None, PLAN, None, &[]),
    ];
    fill(&repo.host, &at, &mut revisions);
    assert_eq!(revisions[0].file_text.as_deref(), Some(PLAN));
    assert_eq!(revisions[1].file_text, None);
    assert_eq!(revisions[2].file_text, None);
    assert_eq!(revisions[2].judged(), Some(PLAN));
    assert_eq!(
        blob_text(&repo.host, &at, &file.blob).as_deref(),
        Some(PLAN)
    );
}

/// The status and code of each check of the gate of `observed`, by id.
fn gated(observed: &Observed) -> Vec<(String, Status, &'static str)> {
    (gate(observed).into_iter())
        .map(|each| (each.check, each.status, each.code))
        .collect()
}

/// On a stored prose flow, a check whose `when` reads a plan section stays
/// in the gate, missing with the reader's code, when the file plan cannot
/// be read at the head; with the plan read it applies as the text says.
#[test]
fn a_prose_flows_section_checks_are_missing_with_the_readers_code_while_the_file_plan_is_unread() {
    for (phase, ids) in [
        (
            "review",
            &["ui-paths", "data-paths", "lifecycle-none-paths"][..],
        ),
        ("land", &["lifecycle-none-paths-at-land"][..]),
    ] {
        let text = format!("{PLAN}{TESTS}");
        let (repo, head, file) = planned(&format!("prose-{phase}"), &text);
        let read = read_at(&repo, given(phase).prose().observed(), Some(&head), &file);
        let listed = gated(&read);
        for id in ids {
            assert!(
                listed.iter().any(|(each, _, _)| each == id),
                "{phase}: {id} not in {listed:?}"
            );
        }
        let later = repo.commit(
            IN_REPO,
            &text.replace("Suites hang.", "Suites stall."),
            "edit",
        );
        let unread = read_at(&repo, given(phase).prose().observed(), Some(&later), &file);
        let listed = gated(&unread);
        for id in ids {
            let found = listed.iter().find(|(each, _, _)| each == id);
            assert_eq!(
                found.map(|(_, status, code)| (*status, *code)),
                Some((Status::Missing, FILE_DIFFERS)),
                "{phase}: {id} in {listed:?}"
            );
        }
    }
}

/// The land gate's test-sections remedy tells a file plan to edit the file
/// and send the plan again, since `plan-amend` refuses it; a board plan's
/// remedy still names `plan-amend`.
#[test]
fn the_test_sections_remedy_sends_a_file_plan_back_to_its_file_and_a_board_plan_to_plan_amend() {
    let (repo, head, file) = planned("remedy", PLAN);
    let observed = read_at(&repo, given("land").observed(), Some(&head), &file);
    let remedy = |observed: &Observed| {
        (gate(observed).into_iter())
            .find(|each| each.check == "test-sections")
            .and_then(|each| each.remedy)
            .unwrap()
    };
    let said = remedy(&observed);
    assert!(!said.contains("plan-amend"), "{said}");
    assert!(said.contains(FILE) && said.contains("\"file\""), "{said}");
    let board = remedy(&given("land").observed());
    assert!(board.contains("plan-amend"), "{board}");
}
