//! `tasks.available` through the binary: sections, scope by remote, files
//! that are no task and what blocks a task. Dates are counted from today in UTC, at least
//! three days apart, so a call that crosses midnight answers the same.

use super::*;

/// The board with a task of its own, a personal notes repo, a work one
/// covering example-org/* and another covering acme/*.
fn estate() -> Tasks {
    let tasks = Tasks::new();
    let recent = json!({"reviewed": day(0)});
    tasks.write("tasks/board.md", &open("Board task", recent.clone()));
    let home = open("Home task", recent.clone());
    let personal = json!({"covers": [], "personal": true});
    tasks.notes_repo("personal", Some(personal), &[("home", &home)]);
    let work = open("Work task", recent.clone());
    let covers = json!({"covers": ["example-org/*"]});
    tasks.notes_repo("work", Some(covers), &[("work", &work)]);
    let acme = open("Acme task", recent);
    tasks.notes_repo(
        "other",
        Some(json!({"covers": ["acme/*"]})),
        &[("acme", &acme)],
    );
    tasks
}

/// `fields` with `reviewed` today.
fn reviewed(mut fields: Value) -> Value {
    fields["reviewed"] = json!(day(0));
    fields
}

#[test]
fn available_lists_open_tasks_neither_deferred_nor_blocked_by_title() {
    let tasks = Tasks::new();
    tasks.write("tasks/b.md", &open("B", reviewed(json!({}))));
    tasks.write(
        "tasks/a.md",
        &open("A", reviewed(json!({"defer": day(-3)}))),
    );
    tasks.write(
        "tasks/later.md",
        &open("Later", reviewed(json!({"defer": day(30)}))),
    );
    tasks.write(
        "tasks/soon.md",
        &open("Soon", reviewed(json!({"defer": "soon"}))),
    );
    tasks.write("tasks/done.md", &task("Done", "done", &json!({}), ""));
    tasks.write(
        "tasks/dropped.md",
        &task("Dropped", "dropped", &json!({}), ""),
    );
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(shown(&output), ["A", "B"]);
    assert_eq!(output["repos"], json!(["/"]));
}

#[test]
fn a_task_waits_while_a_task_in_its_after_is_not_done_and_the_blocker_counts_it() {
    let tasks = Tasks::new();
    tasks.write("tasks/blocker.md", &open("Blocker", reviewed(json!({}))));
    let after = reviewed(json!({"after": ["/tasks/blocker.md", "/tasks/gone.md"]}));
    tasks.write("tasks/waiter.md", &open("Waiter", after));
    tasks.write(
        "tasks/finished.md",
        &task("Finished", "done", &json!({}), ""),
    );
    let released = reviewed(json!({"after": ["/tasks/finished.md"]}));
    tasks.write("tasks/released.md", &open("Released", released));
    let output = tasks.call("available", &[]).unwrap();
    let found: BTreeMap<String, (Value, Value)> =
        (output["available"]["tasks"].as_array().unwrap().iter())
            .map(|item| {
                let title = item["title"].as_str().unwrap().to_owned();
                (title, (item["waiting"].clone(), item["blocked_by"].clone()))
            })
            .collect();
    let expected = BTreeMap::from([
        ("Blocker".to_owned(), (json!(1), json!([]))),
        ("Released".to_owned(), (json!(0), json!([]))),
    ]);
    assert_eq!(found, expected);
    tasks.write("tasks/blocker.md", &task("Blocker", "done", &json!({}), ""));
    let after = reviewed(json!({"after": ["/tasks/blocker.md"]}));
    tasks.write("tasks/waiter.md", &open("Waiter", after));
    assert_eq!(
        shown(&tasks.call("available", &[]).unwrap()),
        ["Released", "Waiter"]
    );
}

#[test]
fn due_soon_and_stale_are_sections_of_their_own() {
    let tasks = Tasks::new();
    let due = reviewed(json!({"due": day(3), "defer": day(30)}));
    tasks.write("tasks/due.md", &open("Due", due));
    tasks.write(
        "tasks/far.md",
        &open("Far", reviewed(json!({"due": day(30)}))),
    );
    let unreviewed = json!({"after": ["/tasks/far.md"]});
    tasks.write("tasks/unreviewed.md", &open("Unreviewed", unreviewed));
    tasks.write(
        "tasks/deferred.md",
        &open("Deferred", json!({"defer": day(30)})),
    );
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(
        (
            shown(&output),
            titles(&output, "due_soon"),
            titles(&output, "stale")
        ),
        (
            titles_of(&["Far"]),
            titles_of(&["Due"]),
            titles_of(&["Unreviewed"])
        )
    );
}

fn titles_of(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_tag_that_is_not_a_slug_is_refused_and_its_slug_twin_is_admitted() {
    let tasks = Tasks::new();
    let tagged = reviewed(json!({"tags": ["a-b"]}));
    tasks.write("tasks/tagged.md", &open("Tagged", tagged));
    let refused = tasks.refused("available", &["--tag", "a--b"]);
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    let output = tasks.call("available", &["--tag", "a-b"]).unwrap();
    assert_eq!(shown(&output), titles_of(&["Tagged"]));
}

#[test]
fn tag_narrows_every_section_to_tasks_with_that_tag() {
    let tasks = Tasks::new();
    let milk = reviewed(json!({"tags": ["errands"], "due": day(3)}));
    tasks.write("tasks/milk.md", &open("Milk", milk));
    let call = reviewed(json!({"tags": ["phone"], "due": day(3)}));
    tasks.write("tasks/call.md", &open("Call", call));
    tasks.write("tasks/think.md", &open("Think", reviewed(json!({}))));
    let output = tasks.call("available", &["--tag", "errands"]).unwrap();
    assert_eq!(
        (shown(&output), titles(&output, "due_soon")),
        (titles_of(&["Milk"]), titles_of(&["Milk"]))
    );
    assert_eq!(
        shown(&tasks.call("available", &[]).unwrap()),
        ["Call", "Milk", "Think"]
    );
}

#[test]
fn a_task_that_cannot_be_read_is_named_with_its_code_and_its_readable_twin_is_listed() {
    let tasks = Tasks::new();
    tasks.write("tasks/good.md", &open("Good", reviewed(json!({}))));
    let every = |tasks: &Tasks| {
        let listed = tasks.call("available", &[]).unwrap();
        let tree = tasks.call("tree", &["--root", "true"]).unwrap();
        assert_eq!(listed["unreadable"], tree["unreadable"]);
        listed
    };
    assert_eq!(
        every(&tasks)["unreadable"],
        json!({"tasks": [], "total": 0})
    );
    tasks.write(
        "tasks/broken.md",
        "---\n$type: tasks/task/v2\ntitle: [Broken\n---\n",
    );
    tasks.write(
        "tasks/invalid.md",
        &task("Invalid", "waiting", &json!({}), ""),
    );
    tasks.write("tasks/untyped.md", "# A note, not a task\n");
    let dangling = reviewed(json!({"after": ["/tasks/gone.md"]}));
    tasks.write("tasks/dangling.md", &open("Dangling", dangling));
    tasks.write(
        "notes/elsewhere.md",
        &open("Elsewhere", reviewed(json!({}))),
    );
    // The schema takes a date that no day follows, and the plugin cannot
    // count from it.
    let last = |date: &str| open("Last", reviewed(json!({"due": date})));
    tasks.write("tasks/last.md", &last("9999-12-31"));
    let output = every(&tasks);
    assert_eq!(shown(&output), ["Good"]);
    // Board reads no type from a header that does not parse, so broken.md is
    // no task to it, and `board check` names it.
    let invalid = json!({"path": "/tasks/invalid.md", "code": "board::record::invalid"});
    let far = json!({"path": "/tasks/last.md", "code": "tasks::task::not_task"});
    assert_eq!(
        output["unreadable"],
        json!({"tasks": [invalid, far], "total": 2})
    );
    tasks.write("tasks/invalid.md", &open("Invalid", reviewed(json!({}))));
    tasks.write("tasks/last.md", &last(&day(60)));
    let output = every(&tasks);
    assert_eq!(shown(&output), ["Good", "Invalid", "Last"]);
    assert_eq!(output["unreadable"]["total"], 0);
}

#[test]
fn only_the_unreadable_tasks_of_the_repos_in_scope_are_counted_and_the_first_twenty_named() {
    let tasks = Tasks::new();
    let bad = task("Bad", "waiting", &json!({}), "");
    for number in 0..21 {
        tasks.write(&format!("tasks/bad-{number:02}.md"), &bad);
    }
    let personal = Some(json!({"covers": [], "personal": true}));
    tasks.notes_repo("personal", personal, &[("bad", &bad)]);
    let unreadable = |repo: &str| {
        let listed = tasks.call("available", &["--repo", repo]).unwrap();
        listed["unreadable"].clone()
    };
    let own = unreadable("/");
    assert_eq!(own["total"], 21);
    assert_eq!(own["tasks"].as_array().unwrap().len(), 20);
    let one = json!({"path": "/repos/personal/tasks/bad.md", "code": "board::record::invalid"});
    assert_eq!(
        unreadable("/repos/personal"),
        json!({"tasks": [one], "total": 1})
    );
}

#[test]
fn the_remote_chooses_its_covering_repo_with_the_personal_repo_and_the_boards_own_tree() {
    let tasks = estate();
    let output = tasks
        .call(
            "available",
            &["--remote", "git@github.com:example-org/home.git"],
        )
        .unwrap();
    assert_eq!(
        output["repos"],
        json!(["/", "/repos/personal", "/repos/work"])
    );
    assert_eq!(shown(&output), ["Board task", "Home task", "Work task"]);
    let repos: Vec<&Value> = (output["available"]["tasks"].as_array().unwrap().iter())
        .map(|item| &item["repo"])
        .collect();
    assert_eq!(
        repos,
        [
            &json!("/"),
            &json!("/repos/personal"),
            &json!("/repos/work")
        ]
    );
    let output = tasks
        .call("available", &["--remote", "crumbkit/board"])
        .unwrap();
    assert_eq!(output["repos"], json!(["/", "/repos/personal"]));
}

#[test]
fn without_a_remote_every_repo_is_read_and_repo_names_one() {
    let tasks = estate();
    let every = json!(["/", "/repos/other", "/repos/personal", "/repos/work"]);
    assert_eq!(tasks.call("available", &[]).unwrap()["repos"], every);
    let flags = ["--repo", "/repos/work/", "--remote", "acme/x"];
    let output = tasks.call("available", &flags).unwrap();
    assert_eq!(
        (&output["repos"], shown(&output)),
        (&json!(["/repos/work"]), titles_of(&["Work task"]))
    );
    let refused = tasks.refused("available", &["--repo", "/repos/elsewhere"]);
    assert_eq!(refused["code"], "tasks::repo::not_found");
    assert_eq!(refused["fields"]["repos"], every);
}

#[test]
fn available_answers_the_same_from_a_cold_cache() {
    let tasks = estate();
    let warm = tasks.call("available", &[]).unwrap();
    let cache = tasks.cache.path().join("board");
    assert!(cache.exists(), "the index is cached");
    #[expect(clippy::disallowed_methods, reason = "the test empties the cache")]
    std::fs::remove_dir_all(&cache).unwrap();
    assert_eq!(tasks.call("available", &[]).unwrap(), warm);
}

#[test]
fn a_board_with_no_task_answers_with_empty_sections() {
    let tasks = Tasks::new();
    let output = tasks.call("available", &[]).unwrap();
    let totals: Vec<&Value> = ["available", "due_soon", "stale", "held"]
        .iter()
        .map(|name| &output[name]["total"])
        .collect();
    assert_eq!(totals, [&json!(0); 4]);
    tasks.write("tasks/first.md", &open("First", reviewed(json!({}))));
    assert_eq!(shown(&tasks.call("available", &[]).unwrap()), ["First"]);
}

#[test]
fn inside_a_git_repository_without_origin_every_repo_is_read_and_with_one_those_it_chooses() {
    let tasks = estate();
    let checkout = tasks.checkout();
    let output = tasks.call_with("available", &[], 0, &checkout, "").unwrap();
    let every = json!(["/", "/repos/other", "/repos/personal", "/repos/work"]);
    assert_eq!(output["repos"], every);
    let origin = "git@github.com:example-org/home.git";
    git(&checkout, &["remote", "add", "origin", origin]);
    let output = tasks.call_with("available", &[], 0, &checkout, "").unwrap();
    assert_eq!(
        output["repos"],
        json!(["/", "/repos/personal", "/repos/work"])
    );
}

#[test]
fn an_after_naming_a_task_in_another_repo_is_listed_and_never_blocks_and_one_in_its_own_repo_does()
{
    let tasks = estate();
    let after = json!({"after": ["/repos/work/tasks/work.md", "/tasks/board.md"]});
    tasks.write("tasks/crossing.md", &open("Crossing", after));
    let output = tasks.call("available", &[]).unwrap();
    let crossing = json!([{"path": "/tasks/crossing.md", "after": "/repos/work/tasks/work.md"}]);
    assert_eq!(output["cross_repo"], crossing);
    let stale = output["stale"]["tasks"].as_array().unwrap();
    let listed = stale
        .iter()
        .find(|item| item["title"] == "Crossing")
        .unwrap();
    assert_eq!(listed["blocked_by"], json!(["/tasks/board.md"]));
    tasks.write(
        "tasks/board.md",
        &task("Board task", "done", &json!({}), ""),
    );
    let output = tasks.call("available", &[]).unwrap();
    assert!(shown(&output).contains(&"Crossing".to_owned()));
    assert_eq!(output["cross_repo"], crossing);
}

#[test]
fn a_task_deferred_to_today_waits_before_the_configured_day_start_and_not_without_one() {
    let tasks = Tasks::new();
    let (offset, today) = one_in_the_morning();
    tasks.write(
        "tasks/today.md",
        &open("Today", reviewed(json!({"defer": today}))),
    );
    tasks.day_start(Some("07:00"));
    let outside = tasks.outside.path();
    let output = tasks
        .call_with("available", &[], offset, outside, "")
        .unwrap();
    assert_eq!(shown(&output), Vec::<String>::new());
    tasks.day_start(None);
    let output = tasks
        .call_with("available", &[], offset, outside, "")
        .unwrap();
    assert_eq!(shown(&output), ["Today"]);
}

#[test]
fn owner_keeps_the_tasks_it_or_nobody_holds_and_lists_its_unavailable_ones_in_held() {
    let tasks = Tasks::new();
    tasks.write(
        "tasks/mine.md",
        &open("Mine", reviewed(json!({"owner": {"person": "lead-1"}}))),
    );
    tasks.write("tasks/free.md", &open("Free", reviewed(json!({}))));
    tasks.write(
        "tasks/theirs.md",
        &open("Theirs", reviewed(json!({"owner": {"person": "worker-2"}}))),
    );
    let parked = reviewed(json!({"owner": {"person": "lead-1"}, "defer": day(30)}));
    tasks.write("tasks/parked.md", &open("Parked", parked));
    let output = tasks.call("available", &["--person", "lead-1"]).unwrap();
    assert_eq!(
        (
            shown(&output),
            titles(&output, "held"),
            &output["held"]["total"]
        ),
        (
            titles_of(&["Free", "Mine"]),
            titles_of(&["Parked"]),
            &json!(1)
        )
    );
    let owners: Vec<&Value> = (output["available"]["tasks"].as_array().unwrap().iter())
        .map(|item| &item["owner"])
        .collect();
    assert_eq!(owners, [&Value::Null, &json!({"person": "lead-1"})]);
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(
        (shown(&output), titles(&output, "held")),
        (titles_of(&["Free", "Mine", "Theirs"]), Vec::new())
    );
}

/// What blocks each listed task, by its path, from `available --repo
/// <repo>`. A task without `reviewed` is listed whether or not it waits.
fn blocking(tasks: &Tasks, repo: &str) -> BTreeMap<String, Value> {
    let output = tasks.call("available", &["--repo", repo]).unwrap();
    (["available", "stale"].iter())
        .flat_map(|section| output[section]["tasks"].as_array().unwrap().clone())
        .map(|item| {
            (
                item["path"].as_str().unwrap().to_owned(),
                item["blocked_by"].clone(),
            )
        })
        .collect()
}

#[test]
fn a_task_is_blocked_while_a_task_in_its_after_is_not_done() {
    let tasks = Tasks::new();
    tasks.write("tasks/open.md", &open("Open", json!({})));
    tasks.write(
        "tasks/finished.md",
        &task("Finished", "done", &json!({}), ""),
    );
    tasks.write(
        "tasks/abandoned.md",
        &task("Abandoned", "dropped", &json!({}), ""),
    );
    let on_open = json!({"after": ["/tasks/open.md", "/tasks/finished.md", "/tasks/open.md"]});
    tasks.write("tasks/on-open.md", &open("On open", on_open));
    let on = |target: &str| json!({"after": [target]});
    tasks.write(
        "tasks/on-finished.md",
        &open("On finished", on("/tasks/finished.md")),
    );
    tasks.write(
        "tasks/on-dropped.md",
        &open("On dropped", on("/tasks/abandoned.md")),
    );
    tasks.write(
        "tasks/on-nothing.md",
        &open("On nothing", on("/tasks/missing.md")),
    );
    let expected: BTreeMap<String, Value> = [
        ("/tasks/on-dropped.md", json!(["/tasks/abandoned.md"])),
        ("/tasks/on-finished.md", json!([])),
        ("/tasks/on-nothing.md", json!(["/tasks/missing.md"])),
        ("/tasks/on-open.md", json!(["/tasks/open.md"])),
        ("/tasks/open.md", json!([])),
    ]
    .into_iter()
    .map(|(path, blocked)| (path.to_owned(), blocked))
    .collect();
    assert_eq!(blocking(&tasks, "/"), expected);
    tasks.write("tasks/open.md", &task("Open", "done", &json!({}), ""));
    assert_eq!(blocking(&tasks, "/")["/tasks/on-open.md"], json!([]));
}

#[test]
fn a_done_record_of_another_type_still_blocks_and_a_done_task_does_not() {
    let tasks = Tasks::new();
    tasks.write(
        ".board/types/x/note/v1.schema.json",
        r#"{"type": "object"}"#,
    );
    tasks.write(
        "tasks/note.md",
        "---\n$type: x/note/v1\nstatus: \"done\"\n---\n",
    );
    tasks.write(
        "tasks/finished.md",
        &task("Finished", "done", &json!({}), ""),
    );
    let after = json!({"after": ["/tasks/note.md", "/tasks/finished.md"]});
    tasks.write("tasks/after.md", &open("After", after));
    assert_eq!(
        blocking(&tasks, "/")["/tasks/after.md"],
        json!(["/tasks/note.md"])
    );
}

#[test]
fn a_done_task_check_refuses_still_blocks_and_one_degraded_only_by_the_tree_does_not() {
    let tasks = Tasks::new();
    let hourly = json!({"repeat": "hourly"});
    tasks.write("tasks/finished.md", &task("Finished", "done", &hourly, ""));
    tasks.write(
        "tasks/after.md",
        &open("After", json!({"after": ["/tasks/finished.md"]})),
    );
    let refs = || {
        let arguments = ["--json", "refs", "/tasks/after.md", "--field", "/status"];
        let report = json(&tasks.run(&arguments, 0, None, ""));
        report["data"][0]["from"][0]["target_code"].clone()
    };
    assert_eq!(refs(), "board::record::invalid");
    assert_eq!(
        blocking(&tasks, "/")["/tasks/after.md"],
        json!(["/tasks/finished.md"])
    );
    let dangling = json!({"after": ["/tasks/nowhere.md"]});
    tasks.write(
        "tasks/finished.md",
        &task("Finished", "done", &dangling, ""),
    );
    assert_eq!(refs(), "board::ref::dangling");
    assert_eq!(blocking(&tasks, "/")["/tasks/after.md"], json!([]));
}

#[test]
fn a_reference_through_a_link_reaches_the_task_it_names() {
    let tasks = Tasks::new();
    tasks.write(
        "tasks/finished.md",
        &task("Finished", "done", &json!({}), ""),
    );
    tasks.write(
        "alias.json",
        r#"{"$type": "board/mount/v1", "path": "/tasks/finished.md"}"#,
    );
    tasks.write(
        "tasks/after.md",
        &open("After", json!({"after": ["/alias"]})),
    );
    let expected = BTreeMap::from([("/tasks/after.md".to_owned(), json!([]))]);
    assert_eq!(blocking(&tasks, "/"), expected);
    tasks.write("tasks/finished.md", &open("Finished", json!({})));
    assert_eq!(
        blocking(&tasks, "/")["/tasks/after.md"],
        json!(["/tasks/finished.md"])
    );
}

#[test]
fn a_commit_mounted_twice_is_one_repo_whose_done_task_unblocks() {
    let tasks = Tasks::new();
    let finished = task("Finished", "done", &json!({}), "");
    let pending = open("Pending", json!({}));
    let after = open(
        "After",
        json!({"after": ["/tasks/finished.md", "/tasks/pending.md"]}),
    );
    let files = [
        ("finished", finished.as_str()),
        ("pending", &pending),
        ("after", &after),
    ];
    let clone = tasks.notes_repo("a", Some(json!({"covers": []})), &files);
    tasks.mount("z", &clone);
    let blocked = blocking(&tasks, "/repos/a");
    assert_eq!(
        blocked["/repos/a/tasks/after.md"],
        json!(["/repos/a/tasks/pending.md"])
    );
    let refused = tasks.refused("available", &["--repo", "/repos/z"]);
    assert_eq!(
        (&refused["code"], &refused["fields"]["repos"]),
        (&json!("tasks::repo::not_found"), &json!(["/", "/repos/a"]))
    );
}

#[test]
fn available_and_tree_read_tasks_alike_when_they_hold_ids() {
    let tasks = Tasks::new();
    tasks.write("tasks/blocker.md", &open("Blocker", reviewed(json!({}))));
    let after = reviewed(json!({"after": ["/tasks/blocker.md"]}));
    tasks.write("tasks/waiter.md", &open("Waiter", after));
    let answer = || {
        json!([
            tasks.call("available", &[]).unwrap(),
            tasks.call("tree", &["--root", "true"]).unwrap(),
        ])
    };
    alike_with_ids(
        &["tasks/blocker.md", "tasks/waiter.md"],
        |file| tasks.read(file),
        |file, text| tasks.write(file, text),
        answer,
    );
}
