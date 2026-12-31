//! `next`: the first entries of /queue that someone can start now, and
//! how many it passed over and why.

use super::*;

/// A queue of `names`, each a task under /tasks/.
fn queue(names: &[&str]) -> String {
    let entries: Vec<Value> = (names.iter())
        .map(|name| {
            json!({
                "task": format!("/tasks/{name}.md"), "goal": "garden", "why": format!("{name} first"),
            })
        })
        .collect();
    json!({"$type": "tasks/queue/v1", "entries": entries}).to_string()
}

fn titles_of(output: &Value) -> Vec<&str> {
    (output["tasks"].as_array().unwrap().iter())
        .map(|task| task["title"].as_str().unwrap())
        .collect()
}

#[test]
fn next_lists_the_ranked_tasks_someone_can_start_and_counts_the_others_by_why() {
    let tasks = Tasks::new();
    let held = json!({"owner": {"person": "lead-1"}});
    for (name, text) in [
        ("finished", task("Finished", "done", &json!({}), "")),
        ("dropped", task("Dropped", "dropped", &json!({}), "")),
        ("held", open("Held", held)),
        (
            "blocked",
            open("Blocked", json!({"after": ["/tasks/b.md"]})),
        ),
        ("parent", open("Parent", json!({}))),
        (
            "child",
            open("Child", json!({"parent": "/tasks/parent.md"})),
        ),
        ("later", open("Later", json!({"defer": day(30)}))),
        ("b", open("B", json!({"due": day(3)}))),
        ("a", open("A", json!({}))),
    ] {
        tasks.write(&format!("tasks/{name}.md"), &text);
    }
    let names = [
        "finished", "dropped", "held", "blocked", "parent", "later", "gone", "b", "a",
    ];
    tasks.write("queue.json", &queue(&names));
    let output = tasks.call("next", &[]).unwrap();
    assert_eq!(
        output["tasks"][0],
        json!({
            "rank": 8, "path": "/tasks/b.md", "title": "B", "goal": "garden", "why": "b first",
            "due": day(3),
        })
    );
    assert_eq!(titles_of(&output), ["B", "A"], "in the queue's order");
    assert_eq!(output["total"], 2);
    assert_eq!(
        output["skipped"],
        json!({
            "finished": 2, "held": 1, "blocked": 2, "deferred": 1, "unreadable": 1,
            "other_context": 0,
        })
    );
    let output = tasks.call("next", &["--limit", "1"]).unwrap();
    assert_eq!(
        (titles_of(&output), &output["total"]),
        (vec!["B"], &json!(2))
    );
}

#[test]
fn next_names_each_queued_task_it_cannot_read_and_counts_as_many_in_skipped() {
    let tasks = Tasks::new();
    tasks.write("tasks/a.md", &open("A", json!({})));
    tasks.write("tasks/bad.md", &task("Bad", "waiting", &json!({}), ""));
    tasks.write("tasks/other.md", &task("Other", "waiting", &json!({}), ""));
    tasks.write("tasks/last.md", &open("Last", json!({"due": "9999-12-31"})));
    let broken = "---\n$type: tasks/task/v2\ntitle: [Broken\n---\n";
    tasks.write("tasks/broken.md", broken);
    let names = ["last", "gone", "bad", "broken", "a"];
    tasks.write("queue.json", &queue(&names));
    let output = tasks.call("next", &[]).unwrap();
    assert_eq!(titles_of(&output), ["A"]);
    assert_eq!(
        output["unreadable"],
        json!({
            "tasks": [
                {"path": "/tasks/last.md", "code": "tasks::task::not_task"},
                {"path": "/tasks/gone.md", "code": "tasks::task::not_found"},
                {"path": "/tasks/bad.md", "code": "board::record::invalid"},
                {"path": "/tasks/broken.md", "code": "board::frontmatter::parse"},
            ],
            "total": 4,
        })
    );
    assert_eq!(output["skipped"]["unreadable"], 4);
    tasks.write("queue.json", &queue(&["a"]));
    let output = tasks.call("next", &[]).unwrap();
    assert_eq!(output["unreadable"], json!({"tasks": [], "total": 0}));
    assert_eq!(output["skipped"]["unreadable"], 0);
}

#[test]
fn next_lists_five_tasks_unless_limit_says_more() {
    let tasks = Tasks::new();
    let names = ["t1", "t2", "t3", "t4", "t5", "t6"];
    for name in names {
        tasks.write(&format!("tasks/{name}.md"), &open(name, json!({})));
    }
    tasks.write("queue.json", &queue(&names));
    assert_eq!(titles_of(&tasks.call("next", &[]).unwrap()), names[..5]);
    let every = tasks.call("next", &["--limit", "10"]).unwrap();
    assert_eq!(titles_of(&every), names);
}

#[test]
fn next_with_a_context_keeps_the_tasks_that_belong_to_it() {
    let tasks = Tasks::new();
    tasks.write("projects/house.md", "The house.\n");
    let about = |context: &str| json!({"context": [context]});
    tasks.write("tasks/a.md", &open("A", about("/projects/house.md")));
    tasks.write("tasks/b.md", &open("B", about(GARDEN)));
    tasks.write("queue.json", &queue(&["a", "b"]));
    let output = tasks.call("next", &["--context", GARDEN]).unwrap();
    assert_eq!(titles_of(&output), ["B"]);
    assert_eq!(output["skipped"]["other_context"], 1);
    assert_eq!(output["tasks"][0]["rank"], 2, "its rank in the whole queue");
}

#[test]
fn next_without_a_queue_or_with_one_board_cannot_read_is_refused_and_an_empty_one_answers() {
    let tasks = Tasks::new();
    let refused = tasks.refused("next", &[]);
    assert_eq!(refused["code"], "tasks::next::no_queue", "{refused}");
    tasks.write("queue.json", r#"{"$type": "tasks/queue/v1", "entries": 5}"#);
    let refused = tasks.refused("next", &[]);
    assert_eq!(refused["code"], "tasks::next::invalid_queue", "{refused}");
    tasks.write("queue.json", &queue(&[]));
    let output = tasks.call("next", &[]).unwrap();
    assert_eq!(
        (&output["tasks"], &output["total"]),
        (&json!([]), &json!(0))
    );
}

#[test]
fn a_focus_holds_words_and_goals_and_one_without_words_is_refused_by_check() {
    let tasks = Tasks::new();
    let mut focus = json!({
        "$type": "tasks/focus/v1", "words": "The garden before the frost.",
        "goals": [{"id": "garden", "title": "The beds are ready for winter."}],
    });
    let put = |record: &Value| {
        let arguments = ["--json", "put", "--strict", "/focus"];
        tasks.run(&arguments, 0, None, &record.to_string()).code
    };
    assert_eq!(put(&focus), 0);
    focus.as_object_mut().unwrap().remove("words");
    assert_ne!(put(&focus), 0);
}
