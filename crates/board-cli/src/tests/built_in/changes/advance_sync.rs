//! `changes.advance` on a board whose last sync is before today: it runs
//! the sync first, against the stub gh of [`gh`], and warns only when the
//! sync fails.

use super::*;

const MERGE: &str = "0123456789abcdef0123456789abcdef01234567";

/// The URL of pull request `number` of octo/widgets.
fn pull(number: u32) -> String {
    format!("https://github.com/octo/widgets/pull/{number}")
}

/// The stub gh's answer for a pull request that merged.
fn merged() -> Value {
    json!({"state": "closed", "merged": true, "merge_commit_sha": MERGE})
}

/// The file Board's cache keeps the board's sync day in.
fn day_file(board: &Changes) -> PathBuf {
    let place = board.cache.path().join("board-changes").join("synced");
    let files: Vec<PathBuf> = (std::fs::read_dir(place).unwrap())
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

impl Changes {
    /// Records `day` as the day of the board's last sync. On a board with
    /// no change sync reads, a sync records today and reads no GitHub; the
    /// cache file then takes `day`.
    pub(super) fn synced_on(&self, day: &str) {
        self.call("sync", &json!({}));
        write_file(&day_file(self), day);
    }
}

/// The day `open` reports as the last sync.
fn last_day(board: &Changes) -> Value {
    board.call("open", &json!({}))["sync"]["synced"].clone()
}

/// The fixture board with the stub gh, last synced yesterday, holding
/// /changes/t in plan with a plan that passes the plan gate, and
/// /changes/merged in land, whose pull request 1 merged.
fn stale_board() -> Changes {
    let board = gh();
    board.synced_on(&days_ago(1));
    board.change_at(
        "changes/t.json",
        "plan",
        &json!({"plan": "/changes/t/plan.md", "route": "owner", "records": [board.approved()]}),
    );
    board.write("changes/t/plan.md", PLAN);
    board.call_stdin("plan", &plan_input("/changes/t", &["/repos/x/src/**"]));
    board.change_at(
        "changes/merged.json",
        "land",
        &json!({"pull_request": pull(1)}),
    );
    board.answers(1, &merged());
    board
}

#[test]
fn an_advance_on_a_board_last_synced_yesterday_syncs_first_and_lists_what_the_sync_ended() {
    let board = stale_board();
    let advanced = board.call("advance", &json!({"path": "/changes/t"}));
    assert_eq!(
        (&advanced["from"], &advanced["to"]),
        (&json!("plan"), &json!("build"))
    );
    assert_eq!(
        advanced["synced"],
        json!([{"path": "/changes/merged", "to": "done"}]),
        "{advanced}"
    );
    assert_eq!(advanced.get("warnings"), None, "{advanced}");
    let ended = board.read("changes/merged.json");
    // The sync writes a v1 change it ends as a v1, as advance does.
    assert_eq!(
        (&ended["phase"], &ended["$type"]),
        (&json!("done"), &json!("changes/change/v1"))
    );
    assert_eq!(board.gh_calls(), ["api repos/octo/widgets/pulls/1"]);
    assert_eq!(last_day(&board), today());
}

#[test]
fn an_advance_on_a_board_synced_today_runs_no_gh() {
    let board = stale_board();
    write_file(&day_file(&board), &today());
    let advanced = board.call("advance", &json!({"path": "/changes/t"}));
    assert_eq!(advanced["to"], "build");
    assert_eq!(advanced.get("synced"), None, "{advanced}");
    assert!(!board.bin.workdir().join("gh-calls.txt").exists());
    assert_eq!(board.read("changes/merged.json")["phase"], "land");
}

#[test]
fn an_advance_whose_sync_meets_a_gh_failure_still_advances_and_warns() {
    let board = stale_board();
    board.bin.write("fail", Item::Fresh(""));
    let advanced = board.call("advance", &json!({"path": "/changes/t"}));
    assert_eq!(advanced["to"], "build");
    assert_eq!(advanced["synced"], json!([]), "{advanced}");
    let warning = &advanced["warnings"][0];
    assert_eq!(warning["code"], "changes::sync::gh_failed", "{advanced}");
    let detail = warning["detail"].as_str().unwrap();
    assert!(detail.contains("HTTP 502"), "{detail}");
    assert_eq!(board.read("changes/merged.json")["phase"], "land");
    assert_eq!(last_day(&board), days_ago(1));
}

#[test]
fn an_advance_whose_own_change_the_sync_ends_is_already_done() {
    let board = stale_board();
    let advanced = board.call("advance", &json!({"path": "/changes/merged"}));
    assert_eq!(advanced["outcome"], "already_done", "{advanced}");
    assert_eq!(
        advanced["merge_commit_url"],
        format!("https://github.com/octo/widgets/commit/{MERGE}")
    );
    assert_eq!(
        advanced["synced"],
        json!([{"path": "/changes/merged", "to": "done"}])
    );
    // The sync read GitHub once; advance read no pull request after it.
    assert_eq!(board.gh_calls(), ["api repos/octo/widgets/pulls/1"]);
}

#[test]
fn an_advance_whose_own_change_the_sync_drops_is_refused_as_final_and_names_the_sync() {
    let board = stale_board();
    board.answers(
        1,
        &json!({"state": "closed", "merged": false, "closed_at": "2026-11-03T09:00:00Z"}),
    );
    let refused = board.refusal("advance", &json!({"path": "/changes/merged"}));
    assert_eq!(refused["code"], "changes::phase::final", "{refused}");
    assert_eq!(
        refused["fields"]["synced"],
        json!([{"path": "/changes/merged", "to": "dropped"}]),
        "{refused}"
    );
    assert_eq!(board.read("changes/merged.json")["phase"], "dropped");
}
