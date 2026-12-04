//! Which flow a change follows: `start` chooses one and references a
//! stored version of it, the gates read that version, and `reflow` moves a
//! change to another flow or version.

use super::*;

const TEAM: &str = include_str!("../../../../../board-plugin-changes/src/flow/flows-md/team.json");
const DEVELOPMENT: [&str; 4] = ["plan", "build", "review", "land"];

/// A flow called `name` with `phases`, each with no checks.
fn flow(name: &str, phases: &[&str]) -> String {
    let listed: Vec<Value> = (phases.iter())
        .map(|phase| {
            json!({"name": phase, "agent": "lead", "instruction": format!("Do {phase}."), "checks": []})
        })
        .collect();
    json!({
        "$type": "changes/flow/v1",
        "name": name,
        "summary": "A flow for a test.",
        "stop": {"through": phases[0]},
        "phases": listed,
    })
    .to_string()
}

/// A link to `path`.
fn link(path: &str) -> String {
    json!({"$type": "board/mount/v1", "path": path}).to_string()
}

/// The fixture board with /repos/x mounted.
fn mounted() -> Changes {
    let board = Changes::new();
    board.mount_x(&[("README.md", "x\n")]);
    board
}

/// The input of `start` for a change titled `title` on /repos/x, with
/// `fields`.
fn starting(title: &str, fields: &Value) -> Value {
    let input = json!({"mount": "/repos/x", "task": TASK, "title": title});
    serde_json::from_str(&record(input, fields)).unwrap()
}

/// The flow record the change at `/changes/<name>` references.
fn followed(board: &Changes, name: &str) -> Value {
    let version = board.read(&format!("changes/{name}.json"))["flow"]
        .as_str()
        .unwrap()
        .to_owned();
    board.read(&format!("{}.json", version.trim_start_matches('/')))
}

/// The name and phases of the flow the change `start` wrote follows.
fn started(board: &Changes, title: &str, fields: &Value) -> (Value, Value) {
    let output = board.call("start", &starting(title, fields));
    (
        output["flow"]["name"].clone(),
        output["flow"]["phases"].clone(),
    )
}

#[test]
fn next_gives_a_planned_controlled_check_missing_with_the_refusal_when_for_paths_refuses() {
    let board = Changes::enabling(&["changes", "rules"]);
    board.mount_x(&[("src/a.rs", "a\n")]);
    let mut own: Value = serde_json::from_str(&flow("own", &["draft", "land"])).unwrap();
    own["phases"][0]["checks"] = json!([{
        "id": "declared",
        "kind": "planned-controlled",
        "controls": ["/controls/{repo}/lifecycle-paths"],
    }]);
    board.write("flows/own.json", &own.to_string());
    started(&board, "A", &json!({"flow": "own"}));
    let planned = |paths: &[&str]| {
        board.call_stdin(
            "plan",
            &json!({"path": "/changes/a", "text": PLAN, "uses": [], "paths": paths, "answers": answers()}),
        );
        let next = board.call("next", &json!({"path": "/changes/a"}));
        next["gate"][0].clone()
    };
    let declared = planned(&["/repos/x/../y"]);
    assert_eq!(declared["status"], "missing", "{declared}");
    assert!(
        declared["detail"]
            .as_str()
            .unwrap()
            .contains("rules::board::refused"),
        "{declared}"
    );
    assert_eq!(planned(&["/repos/x/src/a.rs"])["status"], "pass");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test removes a fixture repository outside the board"
)]
fn next_reads_a_when_absent_path_under_a_mount_and_refuses_once_the_mount_cannot_be_read() {
    let board = mounted();
    board.mount_repo(&[("a.txt", "a\n")], "repos/gone", "HEAD");
    let mut own: Value = serde_json::from_str(&flow("own", &["draft", "land"])).unwrap();
    own["phases"][0]["checks"] = json!([{
        "id": "guarded",
        "kind": "tasks",
        "when": {"absent": {"path": "/repos/gone/nothing", "type": "changes/lifecycle/v1"}},
    }]);
    board.write("flows/own.json", &own.to_string());
    started(&board, "A", &json!({"flow": "own"}));
    let found = board.call("next", &json!({"path": "/changes/a"}));
    assert_eq!(found["gate"][0]["check"], "guarded", "{found}");
    std::fs::remove_dir_all(board.repo_root("repos/gone")).unwrap();
    let refused = board.refusal("next", &json!({"path": "/changes/a"}));
    assert!(
        refused.to_string().contains("board::mount::repo_missing"),
        "{refused}"
    );
}

/// The placeholder comes from the attached draft, and only `when.absent`
/// in this phase reads the attached records.
#[test]
fn a_when_absent_path_naming_draft_finds_the_record_the_attached_draft_names() {
    let board = mounted();
    let mut own: Value = serde_json::from_str(&flow("own", &["draft", "land"])).unwrap();
    own["phases"][0]["checks"] = json!([{
        "id": "guarded",
        "kind": "field",
        "field": "head",
        "when": {"absent": {"path": "/changes/a/{draft}", "type": "changes/lifecycle/v1"}},
    }]);
    board.write("flows/own.json", &own.to_string());
    started(&board, "A", &json!({"flow": "own"}));
    board.write("changes/a/draft.json", &flow("d", &["only"]));
    board.call(
        "attach",
        &json!({"path": "/changes/a", "ref": "/changes/a/draft"}),
    );
    let guarded = |board: &Changes| {
        let found = board.call("next", &json!({"path": "/changes/a"}));
        found["gate"].as_array().unwrap().len()
    };
    assert_eq!(guarded(&board), 1);
    board.write("changes/a/d.md", "A table.\n");
    board.write(
        "changes/a/d.json",
        &typed(
            "changes/lifecycle/v1",
            &json!({"text": "/changes/a/d.md", "doc": "/repos/x/docs/states.md"}),
        ),
    );
    assert_eq!(guarded(&board), 0);
}

/// The plan text `start` wrote for the change at `/changes/<name>`.
fn skeleton(board: &Changes, name: &str) -> String {
    let plan = board.read(&format!("changes/{name}.json"))["plan"]
        .as_str()
        .unwrap()
        .trim_start_matches('/')
        .to_owned();
    board.text(&format!("{plan}.md"))
}

#[test]
fn start_writes_the_headings_of_the_chosen_flows_plan_sections_and_the_first_five_without_any() {
    let board = mounted();
    let mut mine: Value = serde_json::from_str(&flow("mine", &["draft", "land"])).unwrap();
    mine["phases"][0]["checks"] =
        json!([{"id": "plan-sections", "kind": "sections", "sections": ["Why", "How"]}]);
    board.write("flows/mine.json", &mine.to_string());
    started(&board, "Long", &json!({}));
    started(&board, "Short", &json!({"flow": "small"}));
    started(&board, "Own", &json!({"flow": "mine"}));
    assert_eq!(
        skeleton(&board, "long"),
        "# Long\n\n## Problem\n\n## Outcome\n\n## Out of scope\n\n## UX\n\n## Data\n\n## Failure \
         paths\n\n## Consumers\n\n## Lifecycle\n"
    );
    assert_eq!(
        skeleton(&board, "short"),
        "# Short\n\n## Problem\n\n## Outcome\n\n## Out of scope\n\n## UX\n\n## Data\n"
    );
    assert_eq!(skeleton(&board, "own"), "# Own\n\n## Why\n\n## How\n");
}

#[test]
fn start_follows_the_development_flow_unless_the_board_holds_its_own_flow_of_that_name() {
    let board = mounted();
    assert_eq!(
        started(&board, "A", &json!({})),
        (json!("development"), json!(DEVELOPMENT))
    );
    board.write(
        "flows/development.json",
        &flow("development", &["draft", "land"]),
    );
    let output = board.call("start", &starting("B", &json!({})));
    assert_eq!(
        (&output["flow"]["phases"], &output["phase"]),
        (&json!(["draft", "land"]), &json!("draft"))
    );
    assert_eq!(board.read("changes/b.json")["phase"], "draft");
    assert_eq!(followed(&board, "b")["phases"][0]["name"], "draft");
}

#[test]
fn the_repositorys_link_wins_over_the_default_link_and_start_flow_wins_over_both() {
    let board = mounted();
    board.write("flows/quick.json", &flow("quick", &["build", "land"]));
    board.write("flows/mine.json", &flow("mine", &["draft", "land"]));
    board.write("flows/default.json", &link("/flows/quick"));
    assert_eq!(started(&board, "A", &json!({})).0, "quick");
    assert_eq!(board.read("changes/a.json")["phase"], "build");
    board.write("flows/repos/x.json", &link("/flows/mine"));
    assert_eq!(started(&board, "B", &json!({})).0, "mine");
    assert_eq!(started(&board, "C", &json!({"flow": "small"})).0, "small");
}

#[test]
fn start_refuses_a_flow_neither_the_board_holds_nor_the_plugin_ships_and_admits_a_shipped_one() {
    let board = mounted();
    let refused = board.refusal("start", &starting("A", &json!({"flow": "nope"})));
    assert_eq!(
        (&refused["code"], &refused["fields"]["flow"]),
        (&json!("changes::flow::not_found"), &json!("nope"))
    );
    assert!(!board.exists("changes/a.json"));
    assert_eq!(started(&board, "A", &json!({"flow": "small"})).0, "small");
}

#[test]
fn a_default_link_to_a_flow_the_board_does_not_hold_is_refused_and_one_to_a_flow_it_holds_admitted()
{
    let board = mounted();
    board.write("flows/default.json", &link("/flows/quick"));
    let refused = board.refusal("start", &starting("A", &json!({})));
    assert_eq!(
        (&refused["code"], &refused["fields"]["path"]),
        (&json!("changes::flow::not_found"), &json!("/flows/default"))
    );
    board.write("flows/quick.json", &flow("quick", &["build", "land"]));
    assert_eq!(started(&board, "A", &json!({})).0, "quick");
}

/// The ids of the checks `next` lists for /changes/a.
fn gate(board: &Changes) -> Vec<String> {
    let output = board.call("next", &json!({"path": "/changes/a"}));
    (output["gate"].as_array().unwrap().iter())
        .map(|check| check["check"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_gate_reads_the_changes_version_so_editing_the_boards_flow_moves_only_a_reflowed_change() {
    let board = mounted();
    board.write("flows/mine.json", &flow("mine", &["draft", "land"]));
    started(&board, "A", &json!({"flow": "mine"}));
    let first = board.read("changes/a.json")["flow"].clone();
    let mut edited: Value = serde_json::from_str(&flow("mine", &["draft", "land"])).unwrap();
    edited["phases"][0]["checks"] = json!([{"id": "head", "kind": "field", "field": "head"}]);
    board.write("flows/mine.json", &edited.to_string());
    assert_eq!(gate(&board), Vec::<String>::new());
    started(&board, "B", &json!({"flow": "mine"}));
    let second = board.read("changes/b.json")["flow"].clone();
    assert_ne!(first, second);
    assert_eq!(
        followed(&board, "b")["phases"][0]["checks"][0]["id"],
        "head"
    );
    assert!(
        board.exists(&format!(
            "{}.json",
            first.as_str().unwrap().trim_start_matches('/')
        )),
        "the first version stays for the change that follows it"
    );
    let reflowed = board.call("reflow", &json!({"path": "/changes/a", "flow": "mine"}));
    assert_eq!(board.read("changes/a.json")["flow"], second);
    assert_eq!(
        reflowed,
        json!({"path": "/changes/a", "flow": {"name": "mine", "phases": ["draft", "land"]}, "phase": "draft"})
    );
    assert_eq!(gate(&board), ["head"]);
}

/// A change in plan that follows the stored version of the development flow
/// from before the plan gained Failure paths, Consumers and Lifecycle, and
/// whose plan has only the five sections that version asks for.
fn on_the_old_flow() -> Changes {
    let board = mounted();
    started(&board, "A", &json!({}));
    let old = include_str!(
        "../../../../../board-plugin-changes/src/flow/flows-md/development-2bad23722b29b5a8.json"
    );
    board.write("flows/development/2bad23722b29b5a8.json", old);
    let mut change = board.read("changes/a.json");
    change["flow"] = json!("/flows/development/2bad23722b29b5a8");
    board.write("changes/a.json", &change.to_string());
    let (five, _) = PLAN.split_once("## Failure paths").unwrap();
    board.call_stdin(
        "plan",
        &json!({"path": "/changes/a", "text": five, "uses": [], "paths": PATHS, "answers": answers()}),
    );
    board
}

/// The status of `id` in the gate of /changes/a.
fn status(board: &Changes, id: &str) -> Option<Value> {
    let output = board.call("next", &json!({"path": "/changes/a"}));
    (output["gate"].as_array().unwrap().iter())
        .find(|each| each["check"] == id)
        .map(|each| each["status"].clone())
}

#[test]
fn the_shipped_flows_new_sections_reach_a_change_in_flight_only_when_it_reflows() {
    let board = on_the_old_flow();
    assert_eq!(status(&board, "plan-sections"), Some(json!("pass")));
    assert_eq!(status(&board, "lifecycle-declared"), None);
    assert_eq!(status(&board, "lifecycle-record"), None);
    board.call(
        "reflow",
        &json!({"path": "/changes/a", "flow": "development"}),
    );
    assert_ne!(
        board.read("changes/a.json")["flow"],
        "/flows/development/2bad23722b29b5a8"
    );
    assert_eq!(status(&board, "plan-sections"), Some(json!("missing")));
    assert_eq!(status(&board, "lifecycle-declared"), Some(json!("pass")));
}

/// A change in land whose plan was written under the stored version of the
/// development flow that reads the plan's prose, so the plan gives no typed
/// answers, and that then reflows to the shipped flow.
#[test]
fn a_reflowed_plan_with_no_answers_leaves_its_checks_to_the_agent_and_not_the_owner() {
    let board = mounted();
    started(&board, "A", &json!({}));
    let old = include_str!(
        "../../../../../board-plugin-changes/src/flow/flows-md/development-60bd988ebac76d79.json"
    );
    board.write("flows/development/60bd988ebac76d79.json", old);
    let mut change = board.read("changes/a.json");
    change["flow"] = json!("/flows/development/60bd988ebac76d79");
    board.write("changes/a.json", &change.to_string());
    board.call_stdin(
        "plan",
        &json!({"path": "/changes/a", "text": PLAN, "uses": [], "paths": PATHS}),
    );
    let mut change = board.read("changes/a.json");
    change["phase"] = json!("land");
    board.write("changes/a.json", &change.to_string());
    assert_eq!(status(&board, "rechecks"), None);
    board.call(
        "reflow",
        &json!({"path": "/changes/a", "flow": "development"}),
    );
    let output = board.call("next", &json!({"path": "/changes/a"}));
    let rechecks = (output["gate"].as_array().unwrap().iter())
        .find(|each| each["check"] == "rechecks")
        .unwrap();
    assert_eq!(
        (&rechecks["status"], &rechecks["actor"]),
        (&json!("missing"), &json!("agent")),
        "{rechecks}"
    );
    assert_eq!(
        rechecks["detail"],
        "the plan gives no typed answer for data (none or stored), which this check reads"
    );
    let remedy = rechecks["remedy"].as_str().unwrap();
    assert!(remedy.contains("`answers` on stdin"), "{remedy}");
    assert_eq!(output["waiting_on"], Value::Null);
}

#[test]
fn reflow_refuses_a_flow_without_the_changes_phase_and_admits_one_with_it() {
    let board = mounted();
    started(&board, "A", &json!({}));
    let refused = board.refusal("reflow", &json!({"path": "/changes/a", "flow": "small"}));
    assert_eq!(
        (
            &refused["code"],
            &refused["fields"]["phase"],
            &refused["fields"]["phases"]
        ),
        (
            &json!("changes::reflow::no_phase"),
            &json!("plan"),
            &json!(["build", "review", "land"])
        )
    );
    assert_eq!(followed(&board, "a")["name"], "development");
    board.write("flows/small.json", &flow("small", &["plan", "land"]));
    let moved = board.call("reflow", &json!({"path": "/changes/a", "flow": "small"}));
    assert_eq!(moved["flow"]["name"], "small");
    assert_eq!(followed(&board, "a")["phases"][1]["name"], "land");
}

#[test]
fn reflow_refuses_a_flow_that_is_not_there_and_admits_a_shipped_one() {
    let board = mounted();
    started(&board, "A", &json!({}));
    let refused = board.refusal("reflow", &json!({"path": "/changes/a", "flow": "nope"}));
    assert_eq!(refused["code"], "changes::flow::not_found");
    let moved = board.call(
        "reflow",
        &json!({"path": "/changes/a", "flow": "development"}),
    );
    assert_eq!(moved["phase"], "plan");
}

#[test]
fn reflow_and_attach_suite_refuse_a_v1_change_until_it_is_migrated() {
    let board = mounted();
    board.change_at("changes/a.json", "plan", &json!({}));
    let refused = board.refusal(
        "reflow",
        &json!({"path": "/changes/a", "flow": "development"}),
    );
    assert_eq!(refused["code"], "changes::change::not_migrated");
    board.write("suites/checks.json", &typed("runs/suite/v1", &json!({})));
    let suite = json!({"path": "/changes/a", "suite": "/suites/checks"});
    assert_eq!(
        board.refusal("attach", &suite)["code"],
        "changes::change::not_migrated"
    );
    board.call("migrate", &json!({"apply": true}));
    board.call(
        "reflow",
        &json!({"path": "/changes/a", "flow": "development"}),
    );
    board.call("attach", &suite);
    assert_eq!(board.read("changes/a.json")["suite"], "/suites/checks");
}

#[test]
fn attach_suite_refuses_a_record_that_is_no_suite_and_sets_one_that_is() {
    let board = mounted();
    started(&board, "A", &json!({}));
    board.write(
        "notes/a.json",
        &typed("plans/decision/v1", &json!({"refs": []})),
    );
    let wrong = json!({"path": "/changes/a", "suite": "/notes/a"});
    assert_eq!(
        board.refusal("attach", &wrong)["code"],
        "changes::ref::wrong_type"
    );
    board.write("suites/checks.json", &typed("runs/suite/v1", &json!({})));
    board.call(
        "attach",
        &json!({"path": "/changes/a", "suite": "/suites/checks"}),
    );
    assert_eq!(board.read("changes/a.json")["suite"], "/suites/checks");
}

#[test]
fn a_change_whose_flow_version_is_gone_is_dangling_and_unreadable_and_reflow_restores_it() {
    let board = mounted();
    started(&board, "A", &json!({}));
    let version = board.read("changes/a.json")["flow"]
        .as_str()
        .unwrap()
        .to_owned();
    // The twin: with its version there, the change checks and reads.
    assert_eq!(board.code("/changes/a"), None);
    assert_eq!(
        board.call("next", &json!({"path": "/changes/a"}))["phase"],
        "plan"
    );
    board.delete(&format!("{}.json", version.trim_start_matches('/')));
    assert_eq!(
        board.code("/changes/a").as_deref(),
        Some("board::ref::dangling")
    );
    let refused = board.refusal("next", &json!({"path": "/changes/a"}));
    assert_eq!(
        (&refused["code"], &refused["fields"]["path"]),
        (&json!("changes::flow::unreadable"), &json!(version))
    );
    board.call(
        "reflow",
        &json!({"path": "/changes/a", "flow": "development"}),
    );
    assert_eq!(
        board.call("next", &json!({"path": "/changes/a"}))["phase"],
        "plan"
    );
}

#[test]
fn the_team_flow_leaves_plan_once_the_change_attaches_a_jira_issue_and_not_before() {
    let board = mounted();
    board.write("flows/team.json", TEAM);
    let output = board.call("start", &starting("A", &json!({"flow": "team"})));
    let text = output["plan"].as_str().unwrap().trim_start_matches('/');
    board.write(text, "# A\n\n## Problem\n\nX.\n\n## Outcome\n\nY.\n");
    let path = json!({"path": "/changes/a"});
    let refused = board.refusal("advance", &path);
    assert_eq!(
        (&refused["code"], &refused["fields"]["missing"]),
        (&json!("changes::gate::unmet"), &json!(["jira-ticket"]))
    );
    board.write(
        "gh/o/r/issues/2.json",
        &typed(
            "github/issue/v2",
            &json!({"repository": "/repositories/o/r", "number": 2}),
        ),
    );
    board.call(
        "attach",
        &json!({"path": "/changes/a", "ticket": "/gh/o/r/issues/2"}),
    );
    assert_eq!(
        board.refusal("advance", &path)["fields"]["missing"],
        json!(["jira-ticket"])
    );
    board.write(
        "jira/T-1.json",
        &typed("jira/issue/v1", &json!({"key": "T-1"})),
    );
    board.call(
        "attach",
        &json!({"path": "/changes/a", "ticket": "/jira/T-1"}),
    );
    assert_eq!(board.call("advance", &path)["to"], "build");
}

#[test]
fn start_stores_the_suite_and_surfaces_the_open_records_on_the_mount_and_its_obligations() {
    let board = mounted();
    board.write("suites/checks.json", &typed("runs/suite/v1", &json!({})));
    board.write("tasks/open.md", &task("open"));
    board.write("tasks/done.md", &task("done"));
    board.write(
        "projects/x/decisions/d.json",
        &typed("plans/decision/v1", &json!({"refs": []})),
    );
    board.write(
        ".board/types/evals/eval/v1.schema.json",
        r#"{"type": "object"}"#,
    );
    board.write(
        "evals/e.json",
        &typed("evals/eval/v1", &json!({"mounts": ["/repos/x"]})),
    );
    board.write(
        "evals/other.json",
        &typed("evals/eval/v1", &json!({"mounts": ["/repos/y"]})),
    );
    let owed = json!({
        "$type": "controls/control/v1",
        "kind": "obligation",
        "requirement": "Sweep the docs.",
        "purpose": "p",
        "paths": ["repos/x/**"],
    });
    board.write("controls/x/docs.json", &owed.to_string());
    let standing = json!({
        "$type": "controls/control/v1",
        "requirement": "Keep the README short.",
        "purpose": "p",
        "paths": ["repos/x/**"],
    });
    board.write("controls/x/readme.json", &standing.to_string());
    let output = board.call("start", &starting("A", &json!({"suite": "/suites/checks"})));
    assert_eq!(output["suite"], "/suites/checks");
    let surfaced = &output["surfaced"];
    assert_eq!(
        (
            &surfaced["tasks"]["paths"],
            &surfaced["decisions"]["paths"],
            &surfaced["evals"]["paths"]
        ),
        (
            &json!(["/tasks/open.md"]),
            &json!(["/projects/x/decisions/d"]),
            &json!(["/evals/e"])
        )
    );
    // Each obligation carries the close line controls gives it, and a
    // standing control on the mount is no obligation, so start lists none.
    let given = board.json_with(
        &["call", "rules.for-paths"],
        &json!({"paths": ["/repos/x/**"]}).to_string(),
    );
    let controls = &given["data"]["output"]["rules"];
    let close = |control: &str| {
        (controls.as_array().unwrap().iter())
            .find(|each| each["rule"] == control)
            .map(|each| each.get("close").cloned())
            .unwrap()
    };
    assert_eq!(close("/controls/x/readme"), None);
    let closing = close("/controls/x/docs").unwrap();
    assert!(
        closing
            .as_str()
            .unwrap()
            .contains("board rm /controls/x/docs")
    );
    assert_eq!(
        output["obligations"],
        json!([{"rule": "/controls/x/docs", "summary": "Sweep the docs.", "close": closing}])
    );
    assert_eq!(output["obligations_left_out"], 0);
    let change = board.read("changes/a.json");
    assert_eq!(
        (&change["suite"], &change["surfaced"]),
        (
            &json!("/suites/checks"),
            &json!(["/tasks/open.md", "/projects/x/decisions/d", "/evals/e"])
        )
    );
    let none = board.call("start", &starting("B", &json!({})));
    assert_eq!(none["suite"], Value::Null);
}

#[test]
fn start_refuses_a_suite_that_is_not_there_and_admits_one_that_is() {
    let board = mounted();
    let refused = board.refusal("start", &starting("A", &json!({"suite": "/suites/checks"})));
    assert_eq!(refused["code"], "changes::ref::dangling");
    board.write("suites/checks.json", &typed("runs/suite/v1", &json!({})));
    assert_eq!(
        board.call("start", &starting("A", &json!({"suite": "/suites/checks"})))["suite"],
        "/suites/checks"
    );
}

#[test]
fn next_names_the_owner_and_what_to_ask_when_only_the_owner_can_pass_the_checks_left() {
    let board = mounted();
    started(&board, "A", &json!({"handle": "@ana"}));
    board.call("attach", &json!({"path": "/changes/a", "route": "owner"}));
    let text = board.read("changes/a.json")["plan"]
        .as_str()
        .unwrap()
        .to_owned();
    board.write(&format!("{}.md", text.trim_start_matches('/')), PLAN);
    let held = format!("{}.json", text.trim_start_matches('/'));
    let mut record = board.read(&held);
    // A plan that stores data needs the owner's approval.
    record["answers"] = json!({"ux": "none", "data": "stored", "lifecycle": "none"});
    board.write(&held, &record.to_string());
    let output = board.call("next", &json!({"path": "/changes/a"}));
    assert_eq!(output["waiting_on"], json!(["owner"]));
    let ask = output["ask"].as_str().unwrap();
    assert!(ask.contains("- owner-approval: "), "{ask}");
    assert!(output["instruction"].as_str().unwrap().contains("`ask`"));
    board.write(&format!("{}.md", text.trim_start_matches('/')), "# A\n");
    let output = board.call("next", &json!({"path": "/changes/a"}));
    assert_eq!(
        (&output["waiting_on"], &output["ask"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn plan_takes_a_plan_with_no_uses_as_one_that_uses_nothing() {
    let board = mounted();
    started(&board, "A", &json!({}));
    let written = board.call_stdin(
        "plan",
        &json!({"path": "/changes/a", "text": PLAN, "paths": PATHS, "answers": answers()}),
    );
    let plan = written["path"]
        .as_str()
        .unwrap()
        .trim_start_matches('/')
        .to_owned();
    assert_eq!(board.read(&format!("{plan}.json"))["uses"], json!([]));
}

#[test]
fn start_and_reflow_refuse_a_board_flow_with_a_phase_named_twice_or_done_and_admit_its_twin() {
    let board = mounted();
    for (phases, code) in [
        (&["build", "build"][..], "changes::flow::duplicate_phase"),
        (&["build", "done"][..], "changes::flow::reserved_phase"),
    ] {
        board.write("flows/mine.json", &flow("mine", phases));
        let refused = board.refusal("start", &starting("A", &json!({"flow": "mine"})));
        assert_eq!(
            (&refused["code"], &refused["fields"]["codes"]),
            (&json!("changes::flow::invalid"), &json!([code]))
        );
    }
    board.write("flows/mine.json", &flow("mine", &["build", "land"]));
    started(&board, "A", &json!({"flow": "mine"}));
    board.write("flows/other.json", &flow("other", &["build", "build"]));
    let refused = board.refusal("reflow", &json!({"path": "/changes/a", "flow": "other"}));
    assert_eq!(
        refused["fields"]["codes"],
        json!(["changes::flow::duplicate_phase"])
    );
    board.write("flows/other.json", &flow("other", &["build", "review"]));
    let moved = board.call("reflow", &json!({"path": "/changes/a", "flow": "other"}));
    assert_eq!(moved["flow"]["name"], "other");
}

#[test]
fn start_lists_ten_obligations_on_the_mount_and_counts_the_rest() {
    let board = mounted();
    let owe = |count: usize| {
        for at in 0..count {
            let owed = json!({
                "$type": "controls/control/v1",
                "kind": "obligation",
                "requirement": "Sweep the docs.",
                "purpose": "p",
                "paths": ["repos/x/**"],
            });
            board.write(&format!("controls/x/o{at:02}.json"), &owed.to_string());
        }
    };
    owe(10);
    let ten = board.call("start", &starting("A", &json!({})));
    assert_eq!(
        (
            ten["obligations"].as_array().unwrap().len(),
            &ten["obligations_left_out"]
        ),
        (10, &json!(0))
    );
    owe(12);
    let twelve = board.call("start", &starting("B", &json!({})));
    assert_eq!(
        (
            twelve["obligations"].as_array().unwrap().len(),
            &twelve["obligations_left_out"]
        ),
        (10, &json!(2))
    );
}

#[test]
fn next_on_a_small_change_in_build_says_to_resend_the_plan_start_wrote() {
    let board = mounted();
    assert_eq!(started(&board, "A", &json!({"flow": "small"})).0, "small");
    let said = board.call("next", &json!({"path": "/changes/a"}))["instruction"].clone();
    // The small flow's checks read no typed answer, so the hint names four
    // fields and its example gives no answers.
    let usage = revised_plan_usage("/changes/a", "/repos/x")
        .replace("five", "four")
        .replace(
            r#","answers":{"ux":"none","data":"none","lifecycle":"none"}"#,
            "",
        );
    assert!(said.as_str().unwrap().contains(&usage), "{said}");
}

#[test]
fn next_passes_considered_for_a_surfaced_record_since_deleted_and_misses_one_that_still_exists() {
    let board = mounted();
    board.call("start", &starting("A", &json!({})));
    board.write("notes/there.md", "# There\n");
    let mut change = board.read("changes/a.json");
    change["surfaced"] = json!(["/notes/there.md"]);
    board.write("changes/a.json", &change.to_string());
    let status = || {
        let output = board.call("next", &json!({"path": "/changes/a"}));
        (output["gate"].as_array().unwrap().iter())
            .find(|check| check["check"] == "considered")
            .unwrap()["status"]
            .clone()
    };
    assert_eq!(status(), "missing");
    board.delete("notes/there.md");
    assert_eq!(status(), "pass");
}

/// The gate of /changes/a after a plan with `gates`, written through
/// `changes.plan`, whose text holds a Gate changes section.
fn gated(gates: &str) -> Vec<(String, Value, Value)> {
    let board = mounted();
    started(&board, "A", &json!({}));
    board.call("attach", &json!({"path": "/changes/a", "route": "owner"}));
    let mut answers = answers();
    answers["gates"] = json!(gates);
    let text = format!("{PLAN}\n## Gate changes\n\nThe build gate warns where it refused.\n");
    board.call_stdin(
        "plan",
        &json!({"path": "/changes/a", "text": text, "uses": [], "paths": PATHS, "answers": answers}),
    );
    let output = board.call("next", &json!({"path": "/changes/a"}));
    (output["gate"].as_array().unwrap().iter())
        .map(|each| {
            let id = each["check"].as_str().unwrap().to_owned();
            (id, each["status"].clone(), each["actor"].clone())
        })
        .collect()
}

#[test]
fn a_plan_that_loosens_a_gate_waits_on_the_owner_and_one_that_tightens_does_not() {
    let loosens = gated("loosens");
    let decision = loosens.iter().find(|(id, ..)| id == "loosening-decision");
    assert_eq!(
        decision.map(|(_, status, actor)| (status, actor)),
        Some((&json!("missing"), &json!("owner"))),
        "{loosens:?}"
    );
    let said = loosens.iter().find(|(id, ..)| id == "gate-sections");
    assert_eq!(said.map(|(_, status, _)| status), Some(&json!("pass")));
    let tightens = gated("tightens");
    assert!(
        !tightens.iter().any(|(id, ..)| id == "loosening-decision"),
        "{tightens:?}"
    );
    assert!(tightens.iter().any(|(id, ..)| id == "gate-sections"));
}

/// A board holding /rules/x/gate-paths, which lists src/gates.rs, with
/// /changes/a started on `flow` and moved to build, its head a commit
/// that edits `file`.
fn small_over(flow: &str, file: &str) -> Changes {
    let board = Changes::enabling(&["changes", "rules"]);
    let (_, head) = board.edited(&[(file, "a\n")]);
    board.write(
        "rules/x/gate-paths.json",
        &typed(
            "rules/rule/v1",
            &json!({
                "requirement": "This code decides a gate.",
                "purpose": "p",
                "paths": ["repos/x/src/gates.rs"],
            }),
        ),
    );
    board.call(
        "start",
        &json!({"mount": "/repos/x", "task": TASK, "title": "A", "name": "a", "flow": flow}),
    );
    let mut change = board.read("changes/a.json");
    change["phase"] = json!("build");
    change["head"] = json!(head);
    board.write("changes/a.json", &change.to_string());
    board
}

/// The check `id` in the gate of /changes/a.
fn gated_check(board: &Changes, id: &str) -> Option<Value> {
    let output = board.call("next", &json!({"path": "/changes/a"}));
    (output["gate"].as_array().unwrap().iter())
        .find(|each| each["check"] == id)
        .cloned()
}

#[test]
fn a_small_change_in_build_over_gate_code_misses_not_small_and_one_elsewhere_passes() {
    let touched = small_over("small", "src/gates.rs");
    let check = gated_check(&touched, "not-small").unwrap();
    assert_eq!(check["status"], "missing", "{check}");
    assert_eq!(
        check["detail"],
        "the change's diff edits files that /rules/x/ui-paths or /rules/x/data-paths or \
         /rules/x/gate-paths list: /repos/x/src/gates.rs"
    );
    let remedy = check["remedy"].as_str().unwrap();
    assert!(remedy.contains("UI, data or gate path"), "{remedy}");
    assert!(
        remedy.contains("board changes reflow --path /changes/a --flow development"),
        "{remedy}"
    );
    let elsewhere = small_over("small", "src/a.rs");
    let check = gated_check(&elsewhere, "not-small").unwrap();
    assert_eq!(check["status"], "pass", "{check}");
}

/// A change that follows the small flow's version from before `not-small`
/// read the gate-paths rule passes it on a gate-code diff until it
/// reflows, and on the development flow it faces the gate checks.
#[test]
fn a_small_change_on_the_stored_version_passes_gate_code_until_it_reflows_to_development() {
    const OLD: &str = "/flows/small/0b39c5bf5b539665";
    let board = small_over("small", "src/gates.rs");
    let old = include_str!(
        "../../../../../board-plugin-changes/src/flow/flows-md/small-0b39c5bf5b539665.json"
    );
    board.write("flows/small/0b39c5bf5b539665.json", old);
    let mut change = board.read("changes/a.json");
    change["flow"] = json!(OLD);
    board.write("changes/a.json", &change.to_string());
    let check = gated_check(&board, "not-small").unwrap();
    assert_eq!(check["status"], "pass", "{check}");
    board.call(
        "reflow",
        &json!({"path": "/changes/a", "flow": "development"}),
    );
    assert_ne!(board.read("changes/a.json")["flow"], OLD);
    let next = board.call("next", &json!({"path": "/changes/a", "through": "land"}));
    let ahead: Vec<&str> = (next["ahead"].as_array().unwrap().iter())
        .flat_map(|phase| phase["checks"].as_array().unwrap().iter())
        .map(|each| each["check"].as_str().unwrap())
        .collect();
    assert!(ahead.contains(&"gate-paths"), "{next}");
    assert!(ahead.contains(&"gate-paths-at-land"), "{next}");
}

/// `board` with /changes/a naming /suites/checks and attaching a passing
/// run of it on the change's head, so `suite-run` passes.
fn with_passing_run(board: Changes) -> Changes {
    let head = board.read("changes/a.json")["head"].clone();
    board.write("suites/checks.json", &typed("runs/suite/v1", &json!({})));
    let run = json!({
        "suite": "/suites/checks",
        "scope": "full",
        "dirty": false,
        "versions": {"x": head},
        "results": [],
    });
    board.write("suites/checks/runs/1.json", &typed("runs/run/v1", &run));
    board.call(
        "attach",
        &json!({"path": "/changes/a", "suite": "/suites/checks"}),
    );
    board.call(
        "attach",
        &json!({"path": "/changes/a", "ref": "/suites/checks/runs/1"}),
    );
    board
}

/// `changes advance` refuses to move a small change out of build when its
/// diff edits gate code, naming `not-small`, and moves the same change
/// whose diff edits another file to review.
#[test]
fn advance_refuses_a_small_change_over_gate_code_out_of_build_and_admits_one_elsewhere() {
    let path = json!({"path": "/changes/a"});
    let touched = with_passing_run(small_over("small", "src/gates.rs"));
    let refused = touched.refusal("advance", &path);
    assert_eq!(
        (&refused["code"], &refused["fields"]["missing"]),
        (&json!("changes::gate::unmet"), &json!(["not-small"])),
        "{refused}"
    );
    let elsewhere = with_passing_run(small_over("small", "src/a.rs"));
    assert_eq!(elsewhere.call("advance", &path)["to"], "review");
}
