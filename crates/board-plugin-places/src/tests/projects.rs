//! `attach-project` and `detach-project` over a real board: the join each
//! writes or removes, and each refusal beside a twin that differs in one
//! value.

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::host::{LIVE, MACHINE, Real, id, row};
use crate::attach::attach;
use crate::projects::{attach_project, detach_project};

const JOIN: &str = "/places/quokka/fix-login/projects/board";

/// The schema of a project, which the projects plugin ships.
const PROJECT_SCHEMA: &str =
    include_str!("../../../board-plugin-projects/types/projects/project/v1.schema.json");

/// Writes the project schema and a `projects/project/v1` record at
/// `/projects/<name>.md` titled `title`.
pub(crate) fn project(host: &Real, name: &str, title: &str) {
    host.board.write(
        ".board/types/projects/project/v1.schema.json",
        Item::File(PROJECT_SCHEMA),
    );
    host.board.write(
        &format!("projects/{name}.md"),
        Item::File(&format!(
            "---\n$type: \"projects/project/v1\"\ntitle: \"{title}\"\nstatus: \"active\"\n---\n# {title}\n"
        )),
    );
}

/// Writes a folder project: `/projects/<name>/` holding a note, with no
/// record at `/projects/<name>.md`.
pub(crate) fn folder(host: &Real, name: &str) {
    host.board.write(
        &format!("projects/{name}/notes.md"),
        Item::File("# Notes\n"),
    );
}

/// A project join as `attach-project` writes it, with `fields` added or
/// replacing its own.
pub(crate) fn project_join(fields: &Value) -> Value {
    let mut record = json!({
        "$type": "places/workspace-project/v1",
        "workspace": "/places/quokka/fix-login",
        "project": "/projects/board.md",
        "workspace_id": id('a'),
        "since": "2026-11-20T09:00:00Z",
    });
    for (name, value) in fields.as_object().unwrap() {
        record[name] = value.clone();
    }
    record
}

/// A host with the project `/projects/board.md` and a live workspace
/// `fix-login` with id `a`.
fn ready() -> Real {
    let host = Real::new();
    project(&host, "board", "Board");
    host.mxv(&[row("fix-login", "/w/fix-login", Some(&id('a')))], &[]);
    host
}

fn code(result: Result<Value, board_ops::PluginError>) -> String {
    result.unwrap_err().code
}

#[test]
fn attach_project_writes_the_join_with_the_workspaces_id_and_who_attached_it() {
    let host = ready();
    let output = attach_project(
        &host,
        &json!({"project": "board", "workspace": "fix-login", "program": "claude-code"}),
    )
    .unwrap();
    assert_eq!(
        output,
        json!({
            "path": JOIN,
            "machine": MACHINE,
            "workspace": "fix-login",
            "project": "/projects/board.md",
            "workspace_id": id('a'),
            "written": true,
            "replaced": false,
        })
    );
    assert_eq!(
        host.record(JOIN).unwrap(),
        project_join(&json!({"by": {"program": "claude-code"}}))
    );
    assert_eq!(host.puts.borrow()[0]["expect"], "none");
    assert_eq!(*host.runs.borrow(), [LIVE]);
}

#[test]
fn attach_project_from_inside_a_workspace_writes_the_join_and_from_outside_is_refused_unless_it_names_one()
 {
    let tree = Scenario::new();
    tree.write("ws/fix-login/board/.keep", Item::File(""))
        .write("elsewhere/.keep", Item::File(""));
    let root = tree.workdir().join("ws/fix-login").display().to_string();
    let host = Real::new().caller(tree.workdir().join("elsewhere"));
    project(&host, "board", "Board");
    host.mxv(&[row("fix-login", &root, Some(&id('a')))], &[]);
    let refused = attach_project(&host, &json!({"project": "board"})).unwrap_err();
    assert_eq!(refused.code, "places::workspace::outside");
    let named = json!({"project": "board", "workspace": "fix-login"});
    assert_eq!(attach_project(&host, &named).unwrap()["path"], JOIN);

    let host = Real::new().caller(tree.workdir().join("ws/fix-login/board"));
    project(&host, "board", "Board");
    host.mxv(&[row("fix-login", &root, Some(&id('a')))], &[]);
    assert_eq!(
        attach_project(&host, &json!({"project": "board"})).unwrap()["path"],
        JOIN
    );
}

#[test]
fn attach_project_to_a_missing_project_is_refused_and_a_record_or_a_folder_project_is_written() {
    let host = ready();
    folder(&host, "spaces");
    let refused = attach_project(
        &host,
        &json!({"project": "nowhere", "workspace": "fix-login"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "places::project::not_found");
    assert_eq!(refused.fields["project"], "/projects/nowhere.md");
    assert!(
        refused.message.contains("board ls /projects"),
        "{}",
        refused.message
    );
    assert_eq!(host.puts.borrow().len(), 0);

    let record = json!({"project": "board", "workspace": "fix-login"});
    assert_eq!(attach_project(&host, &record).unwrap()["written"], true);
    let folder = json!({"project": "spaces", "workspace": "fix-login"});
    let written = attach_project(&host, &folder).unwrap();
    assert_eq!(
        (&written["path"], &written["project"]),
        (
            &json!("/places/quokka/fix-login/projects/spaces"),
            &json!("/projects/spaces.md")
        )
    );
    assert!(
        host.record("/places/quokka/fix-login/projects/spaces")
            .is_some()
    );
}

#[test]
fn attach_project_to_a_record_of_another_type_is_refused_and_to_a_project_record_is_admitted() {
    let host = ready();
    host.board.write(
        "projects/odd.md",
        Item::File("---\n$type: \"board/config/v1\"\n---\n"),
    );
    let refused =
        attach_project(&host, &json!({"project": "odd", "workspace": "fix-login"})).unwrap_err();
    assert_eq!(refused.code, "places::project::wrong_type");
    assert_eq!(refused.fields["project"], "/projects/odd.md");
    assert_eq!(host.puts.borrow().len(), 0);
    let admitted = json!({"project": "board", "workspace": "fix-login"});
    assert_eq!(attach_project(&host, &admitted).unwrap()["written"], true);
}

#[test]
fn a_slug_and_a_project_path_write_the_same_join_and_another_path_is_bad_input() {
    let host = ready();
    let slug = attach_project(
        &host,
        &json!({"project": "board", "workspace": "fix-login"}),
    )
    .unwrap();
    let path = attach_project(
        &host,
        &json!({"project": "/projects/board.md", "workspace": "fix-login"}),
    )
    .unwrap();
    assert_eq!(slug["path"], path["path"]);
    assert_eq!(path["written"], false);
    for given in [
        "/changes/board",
        "/projects/board",
        "Board",
        "/projects/a/b.md",
    ] {
        let refused = attach_project(&host, &json!({"project": given, "workspace": "fix-login"}))
            .unwrap_err();
        assert_eq!(refused.code, "places::call::bad_input", "{given}");
        assert_eq!(refused.fields["project"], given);
    }
    assert_eq!(host.puts.borrow().len(), 1);
}

#[test]
fn attach_project_again_writes_nothing_and_a_new_workspace_id_replaces_the_join() {
    let host = ready();
    let input = json!({"project": "board", "workspace": "fix-login"});
    attach_project(&host, &input).unwrap();
    let again = attach_project(&host, &input).unwrap();
    assert_eq!(
        (&again["written"], &again["replaced"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(host.puts.borrow().len(), 1);
    host.mxv(&[row("fix-login", "/w/fix-login", Some(&id('b')))], &[]);
    let replaced = attach_project(&host, &input).unwrap();
    assert_eq!(
        (&replaced["written"], &replaced["replaced"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(host.record(JOIN).unwrap()["workspace_id"], id('b'));
    assert!(host.puts.borrow()[1]["expect"].as_str().unwrap().len() >= 40);
}

#[test]
fn attach_project_to_a_workspace_with_no_id_is_refused_and_with_an_id_is_admitted() {
    let host = ready();
    host.mxv(&[row("fix-login", "/w/fix-login", None)], &[]);
    let input = json!({"project": "board", "workspace": "fix-login"});
    assert_eq!(
        code(attach_project(&host, &input)),
        "places::workspace::no_id"
    );
    assert_eq!(host.puts.borrow().len(), 0);
    host.mxv(&[row("fix-login", "/w/fix-login", Some(&id('a')))], &[]);
    assert_eq!(attach_project(&host, &input).unwrap()["written"], true);
}

#[test]
fn one_workspace_joins_several_projects_and_a_change_of_the_same_name() {
    let host = ready();
    project(&host, "flare", "Flare");
    host.change("/changes/board", "build");
    for name in ["board", "flare"] {
        let input = json!({"project": name, "workspace": "fix-login"});
        assert_eq!(attach_project(&host, &input).unwrap()["written"], true);
    }
    let change = json!({"change": "/changes/board", "workspace": "fix-login"});
    assert_eq!(
        attach(&host, &change).unwrap()["path"],
        "/places/quokka/fix-login/changes/board"
    );
    assert!(host.record(JOIN).is_some());
    assert!(
        host.record("/places/quokka/fix-login/projects/flare")
            .is_some()
    );
    assert!(
        host.record("/places/quokka/fix-login/changes/board")
            .is_some()
    );
}

#[test]
fn attach_project_over_a_held_join_it_cannot_read_is_refused_and_over_a_whole_one_is_not() {
    let host = ready();
    host.write(JOIN, &json!({"$type": "places/workspace-project/v1"}));
    let input = json!({"project": "board", "workspace": "fix-login"});
    let refused = attach_project(&host, &input).unwrap_err();
    assert_eq!(refused.code, "places::record::unreadable");
    assert_eq!(refused.fields["path"], JOIN);
    host.write(JOIN, &project_join(&json!({})));
    assert_eq!(attach_project(&host, &input).unwrap()["written"], false);
}

#[test]
fn detach_project_removes_the_join_and_a_second_run_reports_false() {
    let host = ready();
    let input = json!({"project": "board", "workspace": "fix-login"});
    attach_project(&host, &input).unwrap();
    assert_eq!(
        detach_project(&host, &input).unwrap(),
        json!({"path": JOIN, "removed": true})
    );
    assert_eq!(host.record(JOIN), None);
    assert_eq!(
        detach_project(&host, &input).unwrap(),
        json!({"path": JOIN, "removed": false})
    );
}

#[test]
fn detach_project_with_a_workspace_runs_no_mxv_and_without_one_asks_mxv_which_holds_the_caller() {
    let host = Real::new();
    host.write(JOIN, &project_join(&json!({})));
    let input = json!({"project": "/projects/board.md", "workspace": "fix-login"});
    assert_eq!(detach_project(&host, &input).unwrap()["removed"], true);
    assert_eq!(host.runs.borrow().len(), 0);

    let tree = Scenario::new();
    tree.write("ws/fix-login/board/.keep", Item::File(""));
    let root = tree.workdir().join("ws/fix-login").display().to_string();
    let host = Real::new().caller(tree.workdir().join("ws/fix-login/board"));
    host.write(JOIN, &project_join(&json!({})));
    host.mxv(&[row("fix-login", &root, None)], &[]);
    let removed = detach_project(&host, &json!({"project": "board"})).unwrap();
    assert_eq!(removed["removed"], true);
    assert_eq!(*host.runs.borrow(), [LIVE]);
}

#[test]
fn detach_project_with_a_bad_project_is_bad_input_and_with_a_slug_is_admitted() {
    let host = Real::new();
    host.write(JOIN, &project_join(&json!({})));
    let refused = detach_project(
        &host,
        &json!({"project": "/changes/board", "workspace": "fix-login"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "places::call::bad_input");
    let input = json!({"project": "board", "workspace": "fix-login"});
    assert_eq!(detach_project(&host, &input).unwrap()["removed"], true);
}

#[test]
fn detach_project_over_a_held_join_it_cannot_read_is_refused_and_over_a_whole_one_is_not() {
    let host = Real::new();
    host.write(JOIN, &json!({"$type": "places/workspace-project/v1"}));
    let input = json!({"project": "board", "workspace": "fix-login"});
    assert_eq!(
        code(detach_project(&host, &input)),
        "places::record::unreadable"
    );
    host.write(JOIN, &project_join(&json!({})));
    assert_eq!(detach_project(&host, &input).unwrap()["removed"], true);
}
