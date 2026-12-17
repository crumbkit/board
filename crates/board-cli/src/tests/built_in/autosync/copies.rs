//! The one task about boards that hold their own copy of a built-in
//! plugin's code: opened once, rewritten when the list of plugins changes,
//! closed when the copies are gone, and left closed when a person closed
//! it. The sync goes on with the code built into Board, and a copy of the
//! tasks plugin does not hide the task.

use super::*;

const HERE: &str = "The personal board holds its own plugin code, seen on mac-a";
const ELSEWHERE: &str = "One of the boards this Mac syncs holds its own plugin code, seen on mac-a";

/// Code that fails if it runs, so a copy that ran would stop the round.
const FAILS: &str = "fail('THE COPY RAN')\n";

/// The files of a copy of the built-in plugin `name`.
fn copy_of(name: &str) -> [(String, String); 2] {
    let record =
        json!({"$type": "board/plugin/v1", "summary": "A copy.", "customises": name}).to_string();
    [
        (format!("plugins/{name}/plugin.json"), record),
        (format!("plugins/{name}/main.star"), FAILS.to_owned()),
    ]
}

/// Writes a copy of each of `names` into the personal board.
fn copied_here(mac: &Mac, names: &[&str]) {
    for name in names {
        for (path, text) in copy_of(name) {
            mac.personal.write(&path, &text);
        }
    }
}

/// Deletes the copy of each of `names` from the personal board.
fn removed_here(mac: &Mac, names: &[&str]) {
    for name in names {
        mac.personal
            .board
            .write(&format!("plugins/{name}"), Item::Deleted);
    }
}

/// The text of the task for copies of `names` in the personal board.
fn here_text(names: &str, logs: &str, folders: &str) -> String {
    format!(
        "The personal board holds its own copy of the code of these built-in plugins: {names}.\n\nBoard does not run a copy unless somebody types `board plugin run`. The sync goes on with Board's built-in code.\n\nIf you do not know where a copy came from, run `git log -- {logs}` in the board's folder to see who added it, and remove {folders}. This task then closes itself.\n\nIf you want to keep the copies, close this task. It comes back only when the list of plugins changes.\n"
    )
}

/// Each task file in the personal board with `title`, by status.
fn titled(mac: &Mac, title: &str) -> Vec<(String, String)> {
    let tasks = mac.personal.board.workdir().join("tasks");
    let mut found: Vec<(String, String)> = (std::fs::read_dir(tasks).into_iter().flatten())
        .map(|entry| entry.unwrap().path())
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            text.contains(&format!("title: \"{title}\"")).then(|| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (format!("/tasks/{name}"), text)
            })
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_copy_in_the_personal_board_opens_one_task_and_a_second_round_writes_nothing() {
    let (mac, _shared) = team();
    copied_here(&mac, &["plans", "tasks"]);
    let (ok, boards) = mac.round();
    assert!(ok, "the sync goes on: {boards:?}");
    let open = mac.open_tasks();
    assert_eq!(open.keys().collect::<Vec<_>>(), [HERE]);
    let task = &open[HERE];
    let text = here_text(
        "plans, tasks",
        "plugins/plans plugins/tasks",
        "the folders `/plugins/plans/` and `/plugins/tasks/`",
    );
    assert!(task.ends_with(&text), "{task}");
    assert!(task.contains("/autosync/boards/team"), "{task}");
    assert_eq!(
        mac.logged("osascript"),
        [
            "The personal board holds its own code for these plugins: plans, tasks. Board did not run it. A task says what to do."
        ]
    );
    mac.round();
    assert_eq!(mac.open_tasks(), open);
    assert_eq!(mac.logged("osascript").len(), 1);
}

#[test]
fn a_changed_list_rewrites_the_task_and_removing_the_copies_closes_it() {
    let (mac, _shared) = team();
    copied_here(&mac, &["plans", "tasks"]);
    mac.round();
    removed_here(&mac, &["plans"]);
    mac.round();
    let open = mac.open_tasks();
    assert_eq!(open.keys().collect::<Vec<_>>(), [HERE]);
    let text = here_text("tasks", "plugins/tasks", "the folder `/plugins/tasks/`");
    assert!(open[HERE].ends_with(&text), "{}", open[HERE]);
    assert_eq!(mac.logged("osascript").len(), 2);
    removed_here(&mac, &["tasks"]);
    let (ok, _) = mac.round();
    assert!(ok);
    assert_eq!(mac.tasks(), Vec::<String>::new());
    let tasks = titled(&mac, HERE);
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    assert!(tasks[0].1.contains("status: \"done\""), "{}", tasks[0].1);
    assert!(
        tasks[0].1.ends_with(
            "The personal board no longer holds its own copy of a built-in plugin's code.\n"
        ),
        "{}",
        tasks[0].1
    );
    copied_here(&mac, &["tasks"]);
    mac.round();
    assert_eq!(
        mac.tasks(),
        [HERE],
        "a copy that comes back opens a new task"
    );
    assert_eq!(titled(&mac, HERE).len(), 2);
}

#[test]
fn a_task_a_person_closed_stays_closed_until_the_list_changes() {
    let (mac, _shared) = team();
    copied_here(&mac, &["plans"]);
    mac.round();
    let path = titled(&mac, HERE)[0].0.clone();
    let (code, done) = mac.run(&["call", "tasks.done", "--path", &path]);
    assert_eq!(code, 0, "{done}");
    mac.round();
    assert_eq!(mac.tasks(), Vec::<String>::new());
    assert_eq!(titled(&mac, HERE).len(), 1);
    assert_eq!(mac.logged("osascript").len(), 1);
    copied_here(&mac, &["tasks"]);
    mac.round();
    assert_eq!(mac.tasks(), [HERE]);
    assert_eq!(mac.logged("osascript").len(), 2);
}

#[test]
fn a_copy_in_another_board_this_mac_syncs_opens_the_task_that_names_no_board() {
    let (mac, shared) = team();
    let files = copy_of("plans");
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    shared.commit(&files);
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    let open = mac.open_tasks();
    assert_eq!(open.keys().collect::<Vec<_>>(), [ELSEWHERE]);
    let text = "One of the boards that mac-a syncs holds its own copy of the code of these built-in plugins: plans.\n\nBoard does not run a copy unless somebody types `board plugin run`. The sync goes on with Board's built-in code.\n\nTo see which board it is, run this on mac-a. It prints the plugins that the personal board holds, then the folder of each board that mac-a syncs and, under it, the plugins that the board holds:\n\n```sh\necho 'The personal board:'; board --personal ls /plugins 2>/dev/null\nboard --personal --json call autosync.status | jq -r '.data.output.boards[].path' | while read -r b; do echo \"$b\" | cat -v; board -C \"$b\" ls /plugins 2>/dev/null; done\n```\n\nIf you do not know where the copy came from, run `git log -- plugins` in that board's folder to see who added it, and ask them before you remove it, because others share the board. This task closes itself when the copy is gone.\n\nIf the copy should stay, close this task. It comes back only when the list changes.\n";
    assert!(open[ELSEWHERE].ends_with(text), "{}", open[ELSEWHERE]);
    let board = shared.clone.workdir().display().to_string();
    assert!(!open[ELSEWHERE].contains(&board), "{}", open[ELSEWHERE]);
    assert_eq!(mac.logged("osascript").len(), 1);
}

#[test]
fn a_board_without_copies_gets_no_task_and_a_dry_run_writes_none() {
    let (mac, _shared) = team();
    let (ok, _) = mac.round();
    assert!(ok);
    assert_eq!(mac.tasks(), Vec::<String>::new());
    copied_here(&mac, &["plans"]);
    let (code, report) = mac.run(&["autosync", "run", "--dry-run"]);
    assert_eq!(code, 0, "{report}");
    assert_eq!(mac.tasks(), Vec::<String>::new());
    assert_eq!(mac.logged("osascript"), Vec::<String>::new());
}

/// copies.star lists every built-in plugin that ships starlark code, so a
/// copy of a new one is not missed.
#[test]
fn the_copies_list_names_every_built_in_plugin_with_starlark_code() {
    let source = include_str!("../../../../../../plugins/autosync/copies.star");
    let list = source.split("BUILT_IN = [").nth(1).unwrap();
    let list = list.split(']').next().unwrap();
    let listed: Vec<&str> = (list.split(','))
        .map(|name| name.trim().trim_matches('"'))
        .filter(|name| !name.is_empty())
        .collect();
    let mut shipped: Vec<String> = (board_plugins::BUILT_IN.0.iter())
        .filter(|plugin| plugin.starlark().is_some())
        .map(|plugin| plugin.manifest().name.as_str().to_owned())
        .collect();
    shipped.sort();
    assert_eq!(listed, shipped);
}

/// Commits a copy of each of `names` to the shared board, in place of
/// whatever copies it held.
fn copied_there(shared: &Shared, names: &[&str]) {
    let files: Vec<(String, String)> = names.iter().flat_map(|name| copy_of(name)).collect();
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    shared.commit(&files);
}

#[test]
fn copies_in_the_personal_board_and_another_board_give_one_notification_that_names_both() {
    let (mac, shared) = team();
    copied_here(&mac, &["plans"]);
    copied_there(&shared, &["tasks"]);
    mac.round();
    assert_eq!(mac.tasks(), [ELSEWHERE]);
    assert_eq!(
        mac.logged("osascript"),
        [
            "The personal board or a board this Mac syncs holds its own code for these plugins: plans, tasks. Board did not run it. A task says what to do."
        ]
    );
}

#[test]
fn copies_that_move_to_the_other_task_close_the_first_with_a_text_that_names_the_other() {
    let (mac, shared) = team();
    copied_here(&mac, &["plans"]);
    mac.round();
    copied_there(&shared, &["tasks"]);
    mac.round();
    assert_eq!(mac.tasks(), [ELSEWHERE]);
    let here = titled(&mac, HERE);
    assert_eq!(here.len(), 1, "{here:?}");
    assert!(here[0].1.contains("status: \"done\""), "{}", here[0].1);
    let moved = format!("The task \"{ELSEWHERE}\" now lists the copies.\n");
    assert!(here[0].1.ends_with(&moved), "{}", here[0].1);

    copied_there(&shared, &[]);
    mac.round();
    assert_eq!(mac.tasks(), [HERE]);
    let elsewhere = titled(&mac, ELSEWHERE);
    assert_eq!(elsewhere.len(), 1, "{elsewhere:?}");
    assert!(
        elsewhere[0].1.contains("status: \"done\""),
        "{}",
        elsewhere[0].1
    );
    let moved = format!("The task \"{HERE}\" now lists the copies.\n");
    assert!(elsewhere[0].1.ends_with(&moved), "{}", elsewhere[0].1);
}

/// A copy hides behind no number of other folders under /plugins/: the
/// job reads the whole listing, past `board ls`'s first 100 rows.
#[test]
fn a_copy_after_more_than_a_hundred_other_folders_in_another_board_still_opens_the_task() {
    let (mac, shared) = team();
    let mut files: Vec<(String, String)> = (0..120)
        .map(|n| (format!("plugins/a{n:03}/note.md"), "A folder.\n".to_owned()))
        .collect();
    files.extend(copy_of("tasks"));
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    shared.commit(&files);
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(mac.tasks(), [ELSEWHERE]);
    assert!(
        mac.open_tasks()[ELSEWHERE].contains("built-in plugins: tasks."),
        "{}",
        mac.open_tasks()[ELSEWHERE]
    );
}

/// A task file whose number after the slug is a digit that is not ASCII,
/// such as `½`, is ordered as the first task, and the round goes on.
#[test]
fn a_task_file_numbered_with_a_digit_that_is_not_ascii_does_not_stop_the_round() {
    let (mac, _shared) = team();
    copied_here(&mac, &["plans"]);
    mac.round();
    let (path, text) = titled(&mac, HERE).remove(0);
    let stem = path.trim_start_matches("/tasks/").trim_end_matches(".md");
    mac.personal.write(&format!("tasks/{stem}-½.md"), &text);
    copied_here(&mac, &["tasks"]);
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    let text = here_text(
        "plans, tasks",
        "plugins/plans plugins/tasks",
        "the folders `/plugins/plans/` and `/plugins/tasks/`",
    );
    let tasks = titled(&mac, HERE);
    assert!(
        tasks.iter().any(|(_, task)| task.ends_with(&text)),
        "{tasks:?}"
    );
}
