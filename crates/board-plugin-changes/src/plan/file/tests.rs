//! A plan kept in a repository file, read from real git repositories: the
//! reader gives the file's text only at a head that holds the blob the plan
//! record names. Each refusal has an admitted twin that asserts the code.

use serde_json::json;

use super::{
    FILE_DIFFERS, FILE_MISSING, IN_FILE, NO_HEAD, PlanFile, at_head, blob_text, checked,
    not_amendable, note,
};
use crate::gates::tests::review_head::Repo;

const CHANGE: &str = "/changes/c";
const FILE: &str = "/repos/x/docs/plans/p.md";
const PLAN: &str = "# P\n\n## Outcome\n\nA suite stops.\n";

/// A repository whose head commits [`PLAN`] at docs/plans/p.md, and that
/// head.
fn planned(name: &str) -> (Repo, String) {
    let repo = Repo::new(&format!("plan-file-{name}"));
    let head = repo.commit("docs/plans/p.md", PLAN, "plan");
    (repo, head)
}

#[test]
fn a_file_at_the_head_gives_its_blob_and_text() {
    let (repo, head) = planned("written");
    let (file, text) = at_head(&repo.host, &repo.mounted(""), CHANGE, Some(&head), FILE).unwrap();
    assert_eq!(text, PLAN);
    assert_eq!(file.path, FILE);
    assert_eq!(file.blob, repo.git(&["rev-parse", "HEAD:docs/plans/p.md"]));
}

#[test]
fn a_change_with_no_head_is_refused_and_one_with_a_head_is_read() {
    let (repo, head) = planned("no-head");
    let at = repo.mounted("");
    let refused = at_head(&repo.host, &at, CHANGE, None, FILE).unwrap_err();
    assert_eq!(refused.code, NO_HEAD);
    assert!(
        refused
            .detail
            .contains("board changes attach --path /changes/c --head <commit>"),
        "{}",
        refused.detail
    );
    assert!(at_head(&repo.host, &at, CHANGE, Some(&head), FILE).is_ok());
}

#[test]
fn a_file_the_head_does_not_hold_is_refused_and_one_it_holds_is_read() {
    let (repo, head) = planned("missing");
    let at = repo.mounted("");
    let absent = "/repos/x/docs/plans/other.md";
    let refused = at_head(&repo.host, &at, CHANGE, Some(&head), absent).unwrap_err();
    assert_eq!(refused.code, FILE_MISSING);
    assert!(refused.detail.contains(absent), "{}", refused.detail);
    assert!(refused.detail.contains(&head), "{}", refused.detail);
    assert!(at_head(&repo.host, &at, CHANGE, Some(&head), FILE).is_ok());
}

#[test]
fn a_directory_is_no_plan_file_and_a_file_in_it_is() {
    let (repo, head) = planned("directory");
    let at = repo.mounted("");
    let refused = at_head(&repo.host, &at, CHANGE, Some(&head), "/repos/x/docs/plans").unwrap_err();
    assert_eq!(refused.code, FILE_MISSING);
    assert!(at_head(&repo.host, &at, CHANGE, Some(&head), FILE).is_ok());
}

#[test]
fn a_path_that_leaves_the_mount_or_climbs_out_of_it_is_refused_and_a_plain_one_is_read() {
    let (repo, head) = planned("climbs");
    let at = repo.mounted("");
    for path in [
        "/repos/y/docs/plans/p.md",
        "/repos/x/../x/docs/plans/p.md",
        "/repos/x/docs/./plans/p.md",
        "/repos/x/docs//plans/p.md",
    ] {
        let refused = at_head(&repo.host, &at, CHANGE, Some(&head), path).unwrap_err();
        assert_eq!(refused.code, FILE_MISSING, "{path}");
    }
    assert!(at_head(&repo.host, &at, CHANGE, Some(&head), FILE).is_ok());
}

#[test]
fn a_head_the_clone_lacks_is_refused_with_a_fetch_hint_and_a_fetched_one_is_read() {
    let (repo, head) = planned("unfetched");
    let at = repo.mounted("");
    let unknown = "1234567890abcdef1234567890abcdef12345678";
    let refused = at_head(&repo.host, &at, CHANGE, Some(unknown), FILE).unwrap_err();
    assert_eq!(refused.code, FILE_MISSING);
    assert!(
        refused
            .detail
            .contains("fetch 1234567890abcdef1234567890abcdef12345678"),
        "{}",
        refused.detail
    );
    assert!(at_head(&repo.host, &at, CHANGE, Some(&head), FILE).is_ok());
}

#[test]
fn a_mount_that_shows_a_directory_reads_the_file_under_it() {
    let repo = Repo::new("plan-file-prefix");
    let head = repo.commit("sub/docs/plans/p.md", PLAN, "plan");
    let (file, text) =
        at_head(&repo.host, &repo.mounted("sub/"), CHANGE, Some(&head), FILE).unwrap();
    assert_eq!(text, PLAN);
    assert_eq!(
        file.blob,
        repo.git(&["rev-parse", "HEAD:sub/docs/plans/p.md"])
    );
}

#[test]
fn the_plan_is_read_at_the_head_that_holds_its_blob_and_not_after_an_edit() {
    let (repo, head) = planned("differs");
    let at = repo.mounted("");
    let (file, _) = at_head(&repo.host, &at, CHANGE, Some(&head), FILE).unwrap();
    assert_eq!(
        checked(&repo.host, &at, CHANGE, Some(&head), &file),
        Ok(PLAN.to_owned())
    );
    let edited = PLAN.replace("stops.", "stops and retries.");
    let later = repo.commit("docs/plans/p.md", &edited, "edit");
    let now = repo.git(&["rev-parse", "HEAD:docs/plans/p.md"]);
    let refused = checked(&repo.host, &at, CHANGE, Some(&later), &file).unwrap_err();
    assert_eq!(refused.code, FILE_DIFFERS);
    for named in [file.blob.as_str(), now.as_str(), later.as_str()] {
        assert!(
            refused.detail.contains(named),
            "{named}: {}",
            refused.detail
        );
    }
}

#[test]
fn the_checked_reader_refuses_no_head_and_a_deleted_file_beside_a_head_that_holds_it() {
    let (repo, head) = planned("checked");
    let at = repo.mounted("");
    let (file, _) = at_head(&repo.host, &at, CHANGE, Some(&head), FILE).unwrap();
    let none = checked(&repo.host, &at, CHANGE, None, &file).unwrap_err();
    assert_eq!(none.code, NO_HEAD);
    repo.git(&["rm", "-q", "docs/plans/p.md"]);
    repo.git(&["commit", "-q", "-m", "drop"]);
    let dropped = repo.git(&["rev-parse", "HEAD"]);
    let gone = checked(&repo.host, &at, CHANGE, Some(&dropped), &file).unwrap_err();
    assert_eq!(gone.code, FILE_MISSING);
    assert_eq!(
        checked(&repo.host, &at, CHANGE, Some(&head), &file),
        Ok(PLAN.to_owned())
    );
}

#[test]
fn an_earlier_blob_is_read_after_the_file_moves_on_and_an_unknown_one_is_not() {
    let (repo, _) = planned("blob");
    let at = repo.mounted("");
    let blob = repo.git(&["rev-parse", "HEAD:docs/plans/p.md"]);
    repo.commit("docs/plans/p.md", "# Later\n", "edit");
    assert_eq!(blob_text(&repo.host, &at, &blob), Some(PLAN.to_owned()));
    let unknown = "1234567890abcdef1234567890abcdef12345678";
    assert_eq!(blob_text(&repo.host, &at, unknown), None);
    assert_eq!(blob_text(&repo.host, &at, "--version"), None);
    let tree = repo.git(&["rev-parse", "HEAD^{tree}"]);
    assert_eq!(blob_text(&repo.host, &at, &tree), None);
}

#[test]
fn the_note_names_the_file_and_its_blob_in_two_lines() {
    let file = PlanFile {
        path: FILE.to_owned(),
        blob: "ab".repeat(20),
    };
    let written = note(&file);
    assert_eq!(written.lines().count(), 2, "{written}");
    assert!(
        written.contains(FILE) && written.contains(&file.blob),
        "{written}"
    );
    let command = format!("`git cat-file -p {}`", file.blob);
    assert!(written.contains(&command), "{written}");
}

#[test]
fn plan_amend_refuses_a_file_plan_and_takes_a_board_plan() {
    let file = PlanFile {
        path: FILE.to_owned(),
        blob: "ab".repeat(20),
    };
    let refused = not_amendable(CHANGE, Some(&file)).unwrap_err();
    assert_eq!(refused.code, IN_FILE);
    assert_eq!(refused.fields.get("file"), Some(&json!(FILE)));
    assert!(refused.message.contains("commit"), "{}", refused.message);
    assert!(not_amendable(CHANGE, None).is_ok());
}
