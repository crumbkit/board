//! `use:` lines and shared steps records, `journeys.tree` and
//! `journeys.affected`.

use super::*;

/// The shared sign-in steps and a quiet console step, with their params.
fn shared(journeys: &Journeys) {
    journeys.steps(
        "sign-in",
        &json!({"agent": {"description": "The agent name."}}),
        "### 1. Open the app\n\nOpen `{url:web}`.\n\n- see: textbox \"Agent name\"\n\n### 2. Sign in as {agent}\n\nFill it with `{agent}`.\n\n- see: button \"Sign out\"\n",
    );
    journeys.steps(
        "quiet",
        &json!({"word": {"description": "A word.", "default": "hush"}}),
        &console("1. Say", "$ echo {word}\n? 0\n{word}", ""),
    );
}

fn check(journeys: &Journeys, path: &str) -> Value {
    journeys.board.call("journeys.check", &["--path", path])
}

#[test]
fn use_puts_a_steps_record_in_place_with_its_parameters_filled() {
    let journeys = Journeys::new();
    shared(&journeys);
    let path = journeys.journey("j", "writes", "use: /journeys/app/steps/sign-in.md agent=agent-{run}\n\n### 3. Take the next ticket\n\nPress it.\n");
    let checked = check(&journeys, &path);
    let steps: Vec<(&str, &str, Value)> = (checked["steps"].as_array().unwrap().iter())
        .map(|s| {
            (
                s["id"].as_str().unwrap(),
                s["title"].as_str().unwrap(),
                s["from"].clone(),
            )
        })
        .collect();
    assert_eq!(
        steps,
        [
            (
                "open-the-app",
                "Open the app",
                json!("/journeys/app/steps/sign-in.md")
            ),
            (
                "sign-in-as-agent-run",
                "Sign in as agent-{run}",
                json!("/journeys/app/steps/sign-in.md")
            ),
            ("take-the-next-ticket", "Take the next ticket", Value::Null),
        ]
    );
    assert_eq!(checked["problems"], json!([]));
}

#[test]
fn a_bulleted_use_line_ends_the_step_before_it_and_a_default_fills_a_left_out_value() {
    let journeys = Journeys::new();
    shared(&journeys);
    let path = journeys.journey(
        "j",
        "reads",
        "### 1. First\n\n- expect: x\n- use: /journeys/app/steps/quiet.md\n\n### 2. Last\n",
    );
    let checked = check(&journeys, &path);
    let ids: Vec<&str> = checked["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["first", "say", "last"]);
    assert_eq!(checked["steps"][0]["lines"], json!(["expect"]));
    let only = journeys.journey("k", "reads", "use: /journeys/app/steps/quiet.md\n");
    let out = journeys.out("k");
    let summary = journeys.run(&only, &out, &[]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(summary["steps"][0]["from"], "/journeys/app/steps/quiet.md");
    assert_eq!(
        steps_file(&out)["steps"][0]["commands"][0]["command"],
        "echo hush"
    );
}

#[test]
fn check_names_a_missing_parameter_an_unknown_one_a_missing_record_and_a_nested_use() {
    let journeys = Journeys::new();
    shared(&journeys);
    journeys.steps("nested", &json!({}), "use: /journeys/app/steps/quiet.md\n");
    let path = journeys.journey("j", "reads", "use: /journeys/app/steps/sign-in.md colour=red\nuse: /journeys/app/steps/nope.md\nuse: /journeys/app/steps/nested.md\n");
    let problems: Vec<String> = (check(&journeys, &path)["problems"]
        .as_array()
        .unwrap()
        .iter())
    .map(|p| p.as_str().unwrap().to_owned())
    .collect();
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(
        problems
            .iter()
            .any(|p| p.contains("colour is not a parameter")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("needs agent=<value>")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("no steps record is at /journeys/app/steps/nope.md")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("cannot use another")),
        "{problems:?}"
    );
}

#[test]
fn a_repeated_step_id_gets_a_number() {
    let journeys = Journeys::new();
    shared(&journeys);
    let path = journeys.journey(
        "j",
        "reads",
        "use: /journeys/app/steps/quiet.md\nuse: /journeys/app/steps/quiet.md word=hi\n",
    );
    let ids: Vec<String> = (check(&journeys, &path)["steps"].as_array().unwrap().iter())
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["say", "say-2"]);
}

/// Five journeys: three sign in with the shared record, two of those then
/// take the next ticket, one types a bad name, and one starts elsewhere.
fn five(journeys: &Journeys) {
    shared(journeys);
    let sign_in = "use: /journeys/app/steps/sign-in.md agent=a\n\n";
    for (name, entry, steps) in [
        (
            "take-a-ticket",
            "/",
            format!("{sign_in}### 3. Take the next ticket\n\n### 4. Open it\n"),
        ),
        (
            "reply",
            "/",
            format!("{sign_in}### 3. Take the next ticket\n\n### 4. Reply\n"),
        ),
        ("sign-out", "/", format!("{sign_in}### 3. Sign out\n")),
        (
            "bad-name",
            "/",
            "### 1. Open the app\n\n### 2. Type a bad name\n".to_owned(),
        ),
        ("list", "app list", "### 1. List\n".to_owned()),
    ] {
        let text = journey_text("reads", entry, &steps, "", "")
            .replace("covers: {}", "covers: {\"commands\": [\"app show\"]}");
        journeys
            .board
            .write(&format!("journeys/app/{name}.md"), &text);
    }
}

/// `(kind, name)` of each child of `node`.
fn kids(node: &Value) -> Vec<(String, String)> {
    (node["children"].as_array().unwrap().iter())
        .map(|c| {
            (
                c["kind"].as_str().unwrap().to_owned(),
                c["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn tree_groups_by_entry_then_steps_records_then_shared_headings() {
    let journeys = Journeys::new();
    five(&journeys);
    let tree = journeys.board.call("journeys.tree", &["--app", "app"]);
    assert_eq!(
        (
            tree["app"].clone(),
            tree["folder"].clone(),
            tree["journeys"].clone()
        ),
        (json!("app"), json!("/journeys/app"), json!(5))
    );
    assert_eq!(tree["gaps"], Value::Null);
    assert_eq!(tree["problems"], json!([]));
    let entries: Vec<&str> = tree["tree"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(entries, ["/", "app list"]);
    let root = &tree["tree"][0];
    assert_eq!(root["journeys"], 4);
    assert_eq!(
        kids(root),
        pairs(&[("steps", "sign-in"), ("journey", "bad-name")])
    );
    let sign_in = &root["children"][0];
    assert_eq!(
        (
            sign_in["path"].clone(),
            sign_in["title"].clone(),
            sign_in["journeys"].clone()
        ),
        (
            json!("/journeys/app/steps/sign-in.md"),
            json!("Shared steps"),
            json!(3)
        )
    );
    assert_eq!(
        kids(sign_in),
        pairs(&[("step", "take-the-next-ticket"), ("journey", "sign-out")])
    );
    let shared = &sign_in["children"][0];
    assert_eq!(shared["title"], "Take the next ticket");
    assert_eq!(
        kids(shared),
        pairs(&[("journey", "reply"), ("journey", "take-a-ticket")])
    );
    let leaf = &shared["children"][1];
    assert_eq!(leaf["path"], "/journeys/app/take-a-ticket.md");
    assert_eq!(
        leaf["journey"],
        json!({"surface": "cli", "changes": "reads", "last": null})
    );
}

#[test]
fn a_steps_record_used_by_one_journey_is_still_a_branch() {
    let journeys = Journeys::new();
    shared(&journeys);
    journeys.board.write(
        "journeys/app/one.md",
        &journey_text(
            "reads",
            "/",
            "use: /journeys/app/steps/sign-in.md agent=a\n",
            "",
            "",
        ),
    );
    let tree = journeys.board.call("journeys.tree", &["--app", "app"]);
    let root = &tree["tree"][0];
    assert_eq!(kids(root), pairs(&[("steps", "sign-in")]));
    assert_eq!(kids(&root["children"][0]), pairs(&[("journey", "one")]));
}

#[test]
fn tree_lists_entry_points_no_journey_covers_without_groups_or_the_root() {
    let journeys = Journeys::new();
    five(&journeys);
    let tree = journeys.board.call(
        "journeys.tree",
        &[
            "--app",
            "app",
            "--entries",
            "app",
            "--entries",
            "app list",
            "--entries",
            "app show",
            "--entries",
            "app proxy",
            "--entries",
            "app proxy status",
            "--entries",
            "app drop",
        ],
    );
    assert_eq!(tree["gaps"], json!(["app proxy status", "app drop"]));
}

#[test]
fn tree_gives_each_journey_its_newest_result_and_answers_the_same_cold_and_warm() {
    let journeys = Journeys::new();
    five(&journeys);
    for (run, finished, outcome) in [
        ("a", "2026-12-20T10:00:00Z", "pass"),
        ("b", "2026-12-21T10:00:00Z", "fail"),
    ] {
        let record = json!({"$type": "runs/run/v1", "suite": "/suites/journeys-app", "started": finished, "finished": finished, "scope": "targeted",
            "results": [{"case": "list", "outcome": outcome, "note": "n", "evidence": [format!("/suites/journeys-app/evidence/{run}/list/steps")]}]});
        journeys.board.write(
            &format!("suites/journeys-app/runs/{run}.json"),
            &record.to_string(),
        );
    }
    let warm = journeys.board.call("journeys.tree", &["--app", "app"]);
    let leaf = &warm["tree"][1]["children"][0];
    assert_eq!(
        leaf["journey"]["last"],
        json!({"run": "/suites/journeys-app/runs/b", "outcome": "fail", "finished": "2026-12-21T10:00:00Z", "note": "n", "evidence": "/suites/journeys-app/evidence/b/list/steps"})
    );
    assert_eq!(
        journeys
            .board
            .answer("journeys.tree", &["--app", "app"], true),
        warm
    );
}

#[test]
fn affected_lists_the_journeys_a_changed_path_touches_and_the_paths_none_covers() {
    let journeys = Journeys::new();
    shared(&journeys);
    let covers =
        "covers: {\"files\": [\"/repos/app/src/a.rs\"], \"paths\": [\"/repos/app/web/**\"]}";
    journeys.board.write(
        "journeys/app/files.md",
        &journey_text("reads", "app list", "### 1. A\n", "", "").replace("covers: {}", covers),
    );
    journeys.board.write(
        "journeys/app/uses.md",
        &journey_text("reads", "/", "use: /journeys/app/steps/quiet.md\n", "", ""),
    );
    let affected = journeys.board.call(
        "journeys.affected",
        &[
            "--paths",
            "/repos/app/src/a.rs",
            "--paths",
            "/repos/app/web/x/y.tsx",
            "--paths",
            "/journeys/app/steps/quiet.md",
            "--paths",
            "/repos/app/README.md",
        ],
    );
    assert_eq!(
        affected,
        json!({
            "journeys": [
                {"path": "/journeys/app/files.md", "reasons": ["covers.files names /repos/app/src/a.rs", "covers.paths /repos/app/web/** holds /repos/app/web/x/y.tsx"]},
                {"path": "/journeys/app/uses.md", "reasons": ["it uses the steps record /journeys/app/steps/quiet.md"]},
            ],
            "uncovered": ["/repos/app/README.md"],
            "reapprove": null,
            "approval": null,
        })
    );
}

#[test]
fn tree_skips_a_run_result_with_no_outcome_or_case_and_keeps_the_others() {
    let journeys = Journeys::new();
    five(&journeys);
    let finished = "2026-12-21T10:00:00Z";
    let kept = json!({"$type": "runs/run/v1", "suite": "/suites/journeys-app", "started": finished, "finished": finished, "scope": "targeted",
        "results": [{"case": "list", "outcome": "fail"}]});
    let measured = json!({"$type": "runs/run/v1", "suite": "/suites/journeys-app", "started": "2026-12-22T10:00:00Z", "finished": "2026-12-22T10:00:00Z", "scope": "targeted",
        "results": [{"case": "list", "measures": {"ms": 3}}, {"outcome": "pass"}]});
    journeys
        .board
        .write("suites/journeys-app/runs/a.json", &kept.to_string());
    journeys
        .board
        .write("suites/journeys-app/runs/b.json", &measured.to_string());
    let tree = journeys.board.call("journeys.tree", &["--app", "app"]);
    let leaf = &tree["tree"][1]["children"][0];
    assert_eq!(leaf["journey"]["last"]["outcome"], "fail", "{tree}");
    assert_eq!(
        leaf["journey"]["last"]["run"],
        "/suites/journeys-app/runs/a"
    );
}

#[test]
fn a_steps_record_reached_after_a_lone_heading_merges_with_its_sibling() {
    let journeys = Journeys::new();
    shared(&journeys);
    let sign_in = "use: /journeys/app/steps/sign-in.md agent=a\n";
    for (name, steps) in [
        ("first-open", format!("### 1. Open\n\n{sign_in}")),
        ("straight-in", sign_in.to_owned()),
    ] {
        journeys.board.write(
            &format!("journeys/app/{name}.md"),
            &journey_text("reads", "/", &steps, "", ""),
        );
    }
    let tree = journeys.board.call("journeys.tree", &["--app", "app"]);
    let root = &tree["tree"][0];
    assert_eq!(kids(root), pairs(&[("steps", "sign-in")]), "{tree}");
    let sign_in = &root["children"][0];
    assert_eq!(sign_in["journeys"], 2);
    assert_eq!(
        kids(sign_in),
        pairs(&[("journey", "first-open"), ("journey", "straight-in")])
    );
}
