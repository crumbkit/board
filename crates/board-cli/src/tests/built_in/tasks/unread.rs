//! One reference, record or mount that Board cannot read: a listing goes on
//! without it and names what it left out, and `sync` fetches the clone that
//! its mount is ahead of.

use super::*;

const WORK: &str = "/repos/work";
const BEHIND: &str = "board::mount::commit_missing";
const GONE: &str = "board::mount::repo_missing";

/// A link to `target`.
fn link(target: &str) -> String {
    json!({"$type": "board/mount/v1", "path": target}).to_string()
}

/// The repos a listing says it cannot read, each with its code.
fn unread(output: &Value) -> Vec<(&str, &str)> {
    (output["unreadable_repos"].as_array().unwrap().iter())
        .map(|each| {
            (
                each["repo"].as_str().unwrap(),
                each["code"].as_str().unwrap(),
            )
        })
        .collect()
}

/// What each listing of every repo answers.
fn listings(tasks: &Tasks) -> [Value; 3] {
    [
        tasks.call("available", &[]).unwrap(),
        tasks.call("tree", &["--root", "true"]).unwrap(),
        tasks.call("next", &[]).unwrap(),
    ]
}

fn ranked(tasks: &[&str]) -> String {
    let entries: Vec<Value> = (tasks.iter())
        .map(|task| json!({"task": task, "goal": "garden", "why": "first"}))
        .collect();
    json!({"$type": "tasks/queue/v1", "entries": entries}).to_string()
}

/// The pointer of the mount `name`, changed by `change`.
fn repoint(tasks: &Tasks, name: &str, change: impl FnOnce(&mut Value)) {
    let path = format!("repos/{name}.json");
    let mut pointer: Value = serde_json::from_str(&tasks.read(&path)).unwrap();
    change(&mut pointer);
    tasks.write(&path, &pointer.to_string());
}

/// The state this computer is in when another one wrote the task Plan to
/// the notes repo `work` and pushed both, and only the board arrived: the
/// commit the mount names, which the clone here lacks.
fn written_elsewhere(tasks: &Tasks) -> String {
    let other = tasks.phone("work");
    write_file(&other.join("tasks/plan.md"), &open("Plan", json!({})));
    git(&other, &["add", "."]);
    git(&other, &["commit", "-qm", "on the other computer"]);
    git(&other, &["push", "-q"]);
    let head = git(&other, &["rev-parse", "HEAD"]);
    repoint(tasks, "work", |pointer| pointer["commit"] = json!(head));
    let root = tasks.board.workdir();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "the board arrives first"]);
    head
}

fn pinned(tasks: &Tasks) -> Value {
    let pointer: Value = serde_json::from_str(&tasks.read("repos/work.json")).unwrap();
    pointer["commit"].clone()
}

/// A parent and an `after` that name a link whose target is gone, as when
/// the board that holds the target deleted it, and the twin whose link
/// leads to a task.
#[test]
fn a_link_whose_target_is_gone_is_a_task_that_is_not_there_and_its_twin_is_followed() {
    let tasks = Tasks::new();
    tasks.write("tasks/real.md", &open("Real", json!({})));
    tasks.write("tasks/linked.md.json", &link("/tasks/gone.md"));
    let parent = json!({"parent": "/tasks/linked.md"});
    tasks.write("tasks/child.md", &open("Child", parent));
    let after = json!({"after": ["/tasks/linked.md"]});
    tasks.write("tasks/later.md", &open("Later", after));
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(shown(&output), ["Child", "Real"]);
    assert_eq!(output["available"]["tasks"][0]["parent"], Value::Null);
    assert_eq!(output["unreadable"]["total"], 0);
    let tree = tasks.call("tree", &["--root", "true"]).unwrap();
    assert_eq!(tree["total"], 3, "{tree}");
    let waits = tasks.call("tree", &["--path", "/tasks/later.md"]).unwrap();
    assert_eq!(waits["tree"]["blocked_by"], json!(["/tasks/linked.md"]));
    let flags = ["--title", "New", "--repo", "/", "--reason", "a test"];
    let under = [&flags[..], &["--parent", "/tasks/real.md"]].concat();
    tasks.call("add", &under).unwrap();
    let moved = ["--path", "/tasks/child.md", "--parent", "/tasks/real.md"];
    tasks.call("move", &moved).unwrap();

    tasks.write(
        "tasks/child.md",
        &open("Child", json!({"parent": "/tasks/linked.md"})),
    );
    tasks.write("tasks/linked.md.json", &link("/tasks/real.md"));
    let tree = tasks.call("tree", &["--path", "/tasks/real.md"]).unwrap();
    assert_eq!(tree["tree"]["children"][0]["title"], "Child", "{tree}");
    let waits = tasks.call("tree", &["--path", "/tasks/later.md"]).unwrap();
    assert_eq!(waits["tree"]["blocked_by"], json!(["/tasks/real.md"]));
}

/// A mounted repo's own link, which its tasks name by a path in that repo.
#[test]
fn a_link_in_a_notes_repo_is_followed_and_one_whose_target_is_gone_is_passed_over() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    write_file(
        &work.join("tasks/linked.md.json"),
        &link("/tasks/report.md"),
    );
    write_file(&work.join("tasks/dead.md.json"), &link("/tasks/gone.md"));
    let child = |parent: &str| open("Child", json!({"parent": parent}));
    write_file(&work.join("tasks/a.md"), &child("/tasks/linked.md"));
    write_file(&work.join("tasks/b.md"), &child("/tasks/dead.md"));
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "links"]);
    tasks.mount("work", &work);
    let output = tasks.call("available", &["--repo", WORK]).unwrap();
    let parents: Vec<&Value> = (output["available"]["tasks"].as_array().unwrap().iter())
        .map(|task| &task["parent"])
        .collect();
    assert_eq!(
        parents,
        [&json!("/repos/work/tasks/report.md"), &Value::Null]
    );
}

/// A task that also holds a broken reference, so its row says nothing of its
/// other references: those that lead to a task through a link, or through a
/// folder that is a link, are followed, and the dead ones beside them are
/// not there.
#[test]
fn a_task_with_a_broken_reference_still_follows_its_working_links() {
    let tasks = Tasks::new();
    tasks.write("tasks/real.md", &open("Real", json!({})));
    tasks.write("tasks/over.md", &task("Over", "done", &json!({}), ""));
    tasks.write("tasks/linked.md.json", &link("/tasks/real.md"));
    tasks.write("tasks/finished.md.json", &link("/tasks/over.md"));
    tasks.write("tasks/dead.md.json", &link("/tasks/gone.md"));
    tasks.write("area.json", &link("/tasks"));
    let cases = [
        ("/tasks/linked.md", "/tasks/finished.md", true),
        ("/area/real.md", "/area/over.md", true),
        ("/tasks/dead.md", "/tasks/dead.md", false),
        ("/area/dead.md", "/area/dead.md", false),
        ("/area/gone.md", "/area/gone.md", false),
    ];
    for (parent, after, works) in cases {
        for brief in ["/projects/garden.md", "/nothing/here"] {
            let fields = json!({"parent": parent, "after": [after], "brief": brief});
            tasks.write("tasks/child.md", &open("Child", fields));
            let output = tasks.call("tree", &["--path", "/tasks/child.md"]).unwrap();
            let blocked = if works { json!([]) } else { json!([after]) };
            assert_eq!(output["tree"]["blocked_by"], blocked, "{after} {brief}");
            let real = tasks.call("tree", &["--path", "/tasks/real.md"]).unwrap();
            let under = real["tree"]["children"].as_array().unwrap();
            assert_eq!(under.len(), usize::from(works), "{parent} {brief}");
        }
    }
}

/// A mounted repo that holds tasks and whose `/notes-repo` is a link: to
/// nothing, to a mount that cannot be read, and, the twin, to a record.
#[test]
fn a_mounted_repos_notes_record_that_is_a_link_stops_no_listing() {
    let tasks = Tasks::new();
    tasks.write("tasks/a.md", &open("A", json!({})));
    let work = tasks.mounted();
    let mut lost: Value = serde_json::from_str(&tasks.read("repos/work.json")).unwrap();
    lost["commit"] = json!("1111111111111111111111111111111111111111");
    write_file(&work.join("lost.json"), &lost.to_string());
    let record = std::fs::read_to_string(work.join("notes-repo.json")).unwrap();
    write_file(&work.join("kept.json"), &record);
    for target in ["/gone", "/lost", "/lost/notes-repo", "/kept"] {
        write_file(&work.join("notes-repo.json"), &link(target));
        git(&work, &["add", "."]);
        git(&work, &["commit", "-qm", "a link"]);
        tasks.mount("work", &work);
        let output = tasks.call("available", &[]).unwrap();
        assert_eq!(shown(&output), ["A"], "{target}");
        let tree = tasks.call("tree", &["--root", "true"]).unwrap();
        assert_eq!(tree["total"], 1, "{target}: {tree}");
    }
    write_file(&work.join("notes-repo.json"), &record);
    git(&work, &["commit", "-qam", "the record"]);
    tasks.mount("work", &work);
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(titles(&output, "available"), ["A", "Report"]);
}

/// A link to a mount that Board cannot read has the mount's code. The mount
/// is named once, and the link is not.
#[test]
fn a_link_to_a_mount_that_cannot_be_read_is_not_named_beside_it() {
    let tasks = Tasks::new();
    tasks.mounted();
    tasks.write("repos/same.json", &link(WORK));
    tasks.write("queue.json", &ranked(&[]));
    for output in listings(&tasks) {
        assert_eq!(unread(&output), []);
    }
    let head = json!("1111111111111111111111111111111111111111");
    repoint(&tasks, "work", |pointer| pointer["commit"] = head);
    for output in listings(&tasks) {
        assert_eq!(unread(&output), [(WORK, BEHIND)]);
    }
}

/// A mount whose pointer is malformed no longer says what it mounts, so each
/// listing and `sync` name it.
#[test]
fn a_malformed_mount_is_named_and_its_repaired_twin_is_read() {
    let tasks = Tasks::new();
    tasks.mounted();
    tasks.write("queue.json", &ranked(&[]));
    let whole = tasks.read("repos/work.json");
    repoint(&tasks, "work", |pointer| pointer["commit"] = json!("main"));
    let synced = tasks.call("sync", &[]).unwrap();
    for output in listings(&tasks).iter().chain([&synced]) {
        assert_eq!(unread(output), [(WORK, "board::mount::invalid")]);
        let help = output["unreadable_repos"][0]["help"].as_str().unwrap();
        assert_eq!(help, "run `board check /repos/work` to see what is wrong");
    }
    tasks.write("repos/work.json", &whole);
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(unread(&output), []);
    assert_eq!(titles(&output, "available"), ["Report"]);
}

/// A `/queue` that is there and cannot be read is not reported as absent.
#[test]
fn next_says_what_is_wrong_with_a_queue_that_is_there() {
    let tasks = Tasks::new();
    tasks.write("queue.json", r#"{"$type": "tasks/queue/v1", "entries": ["#);
    let refused = tasks.call("next", &[]).unwrap_err();
    assert_eq!(refused["code"], "tasks::next::invalid_queue", "{refused}");
    assert_eq!(refused["fields"]["code"], "board::json::parse");
    tasks.write("queue.json", &link("/gone"));
    let refused = tasks.call("next", &[]).unwrap_err();
    assert_eq!(refused["fields"]["code"], "board::ref::dangling");
    let message = refused["message"].as_str().unwrap();
    assert!(message.contains("the link at /queue"), "{message}");
    tasks.write("other.json", r#"{"$type": "tasks/queue/v1", "entries": 5}"#);
    tasks.write("queue.json", &link("/other"));
    let refused = tasks.call("next", &[]).unwrap_err();
    assert_eq!(refused["code"], "tasks::next::invalid_queue", "{refused}");
    tasks.write("queue.json", &ranked(&[]));
    assert_eq!(tasks.call("next", &[]).unwrap()["total"], 0);
}

/// A reference to a path that plugin code never reads, to a path that is
/// not one, to a record of another type and to one its schema refuses.
#[test]
fn no_reference_of_one_task_stops_a_listing_of_the_others() {
    let tasks = Tasks::new();
    tasks.write("tasks/real.md", &open("Real", json!({})));
    tasks.write("tasks/bad.md", &task("Bad", "waiting", &json!({}), ""));
    tasks.write("orders/a.json", r#"{"$type": "attention/order/v1"}"#);
    let loops = [("one", "/two"), ("two", "/one")];
    for (name, target) in loops {
        tasks.write(&format!("{name}.json"), &link(target));
    }
    let names = [
        "/.board/board.json",
        "/orders/a",
        "/tasks//x.md",
        "/tasks/../x.md",
        "/projects/garden.md",
        "/projects",
        "/tasks/bad.md",
        "/one",
    ];
    for (at, name) in names.iter().enumerate() {
        let fields = json!({"parent": name, "context": ["/foreign/gone", name]});
        tasks.write(&format!("tasks/t{at}.md"), &open(&format!("T{at}"), fields));
    }
    let output = tasks.call("available", &["--repo", "/"]).unwrap();
    let held = output["available"]["total"].as_u64().unwrap();
    let left = output["unreadable"]["total"].as_u64().unwrap();
    assert!(shown(&output).contains(&"Real".to_owned()), "{output}");
    assert_eq!(
        held + left,
        names.len() as u64 + 2,
        "each is listed or named: {output}"
    );
    let about = ["--context", "/tasks/real.md"];
    assert_eq!(
        shown(&tasks.call("available", &about).unwrap()),
        Vec::<String>::new()
    );
}

#[test]
fn a_foreign_context_that_is_a_link_to_nothing_leaves_the_other_tasks_listed() {
    let tasks = Tasks::new();
    tasks.write("foreign/dead.json", &link("/foreign/gone"));
    let dead = json!({"context": ["/foreign/dead"]});
    tasks.write("tasks/a.md", &open("A", dead));
    tasks.write("tasks/b.md", &open("B", json!({"context": [GARDEN]})));
    let output = tasks.call("available", &["--context", GARDEN]).unwrap();
    assert_eq!(shown(&output), ["B"]);
    assert_eq!(shown(&tasks.call("available", &[]).unwrap()), ["A", "B"]);
}

#[test]
fn next_names_a_queued_link_whose_target_is_gone_and_follows_its_twin() {
    let tasks = Tasks::new();
    tasks.write("tasks/a.md", &open("A", json!({})));
    tasks.write("tasks/b.md", &open("B", json!({})));
    tasks.write("tasks/dead.md.json", &link("/tasks/gone.md"));
    tasks.write("tasks/linked.md.json", &link("/tasks/b.md"));
    tasks.write(
        "queue.json",
        &ranked(&["/tasks/dead.md", "/tasks/linked.md", "/tasks/a.md"]),
    );
    let output = tasks.call("next", &[]).unwrap();
    assert_eq!(titles_of(&output), ["B", "A"]);
    assert_eq!(output["skipped"]["unreadable"], 1);
    let dead = json!([{"path": "/tasks/dead.md", "code": "tasks::task::not_found"}]);
    assert_eq!(output["unreadable"], json!({"tasks": dead, "total": 1}));
}

fn titles_of(output: &Value) -> Vec<&str> {
    (output["tasks"].as_array().unwrap().iter())
        .map(|task| task["title"].as_str().unwrap())
        .collect()
}

/// The clone is here and lacks the commit that the mount names. The twins
/// are a code repository in the same state, which is never named, and the
/// same notes repo once its mount reads.
#[test]
fn a_listing_names_the_notes_repo_it_cannot_read_and_lists_the_rest_and_its_twin_names_nothing() {
    let tasks = Tasks::new();
    tasks.mounted();
    tasks.notes_repo("code", None, &[]);
    tasks.write("tasks/own.md", &open("Own", json!({})));
    tasks.write(
        "queue.json",
        &ranked(&["/repos/work/tasks/report.md", "/tasks/own.md"]),
    );
    let before = pinned(&tasks);
    for output in listings(&tasks) {
        assert_eq!(unread(&output), [], "{output}");
    }
    let missing = json!("1111111111111111111111111111111111111111");
    repoint(&tasks, "code", |pointer| {
        pointer["commit"] = missing.clone();
    });
    repoint(&tasks, "work", |pointer| pointer["commit"] = missing);
    let all = listings(&tasks);
    for output in &all {
        assert_eq!(unread(output), [(WORK, BEHIND)], "{output}");
        let help = output["unreadable_repos"][0]["help"].as_str().unwrap();
        assert!(
            help.contains("`board tasks sync --repo /repos/work`"),
            "{help}"
        );
    }
    assert_eq!(shown(&all[0]), ["Own"]);
    assert_eq!(titles_of(&all[2]), ["Own"]);
    assert_eq!(
        all[2]["unreadable"]["tasks"],
        json!([{"path": "/repos/work/tasks/report.md", "code": "board::ref::unreadable"}])
    );
    let covered = tasks
        .call("available", &["--remote", "example-org/a"])
        .unwrap();
    assert_eq!(unread(&covered), [(WORK, BEHIND)]);
    let elsewhere = tasks
        .call("available", &["--remote", "elsewhere/a"])
        .unwrap();
    assert_eq!(unread(&elsewhere), [], "the repo does not cover it");
    assert_eq!(
        unread(&tasks.call("available", &["--repo", "/"]).unwrap()),
        []
    );
    repoint(&tasks, "work", |pointer| pointer["commit"] = before);
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(
        (unread(&output), shown(&output)),
        (vec![], vec!["Own".to_owned(), "Report".to_owned()])
    );
}

/// No clone is on this computer, so nothing here says whether the mount is
/// a notes repo, and it is named.
#[test]
fn a_mount_without_a_clone_is_named_by_each_listing_and_by_sync_which_syncs_the_others() {
    let tasks = Tasks::new();
    tasks.mounted();
    tasks.write("tasks/own.md", &open("Own", json!({})));
    tasks.write("queue.json", &ranked(&["/tasks/own.md"]));
    let away = tasks.beside.path().join("no-such-clone");
    let away = away.to_str().unwrap().to_owned();
    repoint(&tasks, "work", |pointer| pointer["repo"] = json!(away));
    for output in listings(&tasks) {
        assert_eq!(unread(&output), [(WORK, GONE)], "{output}");
        let help = output["unreadable_repos"][0]["help"].as_str().unwrap();
        assert!(
            help.contains(&away) && help.contains("board rm /repos/work"),
            "{help}"
        );
    }
    let output = tasks.call("sync", &[]).unwrap();
    assert_eq!(output["repos"], json!(["/repos/personal"]));
    assert_eq!(unread(&output), [(WORK, GONE)]);
    for capability in ["sync", "available"] {
        let refused = tasks.refused(capability, &["--repo", WORK]);
        assert_eq!(refused["code"], "tasks::repo::unreadable", "{refused}");
        let fields = &refused["fields"];
        assert_eq!(
            (&fields["repo"], &fields["code"]),
            (&json!(WORK), &json!(GONE))
        );
        let hint = refused["recovery"]["text"].as_str().unwrap();
        assert!(hint.contains(&away), "{hint}");
    }
    let output = tasks.call("sync", &["--repo", "/repos/personal"]).unwrap();
    assert_eq!(
        output,
        json!({"repos": ["/repos/personal"], "fresh": ["/repos/personal"], "unreadable_repos": []})
    );
}

/// Two computers, from start to end: the other one wrote a task and pushed
/// the notes and the board, and the board arrives here before the notes.
#[test]
fn sync_fetches_the_commit_a_mount_names_when_the_board_arrived_before_the_notes() {
    let ways: [&[&str]; 3] = [&[], &["--repo", WORK], &["--remote", "example-org/a"]];
    for flags in ways {
        let tasks = Tasks::new();
        let work = tasks.mounted();
        let head = written_elsewhere(&tasks);
        let before = tasks.call("available", &[]).unwrap();
        assert_eq!(
            (shown(&before), unread(&before)),
            (vec![], vec![(WORK, BEHIND)])
        );
        let output = tasks.call("sync", flags).unwrap();
        let synced = output["repos"].as_array().unwrap();
        assert!(synced.contains(&json!(WORK)), "{flags:?}: {output}");
        assert_eq!(unread(&output), []);
        assert_eq!(git(&work, &["rev-parse", "HEAD"]), head);
        assert_eq!(pinned(&tasks), json!(head));
        let after = tasks.call("available", &[]).unwrap();
        assert_eq!(
            (shown(&after), unread(&after)),
            (vec!["Plan".to_owned(), "Report".to_owned()], vec![])
        );
    }
}

/// A task that only this clone holds and one that only the other computer's
/// holds both reach the board, and both reach the remote.
#[test]
fn sync_joins_a_task_written_here_with_the_one_the_mount_names() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    write_file(&work.join("tasks/here.md"), &open("Here", json!({})));
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "here"]);
    written_elsewhere(&tasks);
    tasks.call("sync", &[]).unwrap();
    let after = tasks.call("available", &[]).unwrap();
    assert_eq!(shown(&after), ["Here", "Plan", "Report"]);
    let remote = tasks.beside.path().join("work.git");
    let pushed = git(&remote, &["ls-tree", "-r", "--name-only", "main", "tasks"]);
    assert_eq!(pushed, "tasks/here.md\ntasks/plan.md\ntasks/report.md");
}

/// The other computer pushed the board and not the notes, or the remote
/// does not answer: sync says so, and the mount keeps the commit it names.
#[test]
fn sync_leaves_a_mount_whose_commit_it_cannot_fetch_and_is_refused_naming_it() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    let head = written_elsewhere(&tasks);
    let remote = git(&work, &["remote", "get-url", "origin"]);
    let refused = |code: &str| {
        let refused = tasks.refused("sync", &[]);
        assert_eq!(refused["code"], "tasks::sync::failed", "{refused}");
        assert_eq!(
            refused["fields"]["failed"],
            json!([{"repo": WORK, "code": code}])
        );
        assert_eq!(refused["fields"]["synced"], json!(["/repos/personal"]));
        assert_eq!(pinned(&tasks), json!(head), "the mount is not moved back");
        refused["recovery"]["text"].as_str().unwrap().to_owned()
    };
    git(
        &work,
        &["remote", "set-url", "origin", "/no/such/remote.git"],
    );
    refused("board::sync::failed");
    git(&work, &["remote", "set-url", "origin", &remote]);
    let bare = Path::new(&remote);
    git(bare, &["update-ref", "refs/heads/main", "main~1"]);
    let hint = refused(BEHIND);
    assert!(hint.contains("on the computer that wrote it"), "{hint}");
    git(bare, &["update-ref", "refs/heads/main", &head]);
    tasks.call("sync", &[]).unwrap();
    assert_eq!(
        shown(&tasks.call("available", &[]).unwrap()),
        ["Plan", "Report"]
    );
}

/// A new task whose repo is mounted and unreadable is refused, where it
/// would otherwise go to another repo, and is written there after a sync.
#[test]
fn add_is_refused_when_the_repo_it_routes_to_cannot_be_read_and_lands_there_after_a_sync() {
    let tasks = Tasks::new();
    tasks.mounted();
    written_elsewhere(&tasks);
    let flags = ["--title", "Call", "--remote", "example-org/a"];
    let refused = tasks.refused("add", &flags);
    assert_eq!(refused["code"], "tasks::repo::unreadable", "{refused}");
    let personal = tasks.call("add", &["--title", "Milk", "--remote", "elsewhere/a"]);
    assert_eq!(personal.unwrap()["repo"], "/repos/personal");
    tasks.call("sync", &[]).unwrap();
    assert_eq!(tasks.call("add", &flags).unwrap()["repo"], WORK);
}

/// A notes-repo.json that its schema refuses or that does not parse says
/// nothing of what the repo covers, so a listing reads the repo.
#[test]
fn a_listing_reads_a_repo_whose_notes_record_is_invalid_or_does_not_parse() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    let records = [
        r#"{"$type": "notes/repo/v1", "covers": "all"}"#,
        r#"{"$type": "notes/repo/v1", "covers": ["#,
    ];
    for record in records {
        write_file(&work.join("notes-repo.json"), record);
        git(&work, &["add", "."]);
        git(&work, &["commit", "-qm", "broken"]);
        tasks.mount("work", &work);
        for flags in [&[][..], &["--remote", "elsewhere/a"]] {
            let output = tasks.call("available", flags).unwrap();
            assert_eq!(
                titles(&output, "available"),
                ["Report"],
                "{record} {flags:?}"
            );
            assert_eq!(output["repos"], json!(["/", "/repos/personal", WORK]));
        }
    }
}

/// Replaces the notes-repo.json of the clone `root`, mounted as `name`, with
/// `record`, or with a symbolic link to nothing when `record` is None, and
/// mounts the commit.
fn renote(tasks: &Tasks, name: &str, root: &Path, record: Option<&str>) {
    let file = root.join("notes-repo.json");
    git(root, &["rm", "-qf", "notes-repo.json"]);
    match record {
        Some(record) => write_file(&file, record),
        None => std::os::unix::fs::symlink("gone.json", &file).unwrap(),
    }
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "the notes record"]);
    tasks.mount(name, root);
}

/// The titles of `section`, sorted.
fn sorted(output: &Value, section: &str) -> Vec<String> {
    let mut all = titles(output, section);
    all.sort();
    all
}

/// A notes-repo.json that is a symbolic link to nothing says nothing of
/// what the repo covers either, so every listing reads the repo and its
/// tasks, also when two mounted repos each have one. The twin is the same
/// repos with their records back, which a remote neither covers leaves out.
#[test]
fn a_listing_reads_repos_whose_notes_records_are_symlinks_to_nothing_and_their_twins_by_their_records()
 {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    let plan = open("Plan", json!({"reviewed": day(-30)}));
    let other = tasks.notes_repo(
        "other",
        Some(json!({"covers": ["other-org/*"]})),
        &[("plan", &plan)],
    );
    tasks.write("queue.json", &ranked(&["/repos/work/tasks/report.md"]));
    let record = std::fs::read_to_string(work.join("notes-repo.json")).unwrap();
    let records = std::fs::read_to_string(other.join("notes-repo.json")).unwrap();
    renote(&tasks, "work", &work, None);
    renote(&tasks, "other", &other, None);
    let repos = json!(["/", "/repos/other", "/repos/personal", WORK]);
    let elsewhere = ["--remote", "elsewhere/a"];
    for flags in [&[][..], &elsewhere] {
        let output = tasks.call("available", flags).unwrap();
        assert_eq!(
            sorted(&output, "available"),
            ["Plan", "Report"],
            "{flags:?}"
        );
        assert_eq!(output["repos"], repos, "{flags:?}");
        let tree = tasks.call("tree", &[&["--root", "true"][..], flags].concat());
        assert_eq!(tree.unwrap()["total"], 2, "{flags:?}");
    }
    let next = tasks.call("next", &[]).unwrap();
    assert_eq!(titles_of(&next), ["Report"]);

    renote(&tasks, "work", &work, Some(&record));
    renote(&tasks, "other", &other, Some(&records));
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(sorted(&output, "available"), ["Plan", "Report"]);
    let output = tasks.call("available", &elsewhere).unwrap();
    assert_eq!(titles(&output, "available"), Vec::<String>::new());
    assert_eq!(output["repos"], json!(["/", "/repos/personal"]));
}

/// What `board.records` gives a plugin of the board for the arguments
/// `input`.
fn rows(tasks: &Tasks, input: &Value) -> Vec<Value> {
    let capability = json!({
        "name": "list", "description": "List.", "input": {"type": "object"},
        "output": {"type": "object"}, "read_only": true,
    });
    let record = json!({
        "$type": "board/plugin/v1", "summary": "Lists.", "capabilities": [capability],
    });
    tasks.write("plugins/lister/plugin.json", &record.to_string());
    tasks.write(
        "plugins/lister/main.star",
        "def list(input):\n    return {'rows': board.records(**input)}\n",
    );
    let input = input.to_string();
    let mut arguments = vec!["--json", "plugin", "run", "--name", "lister"];
    arguments.extend(["--capability", "list", "--input", &input]);
    let output = tasks.run(&arguments, 0, None, "");
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let document = json(&output);
    let rows = document["data"]["output"]["rows"].as_array();
    rows.unwrap_or_else(|| panic!("{document}")).clone()
}

/// `board.records(type = "board/mount/v1")` gives the mounts and the links
/// of this board and of the boards it mounts, readable or not, and no other
/// call gives one.
#[test]
fn records_of_the_mount_type_are_the_mounts_and_links_and_every_other_call_leaves_them_out() {
    let tasks = Tasks::new();
    tasks.mounted();
    tasks.write("alias.json", &link(GARDEN));
    tasks.write("dead.json", &link("/gone"));
    tasks.write("odd.json", r#"{"$type": "board/mount/v1", "repo": 5}"#);
    tasks.write("repos/same.json", &link(WORK));
    let head = json!("1111111111111111111111111111111111111111");
    repoint(&tasks, "work", |pointer| pointer["commit"] = head);
    let list = |input: Value| rows(&tasks, &input);
    let mounts = list(json!({"type": "board/mount/v1"}));
    let shown: Vec<Value> = (mounts.iter())
        .map(|row| {
            json!([
                row["path"],
                row["type"],
                row["degraded"],
                row["board"],
                row["body"]
            ])
        })
        .collect();
    assert_eq!(
        shown,
        [
            json!(["/alias", "board/mount/v1", null, "/", {}]),
            json!(["/dead", "board/mount/v1", "board::ref::dangling", "/", {}]),
            json!(["/odd", null, "board::mount::invalid", "/", {}]),
            json!(["/repos/personal", "board/mount/v1", null, "/", null]),
            json!(["/repos/same", "board/mount/v1", BEHIND, "/", {}]),
            json!([WORK, "board/mount/v1", BEHIND, "/", null]),
        ]
    );
    let under = list(json!({"type": "board/mount/v1", "glob": "/repos/w*"}));
    assert_eq!(under, mounts[5..]);
    let others = [
        json!({}),
        json!({"under": "/repos"}),
        json!({"glob": "/repos/*"}),
        json!({"type": "board/repo/v1"}),
        json!({"type": "tasks/task/v2"}),
    ];
    for input in others {
        for row in list(input.clone()) {
            assert_ne!(row["type"], "board/mount/v1", "{input}: {row}");
        }
    }
    let keys = |row: &Value| row.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let record = &list(json!({"type": "notes/repo/v1"}))[0];
    assert_eq!(
        keys(&mounts[0]),
        keys(record),
        "a mount or a link has no field of its own"
    );
}

/// A board at `/repos/team` whose mount of the notes repo `work` names
/// `commit`, which no mount of the calling board reads.
fn only_the_teams(tasks: &Tasks, commit: &str) -> Scenario {
    let team = added::mounted_twice(tasks, &["work"]);
    let mut pointer: Value = serde_json::from_str(&tasks.read("repos/work.json")).unwrap();
    pointer["commit"] = json!(commit);
    team.write("repos/work.json", Item::Fresh(&pointer.to_string()));
    git(
        team.workdir(),
        &["commit", "-q", "--allow-empty", "-am", "its mount"],
    );
    tasks.mount("team", team.workdir());
    git(tasks.board.workdir(), &["rm", "-q", "repos/work.json"]);
    team
}

/// A notes repo that only a mounted board mounts: the listing says in which
/// board to sync, and once the clone holds the commit it names nothing.
#[test]
fn a_listing_names_the_board_to_sync_for_a_repo_only_it_mounts_and_its_twin_names_nothing() {
    let nested = "/repos/team/repos/work";
    let tasks = Tasks::new();
    tasks.mounted();
    let _team = only_the_teams(&tasks, "1111111111111111111111111111111111111111");
    tasks.write("queue.json", &ranked(&["/projects/garden.md"]));
    for output in listings(&tasks) {
        assert_eq!(unread(&output), [(nested, BEHIND)], "{output}");
        let help = output["unreadable_repos"][0]["help"].as_str().unwrap();
        let said = "`board tasks sync` in the board mounted at /repos/team";
        assert!(help.contains(said), "{help}");
    }
    let output = tasks.call("sync", &[]).unwrap();
    assert_eq!(output["repos"], json!(["/repos/personal"]));
    assert_eq!(unread(&output), [(nested, BEHIND)]);
    let refused = tasks.refused("sync", &["--repo", nested]);
    assert_eq!(refused["code"], "tasks::repo::unreadable", "{refused}");

    let tasks = Tasks::new();
    tasks.mounted();
    let commit = pinned(&tasks);
    let _team = only_the_teams(&tasks, commit.as_str().unwrap());
    tasks.write("queue.json", &ranked(&["/projects/garden.md"]));
    let all = listings(&tasks);
    for output in &all {
        assert_eq!(unread(output), [], "{output}");
    }
    assert_eq!(shown(&all[0]), ["Report"]);
}

/// The board's own mount reads the clone, so the older mount that a mounted
/// board has of it hides no task.
#[test]
fn a_repo_that_another_mount_reads_is_not_named() {
    let tasks = Tasks::new();
    tasks.mounted();
    let team = added::mounted_twice(&tasks, &["work"]);
    let mut pointer: Value = serde_json::from_str(&tasks.read("repos/work.json")).unwrap();
    pointer["commit"] = json!("1111111111111111111111111111111111111111");
    team.write("repos/work.json", Item::Fresh(&pointer.to_string()));
    git(
        team.workdir(),
        &["commit", "-q", "--allow-empty", "-am", "its mount"],
    );
    tasks.mount("team", team.workdir());
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(
        (unread(&output), shown(&output)),
        (vec![], vec!["Report".to_owned()])
    );
}

/// A mounted board that cannot be read hides the notes repos it mounts, so
/// it is named, and one that mounts none is not.
#[test]
fn a_mounted_board_that_is_behind_is_named_when_it_mounts_a_notes_repo() {
    let tasks = Tasks::new();
    tasks.mounted();
    let team = added::mounted_twice(&tasks, &["work"]);
    let missing = json!("1111111111111111111111111111111111111111");
    repoint(&tasks, "team", |pointer| {
        pointer["commit"] = missing.clone();
    });
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(unread(&output), [("/repos/team", BEHIND)]);
    let help = output["unreadable_repos"][0]["help"].as_str().unwrap();
    assert!(help.contains("`board sync` in its clone"), "{help}");
    git(team.workdir(), &["rm", "-q", "repos/work.json"]);
    git(team.workdir(), &["commit", "-qm", "mounts none"]);
    assert_eq!(unread(&tasks.call("available", &[]).unwrap()), []);
}

/// A notes repo that a repo record mounts as its `checkout` is named, synced
/// and given by `board.records` as any other mount, with its own type.
#[test]
fn a_notes_repo_mounted_by_a_repo_records_checkout_is_named_and_synced() {
    let tasks = Tasks::new();
    tasks.mounted();
    written_elsewhere(&tasks);
    let mut pointer: Value = serde_json::from_str(&tasks.read("repos/work.json")).unwrap();
    pointer.as_object_mut().unwrap().remove("$type");
    let record = json!({
        "$type": "board/repo/v1", "remote": "github.com/example-org/notes", "checkout": pointer,
    });
    tasks.write("repos/work.json", &record.to_string());
    let given = rows(
        &tasks,
        &json!({"type": "board/mount/v1", "under": "/repos"}),
    );
    assert_eq!(given[1]["type"], "board/repo/v1", "{given:?}");
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(unread(&output), [(WORK, BEHIND)]);
    tasks.call("sync", &[]).unwrap();
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(
        (unread(&output), shown(&output)),
        (vec![], vec!["Plan".to_owned(), "Report".to_owned()])
    );
}

/// A notes repo whose own copy of the task schemas checks no reference, so
/// a task with a broken one is not degraded: a parent or blocker that is a
/// link to nothing, goes through a mount Board cannot read, or holds `..`
/// stops no listing. The task has no parent, the blocker counts as not
/// done, and the twins, a parent and a blocker through a working link, are
/// followed.
#[test]
fn a_broken_reference_its_repos_schema_does_not_check_stops_no_listing_and_a_working_link_is_followed()
 {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    for version in ["v2", "v3"] {
        let file = work.join(format!(".board/types/tasks/task/{version}.schema.json"));
        let mut schema: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        schema["properties"]["parent"] = json!({"type": "string"});
        schema["properties"]["after"] = json!({"type": "array", "items": {"type": "string"}});
        write_file(&file, &schema.to_string());
    }
    write_file(
        &work.join("tasks/linked.md.json"),
        &link("/tasks/report.md"),
    );
    write_file(&work.join("tasks/dead.md.json"), &link("/tasks/gone.md"));
    let lost = json!({
        "$type": "board/mount/v1", "repo": "/nowhere/clone", "follow": "main",
        "commit": "1111111111111111111111111111111111111111",
    });
    write_file(&work.join("repos/lost.json"), &lost.to_string());
    let broken = [
        "/tasks/dead.md",
        "/repos/lost/tasks/x.md",
        "/tasks/../tasks/report.md",
    ];
    for (at, target) in broken.iter().enumerate() {
        let child = open(&format!("Child {at}"), json!({"parent": target}));
        write_file(&work.join(format!("tasks/child-{at}.md")), &child);
        let later = open(&format!("Later {at}"), json!({"after": [target]}));
        write_file(&work.join(format!("tasks/later-{at}.md")), &later);
    }
    let child = open("Linked child", json!({"parent": "/tasks/linked.md"}));
    write_file(&work.join("tasks/linked-child.md"), &child);
    let later = open("Linked later", json!({"after": ["/tasks/linked.md"]}));
    write_file(&work.join("tasks/linked-later.md"), &later);
    git(&work, &["add", "."]);
    git(
        &work,
        &["commit", "-qm", "references the schema does not check"],
    );
    tasks.mount("work", &work);
    let queued: Vec<String> = (0..broken.len())
        .flat_map(|at| {
            [
                format!("/repos/work/tasks/child-{at}.md"),
                format!("/repos/work/tasks/later-{at}.md"),
            ]
        })
        .collect();
    let queued: Vec<&str> = queued.iter().map(String::as_str).collect();
    tasks.write("queue.json", &ranked(&queued));

    let [available, tree, next] = listings(&tasks);
    assert_eq!(
        shown(&available),
        ["Child 0", "Child 1", "Child 2", "Linked child"],
        "{available}"
    );
    for each in available["available"]["tasks"].as_array().unwrap() {
        let parent = (each["title"] == "Linked child").then_some("/repos/work/tasks/report.md");
        assert_eq!(each["parent"], json!(parent), "{each}");
    }
    assert_eq!(available["unreadable"]["total"], 0, "{available}");
    // Nine tasks in eight trees: the linked child is under Report.
    assert_eq!(tree["total"], 8, "{tree}");
    assert_eq!(
        titles_of(&next),
        ["Child 0", "Child 1", "Child 2"],
        "{next}"
    );
    for (at, target) in broken.iter().enumerate() {
        let path = format!("/repos/work/tasks/later-{at}.md");
        let waits = tasks.call("tree", &["--path", &path]).unwrap();
        let blocker = format!("{WORK}{target}");
        assert_eq!(waits["tree"]["blocked_by"], json!([blocker]), "{waits}");
    }
    let report = (tasks.call("tree", &["--path", "/repos/work/tasks/report.md"])).unwrap();
    let under: Vec<&Value> = (report["tree"]["children"].as_array().unwrap().iter())
        .map(|child| &child["title"])
        .collect();
    assert_eq!(under, [&json!("Linked child")], "{report}");
    let path = "/repos/work/tasks/linked-later.md";
    let waits = tasks.call("tree", &["--path", path]).unwrap();
    assert_eq!(
        waits["tree"]["blocked_by"],
        json!(["/repos/work/tasks/report.md"])
    );
}
