//! A query a plugin runs through the host may take 5 seconds, and one an
//! agent types with `board query` keeps 1 second of processor time. Each refusal names the
//! limit that applied, and its hint fits who wrote the statement. An inner
//! query that finishes after more than 1 second shows in the trace under
//! its own name. A plugin's `board.records` under a folder reads only that
//! folder's rows, so autosync's lookup of the open tasks stays far inside
//! the 5 seconds.

use std::time::Duration;

use super::*;
use crate::query::{INNER_QUERY_TIME, INNER_TIMEOUT_HINT, TYPED_QUERY_TIME, slow};
use crate::starlark::records_sql;
use crate::{Offered, Shipped, run_shipped};

/// A statement that never finishes, so it runs to whichever limit applies.
const ENDLESS: &str = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c) \
                       SELECT count(*) FROM c";

#[test]
fn a_plugin_query_through_the_host_stops_at_5s_with_a_hint_to_run_again_and_board_query_stops_at_1s_with_a_hint_to_narrow()
 {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let typed = open(&scenario)
        .query(ENDLESS, 1, None, None)
        .unwrap_err()
        .refusal();
    assert_eq!(typed.code.as_str(), Code::QueryTimeout.as_str());
    assert_eq!(
        typed.message,
        "the query used more than 1s of CPU time, its CPU limit"
    );
    let narrow = typed.hint.as_deref().unwrap();
    assert!(narrow.contains("WHERE"), "{narrow}");
    assert!(!narrow.contains("second"), "{narrow}");

    let mut board = open(&scenario);
    board.build_in(built(vec![querying(ENDLESS)]));
    let refusal = call_base(&board, &Plugins::default())
        .unwrap_err()
        .refusal();
    assert_eq!(refusal.fields["code"], json!(Code::QueryTimeout.as_str()));
    assert!(
        refusal
            .message
            .ends_with("the query ran longer than 5s of wall-clock time, its wall-clock limit"),
        "{}",
        refusal.message
    );
    assert_eq!(refusal.hint.as_deref(), Some(INNER_TIMEOUT_HINT));
    // A statement stopped at its limit did not finish slowly.
    let trace = board.take_trace();
    assert!(
        !trace.phases.iter().any(|phase| phase.name == "query.slow"),
        "{trace:?}"
    );
}

#[test]
fn only_a_statement_allowed_more_than_1s_that_finishes_after_more_than_1s_is_slow() {
    let past = TYPED_QUERY_TIME.cpu + Duration::from_millis(1);
    assert!(slow(INNER_QUERY_TIME, past, false));
    assert!(!slow(INNER_QUERY_TIME, past, true), "it timed out");
    assert!(!slow(INNER_QUERY_TIME, TYPED_QUERY_TIME.cpu, false));
    assert!(!slow(TYPED_QUERY_TIME, past, false), "an agent typed it");
}

/// Code that reads the paths of the open tasks, as autosync's report does.
static OPEN_TASKS: Shipped = Shipped {
    plugin: "fixture",
    source: "\
def due(input):
    rows = board.records(type = 'tasks/task/v3', under = '/tasks')
    return {'count': len(rows), 'paths': [r['path'] for r in rows]}
",
    modules: &[],
    summary: "Reads the open tasks.",
    capabilities: &["due"],
    types: &[],
    programs: &[],
};

/// A board with 3 tasks under `/tasks` and 200 in a mount at `/repos/x`.
/// The statement past its limit, this test's refused twin, is the 5 s
/// refusal above, which keeps its code.
#[test]
fn a_plugins_records_under_a_folder_start_from_the_logical_path_index_and_return_the_rows_the_statement_without_the_hint_returns()
 {
    const TASK: &str = r#"{"$type": "tasks/task/v3"}"#;
    let schema = ".board/types/tasks/task/v3.schema.json";
    let library = Scenario::new();
    let names: Vec<String> = (0..200).map(|n| format!("tasks/t{n:03}.json")).collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), TASK)).collect();
    files.push((schema, ITEM_SCHEMA));
    let commit = library.commit(&files);
    let mount = json!({
        "$type": "board/mount/v1",
        "repo": library.path(),
        "follow": "main",
        "commit": commit.to_string(),
    });
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    scenario
        .write(schema, Item::File(ITEM_SCHEMA))
        .write("repos/x.json", Item::File(&mount.to_string()));
    for name in ["c", "a", "b"] {
        scenario.write(&format!("tasks/{name}.json"), Item::File(TASK));
    }
    let hinted = records_sql(Some("tasks/task/v3"), Some("/tasks"), None, None);
    let unhinted = hinted.replace(
        "likelihood(logical GLOB '/tasks/*', 0.0001)",
        "logical GLOB '/tasks/*'",
    );
    assert_ne!(hinted, unhinted);
    let mut board = open(&scenario);
    board.build_in(built(vec![answering(
        "fixture",
        Box::new(move |host| {
            let read = run_shipped(host, &OPEN_TASKS, ("due", &json!({})), Offered::default())?;
            let first = |sql: &str| -> Vec<Value> {
                let rows = host.query(sql, Limit::ALL).unwrap().rows;
                rows.into_iter().map(|row| row[0].clone()).collect()
            };
            let plan = |sql: &str| -> Vec<Value> {
                let explained = format!("EXPLAIN QUERY PLAN {sql}");
                let rows = host.query(&explained, Limit::ALL).unwrap().rows;
                rows.into_iter().map(|row| row[3].clone()).collect()
            };
            Ok(json!({
                "count": read["count"],
                "paths": read["paths"],
                "unhinted": first(&unhinted),
                "all": first("SELECT logical FROM records WHERE type = 'tasks/task/v3'").len(),
                "plan": plan(&hinted),
                "unhinted_plan": plan(&unhinted),
            }))
        }),
    )]));
    let output = call_base(&board, &Plugins::default()).unwrap().output;
    assert_eq!(output["all"], json!(203), "{output:#}");
    let paths = json!(["/tasks/a", "/tasks/b", "/tasks/c"]);
    assert_eq!(output["paths"], paths);
    assert_eq!(output["unhinted"], paths);
    // Without the hint SQLite starts from each reached decision's rows; with
    // it, from the folder's rows in the index of logical paths.
    let logical = |plan: &Value| {
        (plan.as_array().unwrap().iter()).any(|line| {
            line.as_str()
                .is_some_and(|line| line.contains("decided_logical"))
        })
    };
    assert!(logical(&output["plan"]), "{:#}", output["plan"]);
    assert!(
        !logical(&output["unhinted_plan"]),
        "{:#}",
        output["unhinted_plan"]
    );
}
