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

/// The refusal of a `sync` that synced `synced` and failed on `failed`, a
/// repo and Board's code, and names each in its message.
fn failed(tasks: &Tasks, flags: &[&str], synced: &[&str], (repo, code): (&str, &str)) {
    let refused = tasks.refused("sync", flags);
    assert_eq!(refused["code"], "tasks::sync::failed", "{refused}");
    assert_eq!(refused["fields"]["synced"], json!(synced), "{refused}");
    let expected = json!([{"repo": repo, "code": code}]);
    assert_eq!(refused["fields"]["failed"], expected, "{refused}");
    let message = refused["message"].as_str().unwrap();
    assert!(message.contains(&format!("{repo} ({code})")), "{message}");
    for each in synced {
        assert!(message.contains(each), "{message}");
    }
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
    assert_eq!(output["repos"], json!(["/repos/personal", "/repos/work"]));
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
    assert_eq!(output["repos"], json!(["/repos/work"]));
    assert_eq!(git(&remote, &["rev-parse", "main"]), before);
    assert!(work.join("tasks/plan.md").exists());
    assert_eq!(shown(&tasks.call("available", &[]).unwrap()), ["Plan"]);
}

#[test]
fn sync_is_refused_when_a_remote_is_gone_after_it_synced_the_other_repos_and_its_twin_answers() {
    let tasks = Tasks::new();
    tasks.mounted();
    tasks.call("add", &["--title", "Buy milk"]).unwrap();
    let remote = tasks.beside.path().join("work.git");
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture takes the remote away, as a network outage would"
    )]
    let moved = |from: &Path, to: &Path| std::fs::rename(from, to).unwrap();
    let away = tasks.beside.path().join("away.git");
    moved(&remote, &away);
    // The repo that fails is the first by path, and the next one is synced.
    let gone = ("/repos/work", "board::sync::failed");
    let after = tasks.notes_repo("zoo", Some(json!({"covers": ["zoo/*"]})), &[]);
    write_file(&after.join("tasks/feed.md"), &open("Feed", json!({})));
    git(&after, &["add", "."]);
    git(&after, &["commit", "-qm", "in the clone"]);
    failed(&tasks, &[], &["/repos/personal", "/repos/zoo"], gone);
    let personal = tasks.beside.path().join("personal.git");
    let pushed = git(&personal, &["ls-tree", "-r", "--name-only", "main"]);
    assert!(pushed.contains("tasks/buy-milk.md"), "{pushed}");
    let head = git(&after, &["rev-parse", "HEAD"]);
    let zoo = tasks.beside.path().join("zoo.git");
    assert_eq!(git(&zoo, &["rev-parse", "main"]), head);
    assert_eq!(pinned(&tasks, "zoo"), head);
    moved(&away, &remote);
    let every = json!(["/repos/personal", "/repos/work", "/repos/zoo"]);
    assert_eq!(tasks.call("sync", &[]).unwrap()["repos"], every);
}

/// The board's own folder, whose origin no notes repo covers, so a listing
/// there reads none.
#[test]
fn sync_from_the_boards_own_folder_pushes_a_repo_that_its_origin_does_not_route_to() {
    let tasks = Tasks::new();
    tasks.configure(true);
    let report = open("Report", json!({}));
    let covers = Some(json!({"covers": ["example-org/*"]}));
    let work = tasks.notes_repo("work", covers, &[("report", &report)]);
    let root = tasks.board.workdir();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "fixture"]);
    let origin = "https://github.com/elsewhere/home.git";
    git(root, &["remote", "add", "origin", origin]);
    let from = |capability: &str, flags: &[&str]| tasks.call_with(capability, flags, 0, root, "");
    let listed = from("available", &[]).unwrap();
    assert_eq!(listed["repos"], json!(["/"]));
    let claimed = ["--path", REPORT, "--person", "ana"];
    from("claim", &claimed).unwrap();
    let remote = tasks.beside.path().join("work.git");
    let head = git(&work, &["rev-parse", "HEAD"]);
    assert_ne!(git(&remote, &["rev-parse", "main"]), head);
    let output = from("sync", &[]).unwrap();
    assert_eq!(output["repos"], json!(["/repos/work"]));
    assert_eq!(git(&remote, &["rev-parse", "main"]), head);
}

#[test]
fn sync_for_a_remote_no_repo_covers_or_for_the_boards_own_tree_is_refused_and_for_a_covered_one_syncs()
 {
    let tasks = Tasks::new();
    tasks.configure(true);
    tasks.notes_repo("work", Some(json!({"covers": ["example-org/*"]})), &[]);
    for flags in [["--remote", "elsewhere/home"], ["--repo", "/"]] {
        let refused = tasks.refused("sync", &flags);
        assert_eq!(refused["code"], "tasks::sync::no_repo", "{refused}");
        assert_eq!(refused["fields"]["repos"], json!(["/repos/work"]));
    }
    let output = tasks.call("sync", &["--remote", "example-org/home"]);
    assert_eq!(output.unwrap()["repos"], json!(["/repos/work"]));
}

/// A repo that only a mounted board mounts is that board's to sync: this
/// board cannot move its mount, so a sync of every repo leaves it out.
#[test]
fn sync_leaves_out_a_repo_that_only_a_mounted_board_mounts_and_fails_when_it_is_named() {
    let tasks = Tasks::new();
    tasks.mounted();
    let _team = added::mounted_twice(&tasks, &["work"]);
    git(tasks.board.workdir(), &["rm", "-q", "repos/work.json"]);
    git(tasks.board.workdir(), &["commit", "-qm", "only the team's"]);
    let nested = "/repos/team/repos/work";
    let listed = tasks.call("available", &[]).unwrap();
    assert_eq!(listed["repos"], json!(["/", "/repos/personal", nested]));
    let output = tasks.call("sync", &[]).unwrap();
    assert_eq!(output["repos"], json!(["/repos/personal"]));
    let code = (nested, "board::put::through_mount");
    failed(&tasks, &["--repo", nested], &[], code);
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
    let code = ("/repos/work", "board::sync::failed");
    failed(&tasks, &["--repo", "/repos/work"], &[], code);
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
    let code = ("/repos/work", "board::plugin::program_timeout");
    failed(&tasks, &flags, &[], code);
    assert!(started.elapsed() < std::time::Duration::from_secs(25));
    let remote = tasks.beside.path().join("work.git");
    let remote = remote.to_str().unwrap();
    git(&work, &["remote", "set-url", "origin", remote]);
    let output = tasks.call("sync", &flags).unwrap();
    assert_eq!(output["repos"], json!(["/repos/work"]));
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

#[test]
fn sync_lists_two_gone_remotes_with_their_codes_and_still_syncs_the_third() {
    let tasks = Tasks::new();
    tasks.mounted();
    let zoo = tasks.notes_repo("zoo", Some(json!({"covers": ["zoo/*"]})), &[]);
    write_file(&zoo.join("tasks/feed.md"), &open("Feed", json!({})));
    git(&zoo, &["add", "."]);
    git(&zoo, &["commit", "-qm", "in the clone"]);
    #[expect(
        clippy::disallowed_methods,
        reason = "the fixture takes the remotes away, as a network outage would"
    )]
    let moved = |from: &Path, to: &Path| std::fs::rename(from, to).unwrap();
    for name in ["personal", "work"] {
        let remote = tasks.beside.path().join(format!("{name}.git"));
        moved(
            &remote,
            &tasks.beside.path().join(format!("{name}-away.git")),
        );
    }
    let refused = tasks.refused("sync", &[]);
    assert_eq!(refused["code"], "tasks::sync::failed", "{refused}");
    assert_eq!(
        refused["fields"]["synced"],
        json!(["/repos/zoo"]),
        "{refused}"
    );
    let gone = "board::sync::failed";
    let expected = json!([
        {"repo": "/repos/personal", "code": gone},
        {"repo": "/repos/work", "code": gone},
    ]);
    assert_eq!(refused["fields"]["failed"], expected, "{refused}");
    let head = git(&zoo, &["rev-parse", "HEAD"]);
    let remote = tasks.beside.path().join("zoo.git");
    assert_eq!(git(&remote, &["rev-parse", "main"]), head);
    assert_eq!(pinned(&tasks, "zoo"), head);
}

#[test]
fn a_second_sync_within_30_s_fetches_no_clone_it_just_fetched_and_still_pushes_a_task_added_between()
 {
    let tasks = Tasks::new();
    let work = tasks.mounted();
    let every = json!(["/repos/personal", "/repos/work"]);
    let first = tasks.call("sync", &[]).unwrap();
    assert_eq!((&first["repos"], &first["fresh"]), (&every, &json!([])));
    let again = tasks.call("sync", &[]).unwrap();
    assert_eq!((&again["repos"], &again["fresh"]), (&every, &every));
    let flags = ["--title", "Buy milk", "--repo", "/repos/work"];
    tasks.call("add", &flags).unwrap();
    let added = tasks.call("sync", &[]).unwrap();
    assert_eq!(added["repos"], every);
    assert_eq!(added["fresh"], json!(["/repos/personal"]));
    let remote = tasks.beside.path().join("work.git");
    let head = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(git(&remote, &["rev-parse", "main"]), head);
    assert_eq!(pinned(&tasks, "work"), head);
}
