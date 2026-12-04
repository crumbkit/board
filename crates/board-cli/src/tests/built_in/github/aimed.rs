//! `pr-edit`, `comment` and `merge` name the repository they reach with
//! `--change` or `--repo`, and refuse before the boundary check and before
//! gh runs when neither is given or the one named is not the checkout's.

use super::desk::Desk;
use super::merge::{CHANGE, HEAD, REPO, TESTED, change, merging, pulls};
use super::*;

const PULL_URL: &str = "https://github.com/Octo/Widgets/pull/12";
const COMMENT_URL: &str = "https://github.com/Octo/Widgets/issues/7#issuecomment-1";
/// The repository of the second checkout [`Desk::gadgets`] mounts.
const GADGETS: &str = "octo/gadgets";

/// The flags of a call of `capability` that names no repository, and
/// readies gh's answer to it in `desk`.
fn unaimed(desk: &Desk, capability: &str) -> Vec<&'static str> {
    match capability {
        "pr-edit" => {
            desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
            vec!["--number", "12", "--body", "Levers lift."]
        }
        "comment" => {
            desk.gh_answers(&json!({"html_url": COMMENT_URL, "id": 1}), 0, "");
            vec!["--number", "7", "--body", "Looks good."]
        }
        _ => {
            pulls(desk, true);
            desk.gh_answers(&json!(""), 0, "");
            merging("Add a lever", "Levers lift.", &["--head", HEAD])
        }
    }
}

/// What a call that sent returns as `sent`, for `capability`.
fn sent_to(capability: &str) -> &'static str {
    match capability {
        "comment" => COMMENT_URL,
        "merge" => "https://github.com/octo/widgets/pull/12",
        _ => PULL_URL,
    }
}

/// `flags` followed by `extra`.
fn with<'a>(flags: &[&'a str], extra: &[&'a str]) -> Vec<&'a str> {
    let mut all = flags.to_vec();
    all.extend_from_slice(extra);
    all
}

/// Asserts the call of `capability` with `flags` sent, and returns its
/// output.
fn sends(desk: &Desk, capability: &str, flags: &[&str]) -> Value {
    let (ran, document) = desk.call(capability, flags);
    assert_eq!(
        (ran.code, &document["code"]),
        (0, &Value::Null),
        "{capability}: {document}"
    );
    let output = document["data"]["output"].clone();
    assert_eq!(output["sent"], sent_to(capability), "{capability}");
    output
}

/// Asserts the call of `capability` with `flags` was refused with `code`
/// and ran no gh, and returns the refusal.
fn refused_as(desk: &Desk, capability: &str, flags: &[&str], code: &str) -> Value {
    let (ran, document) = desk.call(capability, flags);
    assert_eq!(ran.code, 1, "{capability}: {document}");
    assert_eq!(document["code"], code, "{capability}: {document}");
    assert_eq!(desk.gh_calls(), 0, "{capability}");
    document
}

/// How many crossings the personal board holds.
fn crossings(desk: &Desk) -> usize {
    std::fs::read_dir(desk.personal.workdir().join("crossings")).map_or(0, Iterator::count)
}

#[test]
fn pr_edit_comment_and_merge_naming_no_repository_are_refused_unnamed_and_with_the_checkouts_repo_send()
 {
    for capability in ["pr-edit", "comment", "merge"] {
        let desk = Desk::new();
        let flags = unaimed(&desk, capability);
        let document = refused_as(&desk, capability, &flags, "github::repo::not_named");
        let hint = document["recovery"]["text"].as_str().unwrap_or_default();
        assert!(
            hint.contains("--change /changes/<name>") && hint.contains("--repo <owner>/<name>"),
            "{capability}: {document}"
        );
        assert_eq!(
            crossings(&desk),
            0,
            "{capability}: a refused call wrote a crossing"
        );

        sends(&desk, capability, &with(&flags, &["--repo", REPO]));
    }
}

#[test]
fn a_repo_other_than_the_checkouts_is_refused_differs_and_the_checkouts_own_is_sent() {
    for capability in ["pr-edit", "comment", "merge"] {
        let desk = Desk::new();
        let flags = unaimed(&desk, capability);
        let document = refused_as(
            &desk,
            capability,
            &with(&flags, &["--repo", GADGETS]),
            "github::repo::differs",
        );
        let fields = &document["fields"];
        assert_eq!(
            (
                &fields["change"],
                &fields["repo"],
                &fields["checkout"],
                &fields["expected"]
            ),
            (&Value::Null, &json!(GADGETS), &json!(REPO), &json!(GADGETS)),
            "{capability}: {document}"
        );

        sends(&desk, capability, &with(&flags, &["--repo", REPO]));
    }
}

#[test]
fn a_repo_github_would_not_name_is_refused_as_bad_input_and_a_plain_owner_and_name_is_sent() {
    for capability in ["pr-edit", "comment", "merge"] {
        let desk = Desk::new();
        let flags = unaimed(&desk, capability);
        // GitHub allows no `_` or `.` in an owner.
        refused_as(
            &desk,
            capability,
            &with(&flags, &["--repo", "octo_x./widgets"]),
            "board::plugin::bad_input",
        );

        sends(&desk, capability, &with(&flags, &["--repo", REPO]));
    }
}

/// A desk with the checkout of octo/gadgets mounted at /repos/gadgets and
/// the change at [`CHANGE`] in build on `mount`, or on no mount.
fn lever_mounted(mount: Option<&str>) -> Desk {
    let desk = Desk::new();
    desk.gadgets();
    change(&desk, "build", HEAD, TESTED);
    let mut record = desk.record(CHANGE).unwrap();
    match mount {
        Some(mount) => record["mount"] = json!(mount),
        None => {
            record.as_object_mut().unwrap().remove("mount");
        }
    }
    desk.write(&format!("{CHANGE}.json"), &record.to_string());
    desk
}

/// The refusal of a route given a change on /repos/gadgets from the
/// checkout of octo/widgets, which runs no gh.
fn aimed_elsewhere(desk: &Desk, capability: &str, flags: &[&str]) {
    let document = refused_as(desk, capability, flags, "github::repo::differs");
    let fields = &document["fields"];
    assert_eq!(
        (
            &fields["change"],
            &fields["repo"],
            &fields["mount"],
            &fields["checkout"],
            &fields["expected"]
        ),
        (
            &json!(CHANGE),
            &Value::Null,
            &json!("/repos/gadgets"),
            &json!(REPO),
            &json!(GADGETS)
        ),
        "{document}"
    );
    let message = document["message"].as_str().unwrap();
    assert!(
        message.contains(GADGETS) && message.contains(REPO),
        "{message}"
    );
}

#[test]
fn pr_edit_given_a_change_of_another_repository_is_refused_and_one_of_this_repository_is_sent() {
    let flags = [
        "--number",
        "12",
        "--body",
        "Levers lift.",
        "--change",
        CHANGE,
    ];
    let desk = lever_mounted(Some("/repos/gadgets"));
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    aimed_elsewhere(&desk, "pr-edit", &flags);

    let desk = lever_mounted(Some("/repos/widgets"));
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    sends(&desk, "pr-edit", &flags);
    assert_eq!(desk.gh_argv()[3], "repos/octo/widgets/pulls/12");
}

#[test]
fn a_comment_given_a_change_of_another_repository_is_refused_and_one_of_this_repository_is_posted()
{
    let flags = ["--number", "7", "--body", "Looks good.", "--change", CHANGE];
    let desk = lever_mounted(Some("/repos/gadgets"));
    desk.gh_answers(&json!({"html_url": COMMENT_URL, "id": 1}), 0, "");
    aimed_elsewhere(&desk, "comment", &flags);

    let desk = lever_mounted(Some("/repos/widgets"));
    desk.gh_answers(&json!({"html_url": COMMENT_URL, "id": 1}), 0, "");
    sends(&desk, "comment", &flags);
}

#[test]
fn a_change_and_a_repo_naming_different_repositories_are_refused_and_naming_the_same_one_are_sent()
{
    let flags = [
        "--number",
        "12",
        "--body",
        "Levers lift.",
        "--change",
        CHANGE,
    ];
    let desk = lever_mounted(Some("/repos/widgets"));
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    let document = refused_as(
        &desk,
        "pr-edit",
        &with(&flags, &["--repo", GADGETS]),
        "github::repo::differs",
    );
    let fields = &document["fields"];
    assert_eq!(
        (&fields["change"], &fields["repo"], &fields["expected"]),
        (&json!(CHANGE), &json!(GADGETS), &json!(REPO)),
        "{document}"
    );

    sends(&desk, "pr-edit", &with(&flags, &["--repo", REPO]));
}

#[test]
fn a_change_on_no_mount_names_no_repository_and_is_refused_unnamed_and_with_repo_is_sent() {
    let flags = [
        "--number",
        "12",
        "--body",
        "Levers lift.",
        "--change",
        CHANGE,
    ];
    let desk = lever_mounted(None);
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    let document = refused_as(&desk, "pr-edit", &flags, "github::repo::not_named");
    assert_eq!(document["fields"]["change"], CHANGE, "{document}");

    sends(&desk, "pr-edit", &with(&flags, &["--repo", REPO]));
}

#[test]
fn a_change_whose_mount_cannot_be_read_warns_unchecked_and_one_whose_mount_is_read_does_not() {
    let flags = [
        "--number",
        "12",
        "--body",
        "Levers lift.",
        "--change",
        CHANGE,
    ];
    for (mount, warned) in [("/repos/missing", true), ("/repos/widgets", false)] {
        let desk = lever_mounted(Some(mount));
        desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
        let (ran, document) = desk.call("pr-edit", &flags);
        assert_eq!(ran.code, 0, "{mount}: {document}");
        let stderr = text(&ran.stderr);
        assert_eq!(
            stderr.contains("github::repo::unchecked: "),
            warned,
            "{mount}: {stderr}"
        );
        assert_eq!(desk.gh_calls(), 1, "{mount}");
    }
}

#[test]
fn a_change_whose_mount_cannot_be_read_with_a_repo_of_another_repository_is_refused_differs_and_with_the_checkouts_is_sent()
 {
    let flags = [
        "--number",
        "12",
        "--body",
        "Levers lift.",
        "--change",
        CHANGE,
    ];
    let desk = lever_mounted(Some("/repos/missing"));
    desk.gh_answers(&json!({"html_url": PULL_URL, "number": 12}), 0, "");
    let document = refused_as(
        &desk,
        "pr-edit",
        &with(&flags, &["--repo", GADGETS]),
        "github::repo::differs",
    );
    let fields = &document["fields"];
    assert_eq!(
        (
            &fields["change"],
            &fields["repo"],
            &fields["checkout"],
            &fields["expected"]
        ),
        (
            &json!(CHANGE),
            &json!(GADGETS),
            &json!(REPO),
            &json!(GADGETS)
        ),
        "{document}"
    );

    sends(&desk, "pr-edit", &with(&flags, &["--repo", REPO]));
}
