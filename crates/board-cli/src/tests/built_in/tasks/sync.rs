//! `sync`, the one call that reaches a remote: it syncs the clone of each
//! notes repo in scope and moves the board's mount to it. Every other call
//! reads and writes at the commit the mount pins.

use super::*;

const REPORT: &str = "/repos/work/tasks/report.md";

/// Commits `text` at `path` in a phone's clone of the notes repo `name`
/// and pushes it.
fn pushed_from_a_phone(tasks: &Tasks, name: &str, path: &str, text: &str) {
    let phone = tasks.phone(name);
    write_file(&phone.join(path), text);
    git(&phone, &["add", "."]);
    git(&phone, &["commit", "-qm", "from the phone"]);
    git(&phone, &["push", "-q"]);
}

/// The commit the board's mount of `name` pins.
fn pinned(tasks: &Tasks, name: &str) -> String {
    let pointer: Value = serde_json::from_str(&tasks.read(&format!("repos/{name}.json"))).unwrap();
    pointer["commit"].as_str().unwrap().to_owned()
}

fn answer(repos: &[(&str, Option<&str>)]) -> Value {
    let failed = repos.iter().filter(|(_, code)| code.is_some()).count();
    let repos: Vec<Value> = (repos.iter())
        .map(|(repo, code)| json!({"repo": repo, "code": code}))
        .collect();
    json!({"repos": repos, "failed": failed})
}

#[test]
fn sync_pushes_each_notes_repos_commits_and_brings_in_the_remotes() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    tasks.call("done", &["--path", REPORT]).unwrap();
    pushed_from_a_phone(&tasks, "work", "tasks/plan.md", &open("Plan", json!({})));
    let before = tasks.call("available", &[]).unwrap();
    assert_eq!(shown(&before), Vec::<String>::new(), "no other call syncs");
    let output = tasks.call("sync", &[]).unwrap();
    assert_eq!(
        output,
        answer(&[("/repos/personal", None), ("/repos/work", None)])
    );
    let remote = tasks.beside.path().join("work.git");
    let head = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(git(&remote, &["rev-parse", "main"]), head);
    assert_eq!(pinned(&tasks, "work"), head);
    let report = git(&remote, &["show", "main:tasks/report.md"]);
    assert!(report.contains("status: \"done\""), "{report}");
    assert_eq!(shown(&tasks.call("available", &[]).unwrap()), ["Plan"]);
}

#[test]
fn sync_with_push_false_brings_in_the_remotes_commits_and_pushes_none() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    tasks.call("done", &["--path", REPORT]).unwrap();
    pushed_from_a_phone(&tasks, "work", "tasks/plan.md", &open("Plan", json!({})));
    let remote = tasks.beside.path().join("work.git");
    let before = git(&remote, &["rev-parse", "main"]);
    let flags = ["--repo", "/repos/work", "--push", "false"];
    let output = tasks.call("sync", &flags).unwrap();
    assert_eq!(output, answer(&[("/repos/work", None)]));
    assert_eq!(git(&remote, &["rev-parse", "main"]), before);
    assert!(work.join("tasks/plan.md").exists());
    assert_eq!(shown(&tasks.call("available", &[]).unwrap()), ["Plan"]);
}

#[test]
fn sync_lists_a_repo_whose_remote_is_gone_with_its_code_and_syncs_the_others() {
    let tasks = Tasks::new();
    tasks.mounted();
    tasks.call("add", &["--title", "Buy milk"]).unwrap();
    let remote = tasks.beside.path().join("work.git");
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture takes the remote away, as a network outage would"
    )]
    std::fs::rename(&remote, tasks.beside.path().join("away.git")).unwrap();
    let output = tasks.call("sync", &[]).unwrap();
    assert_eq!(
        output,
        answer(&[
            ("/repos/personal", None),
            ("/repos/work", Some("board::sync::failed"))
        ])
    );
    let personal = tasks.beside.path().join("personal.git");
    let pushed = git(&personal, &["ls-tree", "-r", "--name-only", "main"]);
    assert!(pushed.contains("tasks/buy-milk.md"), "{pushed}");
}

/// A commit only the clone holds reaches the board although the remote
/// does not answer.
#[test]
fn sync_moves_the_mount_to_the_clones_commit_when_the_remote_is_gone() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    write_file(&work.join("tasks/plan.md"), &open("Plan", json!({})));
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "offline"]);
    let gone = tasks.beside.path().join("no-such.git");
    let gone = gone.to_str().unwrap();
    git(&work, &["remote", "set-url", "origin", gone]);
    let output = tasks.call("sync", &["--repo", "/repos/work"]).unwrap();
    assert_eq!(
        output,
        answer(&[("/repos/work", Some("board::sync::failed"))])
    );
    assert_eq!(pinned(&tasks, "work"), git(&work, &["rev-parse", "HEAD"]));
}

#[test]
fn a_sync_past_ten_seconds_is_stopped_and_the_next_one_works() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    git(&work, &["config", "core.sshCommand", "sleep 30 #"]);
    let unreachable = "ssh://git@example.invalid/work.git";
    git(&work, &["remote", "set-url", "origin", unreachable]);
    let flags = ["--repo", "/repos/work"];
    let started = std::time::Instant::now();
    let output = tasks.call("sync", &flags).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(25));
    assert_eq!(
        output,
        answer(&[("/repos/work", Some("board::plugin::program_timeout"))])
    );
    let remote = tasks.beside.path().join("work.git");
    let remote = remote.to_str().unwrap();
    git(&work, &["remote", "set-url", "origin", remote]);
    let output = tasks.call("sync", &flags).unwrap();
    assert_eq!(output, answer(&[("/repos/work", None)]));
}

/// A commit in the clone that the mount does not pin yet makes a write
/// through the mount stale, and the same write lands after a sync.
#[test]
fn a_write_to_a_task_its_mount_is_behind_on_is_refused_and_lands_after_a_sync() {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    let text = std::fs::read_to_string(work.join("tasks/report.md")).unwrap();
    pushed_from_a_phone(
        &tasks,
        "work",
        "tasks/report.md",
        &format!("{text}\nFrom the phone.\n"),
    );
    git(&work, &["pull", "-q", "--ff-only"]);
    let before = git(&work, &["rev-parse", "HEAD"]);
    let refused = tasks.refused("done", &["--path", REPORT]);
    assert_eq!(
        refused["fields"]["refusals"][0]["code"], "board::mount::stale",
        "{refused}"
    );
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), before);
    tasks.call("sync", &["--repo", "/repos/work"]).unwrap();
    let output = tasks.call("done", &["--path", REPORT]).unwrap();
    assert_eq!(output["status"], "done");
    let written = std::fs::read_to_string(work.join("tasks/report.md")).unwrap();
    assert!(written.ends_with("\nFrom the phone.\n"), "{written}");
}

#[test]
fn add_finds_a_parent_once_a_sync_pulled_it() {
    let tasks = Tasks::new();
    tasks.mounted();
    pushed_from_a_phone(&tasks, "work", "tasks/plan.md", &open("Plan", json!({})));
    let flags = [
        "--title",
        "Child",
        "--repo",
        "/repos/work",
        "--parent",
        "/repos/work/tasks/plan.md",
    ];
    let refused = tasks.refused("add", &flags);
    assert_eq!(refused["code"], "tasks::add::parent_not_found");
    tasks.call("sync", &["--repo", "/repos/work"]).unwrap();
    let output = tasks.call("add", &flags).unwrap();
    assert_eq!(output["path"], "/repos/work/tasks/child.md");
}
