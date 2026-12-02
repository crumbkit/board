//! `here`: the workspace that holds the caller's directory and its joins,
//! or a null workspace outside every one, without a refusal.

use board_scenario::{Item, Scenario};
use serde_json::json;

use super::host::{Answer, LIVE, MACHINE, Real, id, row};
use super::join;
use super::projects::project_join;
use crate::here::here;

/// A tree with the workspace `fix-login` and a directory outside it, and
/// the workspace's root.
fn tree() -> (Scenario, String) {
    let tree = Scenario::new();
    tree.write("ws/fix-login/board/.keep", Item::File(""))
        .write("elsewhere/.keep", Item::File(""));
    let root = tree.workdir().join("ws/fix-login").display().to_string();
    (tree, root)
}

/// A host called from `directory` holding a change join and two project
/// joins of `fix-login` with id `a`, a project join holding an older id,
/// and another workspace's project join.
fn joined(directory: std::path::PathBuf, root: &str) -> Real {
    let host = Real::new().caller(directory);
    host.write(
        "/places/quokka/fix-login/changes/fix-login",
        &join(&json!({"workspace_id": id('a')})),
    );
    for name in ["board", "flare"] {
        host.write(
            &format!("/places/quokka/fix-login/projects/{name}"),
            &project_join(&json!({"project": format!("/projects/{name}.md")})),
        );
    }
    host.write(
        "/places/quokka/fix-login/projects/old",
        &project_join(&json!({"project": "/projects/old.md", "workspace_id": id('c')})),
    );
    host.write(
        "/places/quokka/other/projects/board",
        &project_join(&json!({"workspace": "/places/quokka/other"})),
    );
    host.mxv(
        &[
            row("fix-login", root, Some(&id('a'))),
            row("other", "/w/other", Some(&id('a'))),
        ],
        &[],
    );
    host
}

#[test]
fn here_from_inside_a_workspace_returns_it_with_its_change_and_project_joins() {
    let (tree, root) = tree();
    let host = joined(tree.workdir().join("ws/fix-login/board"), &root);
    let output = here(&host, &json!({})).unwrap();
    assert_eq!(
        output,
        json!({
            "machine": MACHINE,
            "workspace": "fix-login",
            "workspace_id": id('a'),
            "changes": [
                {"path": "/places/quokka/fix-login/changes/fix-login", "change": "/changes/fix-login"},
            ],
            "projects": [
                {"path": "/places/quokka/fix-login/projects/board", "name": "board", "project": "/projects/board.md"},
                {"path": "/places/quokka/fix-login/projects/flare", "name": "flare", "project": "/projects/flare.md"},
            ],
        })
    );
    assert_eq!(*host.runs.borrow(), [LIVE]);
    assert_eq!(host.puts.borrow().len(), 0);
}

#[test]
fn here_from_outside_every_workspace_returns_a_null_workspace_without_refusing() {
    let (tree, root) = tree();
    let host = joined(tree.workdir().join("elsewhere"), &root);
    assert_eq!(
        here(&host, &json!({})).unwrap(),
        json!({
            "machine": MACHINE,
            "workspace": null,
            "workspace_id": null,
            "changes": [],
            "projects": [],
        })
    );
    let host = Real::new();
    host.mxv(&[], &[]);
    assert_eq!(here(&host, &json!({})).unwrap()["workspace"], json!(null));
}

#[test]
fn here_with_mxv_failing_is_refused_with_mxvs_code_and_with_mxv_answering_is_not() {
    let (tree, root) = tree();
    let host = joined(tree.workdir().join("ws/fix-login/board"), &root);
    host.answer(LIVE, Answer::Missing);
    assert_eq!(
        here(&host, &json!({})).unwrap_err().code,
        "places::mxv::failed"
    );
    host.mxv(&[row("fix-login", &root, Some(&id('a')))], &[]);
    assert_eq!(here(&host, &json!({})).unwrap()["workspace"], "fix-login");
}

#[test]
fn here_in_a_workspace_mxv_prints_with_no_id_lists_no_joins_and_with_its_id_lists_them() {
    let (tree, root) = tree();
    let host = joined(tree.workdir().join("ws/fix-login/board"), &root);
    host.mxv(&[row("fix-login", &root, None)], &[]);
    let output = here(&host, &json!({})).unwrap();
    assert_eq!(
        (
            &output["workspace"],
            &output["workspace_id"],
            &output["projects"]
        ),
        (&json!("fix-login"), &json!(null), &json!([]))
    );
    host.mxv(&[row("fix-login", &root, Some(&id('a')))], &[]);
    let projects = &here(&host, &json!({})).unwrap()["projects"];
    assert_eq!(projects.as_array().unwrap().len(), 2);
}
