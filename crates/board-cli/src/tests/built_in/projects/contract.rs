//! The fields Flightdeck's project pages read from `list` and `show`, on a
//! board holding the records of Flightdeck's own contract test: a realm
//! `home`, its child `tool` and `tool`'s paused child `old`. `tool` names
//! a repository record, two root tasks, one of which no file holds, a task
//! below the first, a waiting question with two options, a typed question
//! whose option approves a plan, a decision and a Markdown file in its
//! folder. Beside them this test writes an answered question and its
//! answer, so the answers section has a row to read.

use super::*;

/// The records Flightdeck's contract test writes, by path below the board.
const RECORDS: &[(&str, &str)] = &[
    (
        "projects/home.md",
        "---\n$type: projects/project/v1\ntitle: Home\nstatus: active\n---\n# Home\n",
    ),
    (
        "projects/tool.md",
        "---\n$type: projects/project/v1\ntitle: The tool ships\nstatus: active\nparent: /projects/home.md\nrepositories: [\"/repositories/crumbkit/tool\"]\ntasks: [\"/tasks/release.md\", \"/tasks/gone.md\"]\n---\n# The tool ships\n\nThe brief.\n",
    ),
    (
        "projects/old.md",
        "---\n$type: projects/project/v1\ntitle: Old work\nstatus: paused\nreason: Waits on the tool\nparent: /projects/tool.md\n---\n",
    ),
    (
        "repositories/crumbkit/tool.json",
        r#"{"$type": "board/repo/v2", "remote": "crumbkit/tool"}"#,
    ),
    (
        "tasks/release.md",
        "---\n$type: tasks/task/v3\ntitle: Release the tool\nstatus: open\n---\n",
    ),
    (
        "tasks/installer.md",
        "---\n$type: tasks/task/v3\ntitle: Finish the installer\nstatus: done\nparent: /tasks/release.md\n---\n",
    ),
    (
        "projects/tool/decisions/plugin.json",
        r#"{"$type": "plans/decision/v1", "decision": "Ship a plugin", "why": "One record", "by": {"session": "local_0a1b"}, "decided": "2026-11-30T09:00:00Z"}"#,
    ),
    (
        "projects/tool/questions/way.json",
        r#"{"$type": "plans/question/v1", "question": "Which way?", "by": {"session": "local_0a1b"}, "asked": "2026-11-30T10:00:00Z", "status": "open", "options": [{"id": "a", "text": "This way"}, {"id": "b", "text": "That way"}], "recommendation": "a", "why": "It is shorter."}"#,
    ),
    (
        "projects/tool/questions/plan.json",
        r#"{"$type": "plans/question/v2", "question": "Approve the plan?", "by": {"session": "local_0a1b"}, "asked": "2026-11-30T11:00:00Z", "status": "open", "options": [{"id": "yes", "text": "Approve it", "approves": "/changes/tool-ships/plans/r1.md"}, {"id": "no", "text": "No, rework /changes/other first"}], "recommendation": "yes"}"#,
    ),
    (
        "projects/tool/questions/old.json",
        r#"{"$type": "plans/question/v1", "question": "Which name?", "by": {"session": "local_0a1b"}, "asked": "2026-11-29T10:00:00Z", "status": "open"}"#,
    ),
    (
        "projects/tool/answers/way.json",
        r#"{"$type": "plans/answer/v1", "question": "/projects/tool/questions/old", "words": "That way", "answered": "2026-11-30T12:00:00Z"}"#,
    ),
    ("projects/tool/notes.md", "# Notes\n"),
];

/// The fields Flightdeck's `wire.rs` reads from `list`, below each row.
const LISTED: &[&str] = &[
    "path",
    "name",
    "title",
    "status",
    "reason",
    "board",
    "realm",
    "parent",
    "counts.tasks_open",
    "counts.tasks_done",
    "counts.questions",
    "last_activity",
];

/// The fields Flightdeck's `wire.rs` reads from `show`.
const SHOWN: &[&str] = &[
    "project.path",
    "project.name",
    "project.title",
    "project.status",
    "project.reason",
    "project.parent",
    "project.board",
    "project.realm",
    "project.ancestors[].path",
    "project.ancestors[].name",
    "project.ancestors[].title",
    "project.body",
    "repositories[].path",
    "repositories[].remote",
    "children[].path",
    "children[].name",
    "children[].title",
    "children[].status",
    "children[].tasks_open",
    "children[].questions",
    "tasks[].path",
    "tasks[].title",
    "tasks[].status",
    "tasks[].parent",
    "tasks[].depth",
    "tasks[].code",
    "tasks[].claimed_by",
    "tasks[].due",
    "questions[].path",
    "questions[].question",
    "questions[].asked",
    "questions[].blocks",
    "questions[].session",
    "questions[].options[].id",
    "questions[].options[].text",
    "questions[].recommendation",
    "questions[].why",
    "decisions[].path",
    "decisions[].decision",
    "decisions[].decided",
    "decisions[].by",
    "answers[].path",
    "answers[].question",
    "answers[].option",
    "answers[].text",
    "answers[].answered",
    "records[].path",
    "records[].type",
    "counts.tasks_open",
    "counts.tasks_done",
    "counts.questions",
    "counts.decisions",
    "last_activity",
];

/// Each of `fields` that `value` lacks, where `a[].b` names `b` in every
/// item of the list `a`, and an empty list lacks every field below it.
fn lacking<'a>(value: &Value, fields: &[&'a str]) -> Vec<&'a str> {
    fn holds(value: &Value, path: &str) -> bool {
        let (head, rest) = path
            .split_once('.')
            .map_or((path, None), |(h, r)| (h, Some(r)));
        match head.strip_suffix("[]") {
            Some(list) => match value.get(list).and_then(Value::as_array) {
                Some(items) if !items.is_empty() => items
                    .iter()
                    .all(|item| rest.is_none_or(|rest| holds(item, rest))),
                _ => false,
            },
            None => match (value.get(head), rest) {
                (Some(field), Some(rest)) => holds(field, rest),
                (Some(_), None) => true,
                (None, _) => false,
            },
        }
    }
    (fields.iter().copied())
        .filter(|field| !holds(value, field))
        .collect()
}

#[test]
fn list_and_show_give_every_field_flightdecks_project_pages_read() {
    let personal = Personal::enabling(&["tasks", "plans", "projects"]);
    for (path, text) in RECORDS {
        personal.write(path, text);
    }
    let call = |target: &str, input: &Value| {
        let ran = personal.run_in(
            personal.board.workdir(),
            &["--json", "call", target, "--stdin"],
            &input.to_string(),
        );
        assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
        json(&ran)["data"]["output"].clone()
    };
    let listed = call("projects.list", &json!({}));
    for row in listed["projects"].as_array().unwrap() {
        assert_eq!(lacking(row, LISTED), Vec::<&str>::new(), "{row}");
    }
    let shown = call("projects.show", &json!({"path": "/projects/tool.md"}));
    assert_eq!(lacking(&shown, SHOWN), Vec::<&str>::new(), "{shown}");
    let questions: Vec<&Value> = (shown["questions"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    assert_eq!(
        questions,
        [
            &json!("/projects/tool/questions/way"),
            &json!("/projects/tool/questions/plan")
        ],
        "{shown}"
    );
    assert_eq!(
        shown["tasks"][2],
        json!({"path": "/tasks/gone.md", "title": null, "status": null, "depth": 0,
            "parent": null, "code": "board::ref::dangling", "claimed_by": null, "due": null}),
        "{shown}"
    );
}
