//! The task a failing board keeps open in the personal board, one for each
//! board on each machine, and the notification each write of it shows.

use super::*;

/// The `team` board with a commit holding a fresh secret, so its round
/// fails with findings.
fn failing() -> (Mac, Shared, ObjectId) {
    let (mac, shared) = team();
    let clean = shared.remote_head();
    let config = format!("{{\"token\": \"{}\"}}", secret());
    shared.commit(&[("notes/config.json", &config)]);
    (mac, shared, clean)
}

/// Drops the clone's commits after `clean` and commits again without the
/// secret, as the owner would, and gives the new commit.
fn fixed(shared: &Shared, clean: ObjectId) -> ObjectId {
    shared
        .clone
        .write(".git/refs/heads/main", Item::File(&format!("{clean}\n")));
    shared.clone.track(clean);
    shared.clone.write("notes/config.json", Item::Deleted);
    shared.commit(&[("notes/config.json", "{}")])
}

const TITLE: &str = "Board sync stopped for the team board on mac-a";

#[test]
fn a_failing_board_opens_one_task_naming_its_outcome_and_a_second_failing_round_writes_nothing() {
    let (mac, _shared, _) = failing();
    mac.round();
    let open = mac.open_tasks();
    assert_eq!(open.keys().collect::<Vec<_>>(), [TITLE]);
    let task = &open[TITLE];
    assert!(task.contains("/autosync/boards/team"), "{task}");
    assert!(task.contains("Outcome: findings"), "{task}");
    assert!(task.contains("The scan made 1 findings."), "{task}");
    assert_eq!(mac.logged("osascript").len(), 1);
    let (_, status) = mac.run(&["autosync", "status"]);
    assert_eq!(
        status["data"]["output"]["boards"][0]["outcome"], "findings",
        "{status}"
    );
    mac.round();
    assert_eq!(mac.open_tasks(), open);
    assert_eq!(mac.logged("osascript").len(), 1);
}

#[test]
fn a_new_outcome_rewrites_the_one_task_and_a_clean_round_closes_it() {
    let (mac, shared, clean) = failing();
    mac.round();
    shared.clone.write(".gitleaksignore", Item::File("x\n"));
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["outcome"], "board_config");
    let open = mac.open_tasks();
    assert_eq!(open.keys().collect::<Vec<_>>(), [TITLE]);
    assert!(
        open[TITLE].contains("Outcome: board_config"),
        "{}",
        open[TITLE]
    );
    assert_eq!(mac.logged("osascript").len(), 2);
    shared.clone.write(".gitleaksignore", Item::Deleted);
    let new = fixed(&shared, clean);
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(shared.remote_head(), new);
    assert_eq!(mac.tasks(), Vec::<String>::new());
    assert_eq!(mac.logged("osascript").len(), 3);
}

#[test]
fn another_machines_clean_round_leaves_this_machines_task_open() {
    let (mac, shared, clean) = failing();
    mac.round();
    fixed(&shared, clean);
    let (ok, _) = mac.round_on("mac-b");
    assert!(ok);
    assert_eq!(mac.tasks(), [TITLE]);
    let (ok, _) = mac.round();
    assert!(ok);
    assert_eq!(mac.tasks(), Vec::<String>::new());
}

#[test]
fn a_failing_board_does_not_stop_the_next_and_the_run_exits_non_zero() {
    let mac = Mac::new();
    let bad = Shared::new();
    let good = Shared::new();
    mac.add("a-bad", &bad, &["git@example.com:o/r.git"]);
    mac.add("b-good", &good, &[&good.origin()]);
    let new = good.commit(&[("notes/a.json", "{}")]);
    let (ok, boards) = mac.round();
    assert!(!ok);
    assert_eq!(boards["a-bad"]["code"], "autosync::origin::not_allowed");
    assert_eq!(boards["b-good"]["outcome"], "synced");
    assert_eq!(good.remote_head(), new);
    assert_eq!(
        mac.tasks(),
        ["Board sync stopped for the a-bad board on mac-a"]
    );
}
