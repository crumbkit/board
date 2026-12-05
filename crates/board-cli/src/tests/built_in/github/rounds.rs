//! The owner's answer 17ba closes the copy route: while the owner's
//! signed-rounds file lists any board, `github merge` reads signed rounds on
//! in every board, so a board the file does not list, such as a copy or
//! clone of a listed one, cannot merge on a labelled approval. With no
//! board listed, merge reads the gate as before.

use super::desk::Desk;
use super::merge::{CHANGE, HEAD, REPO, TESTED, change, merging};
use super::*;

/// A change in plan in the desk's personal board whose plan stores data,
/// so its owner-approval check applies, with the owner's labelled decision
/// approving the plan attached: it counts only while signed rounds are off.
fn labelled() -> Desk {
    labelled_in("plan")
}

/// [`labelled`], with the change in `phase`.
fn labelled_in(phase: &str) -> Desk {
    let desk = Desk::new();
    let enabled = desk.run_in(desk.personal.workdir(), &["plugin", "enable", "plans"], &[]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    change(&desk, phase, HEAD, TESTED);
    let mut plan = desk.record("/changes/lever/plans/1").unwrap();
    plan["answers"] = json!({"ux": "none", "data": "stored", "lifecycle": "none"});
    desk.write("changes/lever/plans/1.json", &plan.to_string());
    let approval = json!({
        "$type": "plans/decision/v1",
        "decision": "Approve the plan.",
        "why": "Seen.",
        "decided": "2026-11-01T10:00:00Z",
        "by": {"person": "pat"},
        "refs": [CHANGE],
        "decides": "/changes/lever/plans/1",
    });
    desk.write("decisions/plan.json", &approval.to_string());
    let attach = [
        "call",
        "changes.attach",
        "--path",
        CHANGE,
        "--ref",
        "/decisions/plan",
    ];
    let attached = desk.run_in(desk.personal.workdir(), &attach, &[]);
    assert_eq!(attached.code, 0, "{}", text(&attached.stderr));
    desk
}

/// The owner-approval check `changes next` shows in the
/// personal board.
fn approval(desk: &Desk) -> Value {
    let ran = desk.run_in(
        desk.personal.workdir(),
        &["--json", "call", "changes.next", "--path", CHANGE],
        &[],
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
        .clone()
}

/// The blocking checks a refused `github merge` of the change names.
fn missing_at_merge(desk: &Desk) -> Value {
    let (ran, document) = desk.call(
        "merge",
        &merging("Add a lever", "Levers lift.", &["--change", CHANGE]),
    );
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(document["code"], "github::merge::gate", "{document}");
    document["fields"]["missing"].clone()
}

#[test]
fn while_any_board_is_listed_merge_reads_an_unlisted_board_on_and_with_none_listed_it_reads_it_off()
{
    let desk = labelled();
    // The checkout the board mounts is another repository with its own
    // root and git directory, as a listed board beside this one is.
    desk.list_boards(&[&desk.checkout()]);
    assert_eq!(approval(&desk)["status"], "pass", "{}", approval(&desk));
    let missing = missing_at_merge(&desk);
    assert!(
        missing
            .as_array()
            .unwrap()
            .contains(&json!("owner-approval")),
        "{missing}"
    );
    assert_eq!(desk.gh_calls(), 0);
    let twin = labelled();
    twin.list_boards(&[]);
    assert_eq!(approval(&twin)["status"], "pass", "{}", approval(&twin));
    let missing = missing_at_merge(&twin);
    assert!(
        !missing
            .as_array()
            .unwrap()
            .contains(&json!("owner-approval")),
        "{missing}"
    );
}

/// The checks `changes next` shows missing in the personal board.
fn missing_next(desk: &Desk) -> Vec<Value> {
    let ran = desk.run_in(
        desk.personal.workdir(),
        &["--json", "call", "changes.next", "--path", CHANGE],
        &[],
    );
    let document = json(&ran);
    assert_eq!(ran.code, 0, "{document}");
    (document["data"]["output"]["gate"]
        .as_array()
        .unwrap()
        .iter())
    .filter(|each| each["status"] == "missing")
    .map(|each| each["check"].clone())
    .collect()
}

/// The owner's answer approve-and-close-carried: in land, the development
/// flow carries the plan's owner-approval check, and while the owner's file
/// lists any board, `github merge` counts only signed approvals there too,
/// so a change advanced to land on a labelled approval cannot merge. The
/// twins: `changes next` outside the effect still carries the labelled
/// approval, and with no board listed merge reads the gate as before.
#[test]
fn while_any_board_is_listed_merge_refuses_a_change_in_land_whose_carried_approval_is_unsigned() {
    let desk = labelled_in("land");
    desk.list_boards(&[&desk.checkout()]);
    let next = missing_next(&desk);
    assert!(!next.contains(&json!("owner-approval")), "{next:?}");
    let missing = missing_at_merge(&desk);
    assert!(
        missing
            .as_array()
            .unwrap()
            .contains(&json!("owner-approval")),
        "{missing}"
    );
    assert_eq!(desk.gh_calls(), 0);
    let twin = labelled_in("land");
    twin.list_boards(&[]);
    let next = missing_next(&twin);
    assert!(!next.contains(&json!("owner-approval")), "{next:?}");
    let (ran, document) = twin.call(
        "merge",
        &merging("Add a lever", "Levers lift.", &["--change", CHANGE]),
    );
    // The gate passes, so merge goes on to send the merge to the stub gh.
    assert_ne!(
        document["code"], "github::merge::gate",
        "{} {document}",
        ran.code
    );
    assert!(twin.gh_calls() > 0, "{document}");
}

/// Asks the owner to sign a round covering the desk's attached decision
/// /decisions/plan, and approves it with the test signer in place of Touch
/// ID, so the owner signed his approval of the current plan. Both run from
/// the checkout with `--personal`, as merge does, so the round names the
/// personal board by the path the known boards file gives it.
fn sign_the_approval(desk: &Desk) {
    let at = desk.checkout();
    let asked = desk.run_in(
        &at,
        &[
            "--personal",
            "--json",
            "call",
            "changes.round",
            "--records=/decisions/plan",
        ],
        &[],
    );
    let document = json(&asked);
    assert_eq!(asked.code, 0, "{document}");
    let effect = document["data"]["output"]["effect"]
        .as_str()
        .unwrap_or_else(|| panic!("a round to sign: {document}"))
        .to_owned();
    let answered = desk.run_in(&at, &["--personal", "answer", &effect, "approve"], &[]);
    assert_eq!(answered.code, 0, "{}", text(&answered.stderr));
}

/// The ways reviewer B5 merged a listed board's change with no owner check:
/// a change reflowed to the shipped small flow, which has none, and a
/// change on a stored version of the development flow with owner-approval
/// taken out.
const NO_OWNER_CHECK: [&str; 2] = [
    "reflowed to small",
    "on a stored flow without owner-approval",
];

/// [`labelled_in`] land, moved onto a flow with no owner check as `how`
/// says.
fn without_owner_check(how: &str) -> Desk {
    let desk = labelled_in("land");
    if how == NO_OWNER_CHECK[0] {
        let reflowed = desk.run_in(
            desk.personal.workdir(),
            &[
                "call",
                "changes.reflow",
                "--path",
                CHANGE,
                "--flow",
                "small",
            ],
            &[],
        );
        assert_eq!(reflowed.code, 0, "{}", text(&reflowed.stderr));
    } else {
        let mut flow = desk.record("/flows/development/3e2c000000000000").unwrap();
        for phase in flow["phases"].as_array_mut().unwrap() {
            let checks = phase["checks"].as_array_mut().unwrap();
            checks.retain(|check| check["id"] != "owner-approval");
        }
        desk.write("flows/development/aaaa000000000000.json", &flow.to_string());
        let mut record = desk.record(CHANGE).unwrap();
        record["flow"] = json!("/flows/development/aaaa000000000000");
        desk.write("changes/lever.json", &record.to_string());
    }
    super::merge::pulls(&desk, true);
    desk
}

/// What a `github merge` of the change misses: nothing once it sent the
/// merge, or the checks its land gate names.
fn merge_misses(desk: &Desk) -> Vec<Value> {
    let (ran, document) = desk.call(
        "merge",
        &merging("Add a lever", "Levers lift.", &["--change", CHANGE]),
    );
    if ran.code == 0 {
        assert!(desk.gh_calls() > 0, "{document}");
        return Vec::new();
    }
    assert_eq!(document["code"], "github::merge::gate", "{document}");
    document["fields"]["missing"].as_array().unwrap().clone()
}

/// Reviewer B5's high: with a board listed, a change on a flow with no
/// owner check merged with no approval at all. Merge now refuses it with
/// `signed-approval` missing and runs no gh. The twins: once the owner
/// signs a round covering his approval of the current plan, and with no
/// board listed, signed-approval is not missing. The shipped small flow's
/// land phase also asks for review-covered, which the fixture's head, no
/// commit of the checkout, never meets, so the reflowed change still
/// misses only that; the stored version without it merges.
#[test]
fn with_a_board_listed_merge_refuses_a_change_on_a_flow_without_an_owner_check_until_the_owner_signs_its_approval()
 {
    let signed = json!("signed-approval");
    for how in NO_OWNER_CHECK {
        let desk = without_owner_check(how);
        desk.list_boards(&[desk.personal.workdir()]);
        let missing = merge_misses(&desk);
        assert!(missing.contains(&signed), "{how}: {missing:?}");
        assert_eq!(desk.gh_calls(), 0, "{how}");
        sign_the_approval(&desk);
        let missing = merge_misses(&desk);
        assert!(!missing.contains(&signed), "{how}: {missing:?}");
        let unlisted = without_owner_check(how);
        unlisted.list_boards(&[]);
        let missing = merge_misses(&unlisted);
        assert!(!missing.contains(&signed), "{how}: {missing:?}");
        if how == NO_OWNER_CHECK[1] {
            assert_eq!(missing, Vec::<Value>::new(), "{how}");
        }
    }
}

/// Reviewer A5's and B5's medium: `github merge` without `--change` read no
/// gate at all. While any board is listed, or the owner's file cannot be
/// trusted, it refuses with `github::merge::no_change` before gh runs. The
/// twin: with no board listed it sends the merge as before.
#[test]
fn while_any_board_is_listed_merge_without_a_change_refuses_before_gh_and_with_none_listed_it_sends()
 {
    for listing in ["listed", "untrusted"] {
        let desk = Desk::new();
        super::merge::pulls(&desk, true);
        desk.list_boards(&[&desk.checkout()]);
        if listing == "untrusted" {
            super::desk::put_file(&desk.signed_rounds(), "{\"$type\": ");
        }
        let (ran, document) = desk.call(
            "merge",
            &merging(
                "Add a lever",
                "Levers lift.",
                &["--head", HEAD, "--repo", REPO],
            ),
        );
        assert_eq!(ran.code, 1, "{listing}: {document}");
        assert_eq!(document["code"], "github::merge::no_change", "{document}");
        assert_eq!(desk.gh_calls(), 0, "{listing}");
    }
    let twin = Desk::new();
    super::merge::pulls(&twin, true);
    twin.list_boards(&[]);
    let (ran, document) = twin.call(
        "merge",
        &merging(
            "Add a lever",
            "Levers lift.",
            &["--head", HEAD, "--repo", REPO],
        ),
    );
    assert_eq!(ran.code, 0, "{document}");
    assert!(twin.gh_calls() > 0, "{document}");
}

/// Makes the stub gh answer `gh api repos/octo/widgets` with `default` as
/// the repository's default branch, or fail it when none is given.
fn default_branch(desk: &Desk, default: Option<&str>) {
    let answer = default.map_or_else(
        || "if [ \"$1\" = api ]; then echo 'HTTP 500' >&2; exit 1; fi".to_owned(),
        |branch| {
            format!(
                "if [ \"$1\" = api ]; then printf '%s' '{{\"default_branch\":\"{branch}\"}}'; \
                 exit 0; fi"
            )
        },
    );
    desk.gh_also(&answer);
}

/// Reviewer B5's medium: `github push` from a checkout on the default branch
/// pushed it with only the boundary check. While any board is listed, push
/// and pr-create refuse with `github::push::default_branch` before git
/// pushes, when the branch is GitHub's default or gh cannot name the
/// default. The twins: a change branch pushes while a board is listed, and
/// with no board listed the default branch pushes as before.
#[test]
fn while_any_board_is_listed_push_and_pr_create_refuse_the_default_branch_and_a_change_branch_pushes()
 {
    let desk = Desk::new();
    desk.list_boards(&[&desk.checkout()]);
    default_branch(&desk, Some("main"));
    let before = desk.remote_head("main");
    desk.commit("Add a lever");
    let pr = ["--title", "Add a lever", "--body", "Levers lift."];
    for (capability, flags) in [("push", &[][..]), ("pr-create", &pr[..])] {
        let (ran, document) = desk.call(capability, flags);
        assert_eq!(ran.code, 1, "{capability}: {document}");
        assert_eq!(
            document["code"], "github::push::default_branch",
            "{document}"
        );
        assert_eq!(desk.remote_head("main"), before, "{capability}");
    }
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    let sha = desk.commit("Add a handle");
    default_branch(&desk, None);
    let (ran, document) = desk.call("push", &[]);
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(
        document["code"], "github::push::default_branch",
        "{document}"
    );
    assert_eq!(desk.remote_head("feature"), None);
    default_branch(&desk, Some("main"));
    let (ran, document) = desk.call("push", &[]);
    assert_eq!(ran.code, 0, "{document}");
    assert_eq!(desk.remote_head("feature"), Some(sha));
    let twin = Desk::new();
    twin.list_boards(&[]);
    let head = twin.commit("Add a lever");
    let (ran, document) = twin.call("push", &[]);
    assert_eq!(ran.code, 0, "{document}");
    assert_eq!(twin.remote_head("main"), Some(head));
    assert_eq!(twin.gh_calls(), 0);
}

/// `changes.next` runs inside `github merge`, as the github plugin's call,
/// and read the owner's rounds as that plugin's effects, so a round the
/// owner signed of the changes plugin never counted there and no change in
/// a listed board could merge. With the board listed, a change in land on
/// the development flow whose approval the owner signed in a round merges,
/// beside its twin in
/// [`while_any_board_is_listed_merge_refuses_a_change_in_land_whose_carried_approval_is_unsigned`],
/// whose approval no round covers.
#[test]
fn with_a_board_listed_merge_counts_a_round_the_owner_signed_for_the_carried_approval() {
    let desk = labelled_in("land");
    super::merge::pulls(&desk, true);
    desk.list_boards(&[desk.personal.workdir()]);
    let missing = merge_misses(&desk);
    assert!(missing.contains(&json!("owner-approval")), "{missing:?}");
    sign_the_approval(&desk);
    assert_eq!(merge_misses(&desk), Vec::<Value>::new());
    assert_eq!(desk.record(CHANGE).unwrap()["phase"], "done");
}

/// Makes the stub gh answer `gh api repos/octo/widgets` with `main` as the
/// default branch and every other repository with `trunk`.
fn default_branch_by_repository(desk: &Desk) {
    desk.gh_also(
        "if [ \"$1\" = api ]; then case \"$2\" in \
         repos/octo/widgets) printf '%s' '{\"default_branch\":\"main\"}';; \
         *) printf '%s' '{\"default_branch\":\"trunk\"}';; esac; exit 0; fi",
    );
}

/// Reviewers A6 and B6: an `insteadOf` alias made `github push` ask GitHub
/// about the repository origin names as configured, whose default branch
/// is another, while git pushed to the repository the alias leads to. The
/// desk's bare remote stands for the listed repository, whose default is
/// main. While a board is listed, push now also asks the repository git
/// pushes to for its default branch, so main is refused and the remote
/// does not move. The twin: under the same alias a change branch pushes.
#[test]
fn while_any_board_is_listed_push_through_an_insteadof_alias_refuses_the_default_branch_it_reaches_and_pushes_a_change_branch()
 {
    let desk = Desk::new();
    desk.list_boards(&[&desk.checkout()]);
    default_branch_by_repository(&desk);
    let elsewhere = "https://github.com/octo/elsewhere.git";
    let checkout = desk.checkout();
    desk.git(&checkout, &["remote", "set-url", "origin", elsewhere]);
    let rewrite = format!("url.{}.insteadOf", desk.remote().display());
    desk.git(&checkout, &["config", "--add", &rewrite, elsewhere]);
    let before = desk.remote_head("main");
    desk.commit("Add a lever");
    let (ran, document) = desk.call("push", &[]);
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(
        document["code"], "github::push::default_branch",
        "{document}"
    );
    assert_eq!(desk.remote_head("main"), before);
    desk.git(&checkout, &["switch", "-q", "-c", "feature"]);
    let sha = desk.commit("Add a handle");
    let (ran, document) = desk.call("push", &[]);
    assert_eq!(ran.code, 0, "{document}");
    assert_eq!(desk.remote_head("feature"), Some(sha));
}

/// Reviewer A6's low: `github merge --change` merged the `--number` it was
/// given without checking that the change records that pull request.
/// While a board is listed, a number the change's pulls do not name is
/// refused with `github::merge::other_pull` before gh merges, and the
/// change stays in land. The twins: the change's own pull request 12
/// merges, and with no board listed number 99 merges as before.
#[test]
fn while_any_board_is_listed_merge_of_a_change_refuses_a_number_its_pulls_do_not_name_and_merges_its_own()
 {
    let desk = labelled_in("land");
    super::merge::pulls(&desk, true);
    desk.list_boards(&[desk.personal.workdir()]);
    sign_the_approval(&desk);
    let mut other = merging("Add a lever", "Levers lift.", &["--change", CHANGE]);
    other[1] = "99";
    let (ran, document) = desk.call("merge", &other);
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(document["code"], "github::merge::other_pull", "{document}");
    assert_eq!(desk.gh_calls(), 0);
    assert_eq!(desk.record(CHANGE).unwrap()["phase"], "land");
    assert_eq!(merge_misses(&desk), Vec::<Value>::new());
    assert_eq!(desk.record(CHANGE).unwrap()["phase"], "done");
    let twin = labelled_in("land");
    super::merge::pulls(&twin, true);
    twin.list_boards(&[]);
    let (ran, document) = twin.call("merge", &other);
    assert_eq!(ran.code, 0, "{document}");
    let merged = twin.gh_file("gh-merge-argv.txt");
    assert!(merged.lines().any(|line| line == "99"), "{merged}");
}

/// The recovery text of a refused `github merge` of the change, with the
/// checks it misses.
fn merge_refusal(desk: &Desk) -> (Value, String) {
    let (ran, document) = desk.call(
        "merge",
        &merging("Add a lever", "Levers lift.", &["--change", CHANGE]),
    );
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(document["code"], "github::merge::gate", "{document}");
    let hint = document["recovery"]["text"].as_str().unwrap_or_default();
    (document["fields"]["missing"].clone(), hint.to_owned())
}

/// Reviewer A8's fourth low: when the owner's file lists another board and
/// not the one that holds the change, `changes round` asks nothing for its
/// records, yet merge reads every board on, so only the owner's Touch ID
/// approval through `changes.approve` can clear owner-approval and
/// signed-approval. Merge's recovery now names only that. The twin: with
/// the change's own board listed, the round asks and the recovery offers it.
#[test]
fn with_only_another_board_listed_merge_names_only_changes_approve_and_with_its_board_listed_a_round()
 {
    let desk = labelled_in("land");
    desk.list_boards(&[&desk.checkout()]);
    let asked = desk.run_in(
        &desk.checkout(),
        &[
            "--personal",
            "--json",
            "call",
            "changes.round",
            "--records=/decisions/plan",
        ],
        &[],
    );
    let document = json(&asked);
    assert_eq!(asked.code, 0, "{document}");
    assert_eq!(
        document["data"]["output"]["not_required"],
        json!(["/decisions/plan"]),
        "{document}"
    );
    let (missing, hint) = merge_refusal(&desk);
    for check in ["owner-approval", "signed-approval"] {
        assert!(
            missing.as_array().unwrap().contains(&json!(check)),
            "{missing}"
        );
    }
    assert!(
        hint.contains(&format!("changes.approve --path {CHANGE}")),
        "{hint}"
    );
    assert!(!hint.contains("changes round --records"), "{hint}");
    assert!(!hint.contains("board changes ask"), "{hint}");
    let twin = labelled_in("land");
    twin.list_boards(&[twin.personal.workdir()]);
    let (missing, hint) = merge_refusal(&twin);
    assert!(
        missing
            .as_array()
            .unwrap()
            .contains(&json!("owner-approval")),
        "{missing}"
    );
    assert!(hint.contains("changes round --records"), "{hint}");
    assert!(
        hint.contains(&format!("changes.approve --path {CHANGE}")),
        "{hint}"
    );
}
