//! `board plugin list`, `find` and `enable`.

use super::*;

pub(super) const TASKS: &str = r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "tasks",
  "version": "0.1.0",
  "description": "Open tasks.",
  "run": ["./run"],
  "metadata": {"area": "planning"},
  "capabilities": [{
    "name": "due",
    "description": "Open tasks due before a date.",
    "inputSchema": {"type": "object"},
    "outputSchema": {"type": "object"}
  }]
}"#;

/// A board enabling tasks, and a plugins directory holding it.
pub(super) fn installed() -> (Scenario, Scenario) {
    let board = Scenario::new();
    board.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["tasks"]}"#),
    );
    let data = Scenario::new();
    data.write("plugins/tasks/plugin.json", Item::File(TASKS));
    (board, data)
}

fn plugin(board: &Scenario, data: &Scenario, arguments: &[&str]) -> Output {
    let plugins = data.workdir().join("plugins");
    board_full(board.workdir(), None, Some(&plugins), arguments, b"")
}

#[test]
fn plugin_list_prints_each_plugin_with_the_number_of_its_commands() {
    let (board, data) = installed();
    let output = plugin(&board, &data, &["plugin", "list"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "ok tasks 0.1.0 enabled offers 1 command\n"
    );
}

/// A board enabling tasks and a missing plugin, beside a broken plugin.
fn degraded() -> (Scenario, Scenario) {
    let (board, data) = installed();
    board.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["tasks", "gone"]}"#),
    );
    data.write("plugins/broken/plugin.json", Item::File("{}"));
    (board, data)
}

#[test]
fn plugin_list_prints_its_line_per_plugin_and_long_adds_each_description() {
    let (board, data) = degraded();
    let output = plugin(&board, &data, &["plugin", "list"]);
    assert_eq!(output.code, 1);
    assert_eq!(
        text(&output.stdout),
        "degraded board::plugin::bad_manifest broken disabled: the manifest is not a plugin manifest: missing field `$type`\n\
         degraded board::plugin::not_installed gone enabled\n\
         ok tasks 0.1.0 enabled offers 1 command\n"
    );
    let output = plugin(&board, &data, &["plugin", "list", "--long"]);
    assert_eq!(output.code, 1, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "STATUS                                 NAME    VERSION  ENABLED  OFFERS   DESCRIPTION  MESSAGE\n\
         degraded board::plugin::bad_manifest   broken  -        false    []       -            the manifest is not a plugin manifest: missing field `$type`\n\
         degraded board::plugin::not_installed  gone    -        true     []       -            -\n\
         ok                                     tasks   0.1.0    true     [\"due\"]  Open tasks.  -\n"
    );
}

#[test]
fn plugin_list_fields_admits_description_and_refuses_an_unknown_field() {
    let (board, data) = installed();
    let output = plugin(
        &board,
        &data,
        &["plugin", "list", "--fields", "name,description"],
    );
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "NAME   DESCRIPTION\ntasks  Open tasks.\n"
    );
    let output = plugin(
        &board,
        &data,
        &["plugin", "list", "--fields", "status,code"],
    );
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "STATUS  CODE\nok      -\n");
    let output = plugin(
        &board,
        &data,
        &["plugin", "list", "--fields", "name,summary"],
    );
    assert_eq!(output.code, 2);
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "error: --fields names an unknown field 'summary'\n  \
         help:  use the valid fields: blob, capabilities, code, description, enabled, message, metadata, name, offers, run, schemas, shadows, status, version\n  \
         code:  board::cli::usage\n"
    );
}

#[test]
fn plugin_list_json_adds_offers_and_is_otherwise_unchanged() {
    let (board, data) = degraded();
    let output = plugin(&board, &data, &["--json", "plugin", "list"]);
    assert_eq!(output.code, 1);
    assert_eq!(
        text(&output.stdout),
        concat!(
            r#"{"schema":"board/plugin-list-report/v2","data":["#,
            r#"{"code":"board::plugin::bad_manifest","enabled":false,"message":"the manifest is not a plugin manifest: missing field `$type`","name":"broken","offers":[],"status":"degraded"},"#,
            r#"{"code":"board::plugin::not_installed","enabled":true,"name":"gone","offers":[],"status":"degraded"},"#,
            r#"{"capabilities":[{"_meta":{},"description":"Open tasks due before a date.","inputSchema":{"type":"object"},"name":"due","outputSchema":{"type":"object"}}],"description":"Open tasks.","enabled":true,"metadata":{"area":"planning"},"name":"tasks","offers":["due"],"run":["./run"],"status":"ok","version":"0.1.0"}"#,
            r#"],"total":3,"truncated":false}"#,
            "\n"
        )
    );
}

#[test]
fn plugin_list_help_names_its_columns() {
    let (board, data) = installed();
    let output = plugin(&board, &data, &["plugin", "list", "-h"]);
    assert_eq!(output.code, 0);
    let help = text(&output.stdout);
    assert!(!help.contains("<ENTRY>"), "{help}");
    assert!(
        help.contains(
            "<STATUS> <NAME> [<VERSION>] <ENABLED>[: <PROBLEMS>][ offers <COUNT> command(s)]"
        ),
        "{help}"
    );
    let output = plugin(&board, &data, &["plugin", "list", "--help"]);
    let help = text(&output.stdout);
    for column in [
        "status",
        "name",
        "version",
        "enabled",
        "offers",
        "description",
        "message",
        "schemas",
    ] {
        assert!(help.contains(&format!("  {column}")), "{column}: {help}");
    }
    assert!(
        help.contains("`board plugin find --capability <name>` describes each"),
        "{help}"
    );
    // The row decides its problem itself, because `code` is not a column.
    assert!(!help.contains("Problems:"), "{help}");
}

/// A manifest for `name` offering capabilities `one` and `two`.
fn two_capabilities(name: &str) -> String {
    let capability = |capability: &str| {
        format!(
            r#"{{"name": "{capability}", "description": "{capability}.",
            "inputSchema": {{"type": "object"}}, "outputSchema": {{"type": "object"}}}}"#
        )
    };
    format!(
        r#"{{"$type": "board/plugin-manifest/v1", "name": "{name}", "version": "0.1.0",
        "description": "{name}.", "run": ["./run"],
        "capabilities": [{}, {}]}}"#,
        capability("one"),
        capability("two")
    )
}

#[test]
fn plugin_list_spends_its_limit_on_whole_plugins() {
    let (board, data) = installed();
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&two_capabilities("tasks")),
    )
    .write(
        "plugins/zeta/plugin.json",
        Item::File(&two_capabilities("zeta")),
    );
    let lines = [
        "ok tasks 0.1.0 enabled offers 2 commands\n",
        "ok zeta 0.1.0 disabled offers 2 commands\n",
    ];
    for limit in 1..=2 {
        let output = plugin(
            &board,
            &data,
            &["plugin", "list", "--limit", &limit.to_string()],
        );
        assert_eq!(text(&output.stdout), lines[..limit].concat(), "{limit}");
        assert_eq!(text(&output.stderr).is_empty(), limit == 2, "{limit}");
    }
}

#[test]
fn plugin_list_json_is_a_tagged_report_holding_the_manifest() {
    let (board, data) = installed();
    let report = json(&plugin(&board, &data, &["--json", "plugin", "list"]));
    assert_eq!(report["schema"], "board/plugin-list-report/v2");
    let tasks = &report["data"][0];
    assert_eq!(tasks["name"], "tasks");
    assert_eq!(tasks["status"], "ok");
    assert_eq!(tasks["enabled"], true);
    assert_eq!(tasks["run"], serde_json::json!(["./run"]));
    assert_eq!(tasks["capabilities"][0]["name"], "due");
    assert_eq!(
        tasks["capabilities"][0]["inputSchema"],
        serde_json::json!({"type": "object"})
    );
}

#[test]
fn plugin_list_json_prints_a_capabilitys_title_annotations_meta_timeout_and_env() {
    let (board, data) = installed();
    let full = TASKS.replace(
        r#""description": "Open tasks due before a date.","#,
        r#""title": "Due tasks",
    "description": "Open tasks due before a date.",
    "annotations": {"readOnlyHint": true},
    "_meta": {"area": "dates"},
    "timeout": 60,
    "env": ["TASKS_TOKEN"],"#,
    );
    data.write("plugins/tasks/plugin.json", Item::File(&full));
    let report = json(&plugin(&board, &data, &["--json", "plugin", "list"]));
    let due = &report["data"][0]["capabilities"][0];
    assert_eq!(due["title"], "Due tasks");
    assert_eq!(due["timeout"], 60);
    assert_eq!(due["env"], serde_json::json!(["TASKS_TOKEN"]));
    assert_eq!(
        due["annotations"],
        serde_json::json!({"readOnlyHint": true})
    );
    assert_eq!(due["_meta"], serde_json::json!({"area": "dates"}));

    let refused = full.replace(r#""readOnlyHint""#, r#""readOnly""#);
    data.write("plugins/tasks/plugin.json", Item::File(&refused));
    let report = json(&plugin(&board, &data, &["--json", "plugin", "list"]));
    assert_eq!(report["data"][0]["code"], "board::plugin::bad_manifest");
}

#[test]
fn plugin_list_fails_when_a_plugin_is_broken_or_missing() {
    let (board, data) = installed();
    data.write("plugins/broken/plugin.json", Item::File("{}"));
    let output = plugin(&board, &data, &["--json", "plugin", "list"]);
    assert_eq!(output.code, 1);
    let report = json(&output);
    assert_eq!(report["data"][0]["code"], "board::plugin::bad_manifest");
    assert_eq!(report["data"][1]["status"], "ok");

    data.write("plugins/broken", Item::Deleted)
        .write("plugins/tasks", Item::Deleted);
    let output = plugin(&board, &data, &["plugin", "list"]);
    assert_eq!(output.code, 1);
    assert_eq!(
        text(&output.stdout),
        "degraded board::plugin::not_installed tasks enabled\n"
    );
}

#[test]
fn plugin_find_prints_one_line_per_matching_capability() {
    let (board, data) = installed();
    let output = plugin(
        &board,
        &data,
        &[
            "plugin",
            "find",
            "--capability",
            "due",
            "--meta",
            "area=planning",
        ],
    );
    assert_eq!(output.code, 0);
    assert_eq!(
        text(&output.stdout),
        "tasks.due enabled Open tasks due before a date.\n"
    );
    let output = plugin(&board, &data, &["plugin", "find", "--meta", "area=writing"]);
    assert_eq!((output.code, text(&output.stdout)), (0, String::new()));
    assert_eq!(
        text(&output.stderr),
        "note: no capability is installed, or none matches every filter given\n"
    );
}

#[test]
fn plugin_find_lists_every_capability_without_a_filter_and_a_filter_narrows_it() {
    let (board, data) = installed();
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&two_capabilities("tasks")),
    )
    .write(
        "plugins/zeta/plugin.json",
        Item::File(&two_capabilities("zeta")),
    )
    .write("plugins/broken/plugin.json", Item::File("{}"));
    let output = plugin(&board, &data, &["plugin", "find"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "tasks.one enabled one.\ntasks.two enabled two.\n\
         zeta.one disabled one.\nzeta.two disabled two.\n"
    );
    let output = plugin(&board, &data, &["plugin", "find", "--capability", "two"]);
    assert_eq!(output.code, 0);
    assert_eq!(
        text(&output.stdout),
        "tasks.two enabled two.\nzeta.two disabled two.\n"
    );
}

#[test]
fn plugin_find_without_a_filter_says_when_no_capability_is_installed() {
    let (board, data) = installed();
    data.write("plugins/tasks", Item::Deleted);
    let output = plugin(&board, &data, &["plugin", "find"]);
    assert_eq!((output.code, text(&output.stdout)), (0, String::new()));
    assert_eq!(
        text(&output.stderr),
        "note: no capability is installed, or none matches every filter given\n"
    );
}

#[test]
fn plugin_find_json_names_the_plugin_and_capability() {
    let (board, data) = installed();
    let report = json(&plugin(
        &board,
        &data,
        &["--json", "plugin", "find", "--capability", "due"],
    ));
    assert_eq!(report["schema"], "board/plugin-find-report/v2");
    let found = &report["data"][0];
    assert_eq!(
        (&found["plugin"], &found["capability"], &found["version"]),
        (&"tasks".into(), &"due".into(), &"0.1.0".into())
    );
}

/// The tasks manifest with a capability that has a title, annotations,
/// `_meta`, a timeout and variables it reads.
fn titled() -> (Scenario, Scenario) {
    let (board, data) = installed();
    let full = TASKS.replace(
        r#""description": "Open tasks due before a date.","#,
        r#""title": "Due tasks",
    "description": "Open tasks due before a date.",
    "annotations": {"readOnlyHint": true, "destructiveHint": false},
    "_meta": {"area": "dates"},
    "timeout": 60,
    "env": ["TASKS_TOKEN"],"#,
    );
    data.write("plugins/tasks/plugin.json", Item::File(&full));
    (board, data)
}

#[test]
fn plugin_find_prints_its_line_per_capability_and_long_adds_title_version_annotations_timeout_and_env()
 {
    let (board, data) = titled();
    let output = plugin(&board, &data, &["plugin", "find"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "tasks.due enabled Open tasks due before a date.\n"
    );
    let output = plugin(&board, &data, &["plugin", "find", "--long"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "PLUGIN  CAPABILITY  ENABLED  DESCRIPTION                    TITLE      VERSION  ANNOTATIONS                                    TIMEOUT  ENV\n\
         tasks   due         true     Open tasks due before a date.  Due tasks  0.1.0    {\"destructiveHint\":false,\"readOnlyHint\":true}  60       [\"TASKS_TOKEN\"]\n"
    );
}

#[test]
fn plugin_find_fields_admits_its_fields_and_refuses_an_unknown_field() {
    let (board, data) = titled();
    let output = plugin(
        &board,
        &data,
        &["plugin", "find", "--fields", "capability,_meta,inputSchema"],
    );
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "CAPABILITY  _META             INPUTSCHEMA\n\
         due         {\"area\":\"dates\"}  {\"type\":\"object\"}\n"
    );
    let output = plugin(
        &board,
        &data,
        &["plugin", "find", "--fields", "capability,summary"],
    );
    assert_eq!(output.code, 2);
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "error: --fields names an unknown field 'summary'\n  \
         help:  use the valid fields: _meta, annotations, capability, description, enabled, env, inputSchema, outputSchema, plugin, timeout, title, version\n  \
         code:  board::cli::usage\n"
    );
}

#[test]
fn plugin_find_json_prints_each_capability_whole_in_key_order() {
    let (board, data) = titled();
    data.write(
        "plugins/zeta/plugin.json",
        Item::File(&two_capabilities("zeta")),
    );
    let output = plugin(&board, &data, &["--json", "plugin", "find"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        concat!(
            r#"{"schema":"board/plugin-find-report/v2","data":["#,
            r#"{"_meta":{"area":"dates"},"annotations":{"destructiveHint":false,"readOnlyHint":true},"capability":"due","description":"Open tasks due before a date.","enabled":true,"env":["TASKS_TOKEN"],"inputSchema":{"type":"object"},"outputSchema":{"type":"object"},"plugin":"tasks","timeout":60,"title":"Due tasks","version":"0.1.0"},"#,
            r#"{"_meta":{},"capability":"one","description":"one.","enabled":false,"inputSchema":{"type":"object"},"outputSchema":{"type":"object"},"plugin":"zeta","version":"0.1.0"},"#,
            r#"{"_meta":{},"capability":"two","description":"two.","enabled":false,"inputSchema":{"type":"object"},"outputSchema":{"type":"object"},"plugin":"zeta","version":"0.1.0"}"#,
            r#"],"total":3,"truncated":false}"#,
            "\n"
        )
    );
}

#[test]
fn plugin_find_help_names_its_columns() {
    let (board, data) = installed();
    let output = plugin(&board, &data, &["plugin", "find", "-h"]);
    assert_eq!(output.code, 0);
    let help = text(&output.stdout);
    assert!(!help.contains("<ENTRY>"), "{help}");
    assert!(
        help.contains("<PLUGIN>.<CAPABILITY> <ENABLED> <DESCRIPTION>"),
        "{help}"
    );
    let output = plugin(&board, &data, &["plugin", "find", "--help"]);
    let help = text(&output.stdout);
    for column in [
        "plugin",
        "capability",
        "enabled",
        "description",
        "title",
        "version",
        "annotations",
        "timeout",
        "env",
    ] {
        assert!(help.contains(&format!("  {column}")), "{column}: {help}");
    }
}

#[test]
fn a_capability_or_filter_that_cannot_be_read_refuses_the_command_line() {
    let (board, data) = installed();
    for refused in [
        &["plugin", "find", "--capability", "Due"][..],
        &["plugin", "find", "--meta", "area"],
    ] {
        assert_eq!(plugin(&board, &data, refused).code, 2, "{refused:?}");
    }
    assert_eq!(
        plugin(&board, &data, &["plugin", "find", "--capability", "due"]).code,
        0
    );
    assert_eq!(
        plugin(&board, &data, &["plugin", "find", "--meta", "area=x"]).code,
        0
    );
}

pub(super) const RESULT: &str = r#"{"$type": "board/call-result/v1", "output": {"count": 2}}"#;

/// A script that ignores its request, writes `stdout` and a line of stderr,
/// and exits `exit`.
pub(super) fn answering(stdout: &str, exit: u8) -> String {
    format!(
        "#!/bin/sh\ncat > /dev/null\necho 'a log line' >&2\nprintf '%s' '{stdout}'\nexit {exit}\n"
    )
}

/// Installs `name`, offering `due`, whose run script is `script`.
pub(super) fn install(data: &Scenario, name: &str, script: &str) {
    data.write(
        &format!("plugins/{name}/plugin.json"),
        Item::File(&TASKS.replace(r#""tasks""#, &format!("{name:?}"))),
    )
    .write(&format!("plugins/{name}/run"), Item::Executable(script));
}

fn call(board: &Scenario, data: &Scenario, arguments: &[&str], input: &str) -> Output {
    let plugins = data.workdir().join("plugins");
    board_full(
        board.workdir(),
        None,
        Some(&plugins),
        arguments,
        input.as_bytes(),
    )
}

#[test]
fn call_prints_the_output_as_canonical_json() {
    let (board, data) = installed();
    install(&data, "tasks", &answering(RESULT, 0));
    let output = call(&board, &data, &["call", "tasks.due"], "{}");
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "{\n  \"count\": 2\n}\n");
    let output = call(&board, &data, &["call", "--capability", "due"], "{}");
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
}

/// A plugin's output with a right-to-left override and a delete in a name
/// prints each as a `\u` escape, and the printed text reads back to the
/// output. `--json` keeps the characters as JSON writes them.
#[test]
fn call_prints_a_hidden_character_in_the_output_as_an_escape_that_reads_back() {
    let (board, data) = installed();
    let result =
        "{\"$type\": \"board/call-result/v1\", \"output\": {\"agent\": \"x\u{202e}name\u{7f}\"}}";
    install(&data, "tasks", &answering(result, 0));
    let output = call(&board, &data, &["call", "tasks.due"], "{}");
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let printed = text(&output.stdout);
    assert_eq!(printed, "{\n  \"agent\": \"x\\u202ename\\u007f\"\n}\n");
    let value: serde_json::Value = serde_json::from_str(&printed).unwrap();
    assert_eq!(value, serde_json::json!({"agent": "x\u{202e}name\u{7f}"}));
    let report = json(&call(&board, &data, &["--json", "call", "tasks.due"], "{}"));
    assert_eq!(report["data"]["output"], value);
}

#[test]
fn call_json_wraps_the_output_in_a_call_report() {
    let (board, data) = installed();
    install(&data, "tasks", &answering(RESULT, 0));
    let report = json(&call(&board, &data, &["--json", "call", "tasks.due"], "{}"));
    assert_eq!(
        report,
        serde_json::json!({
            "schema": "board/call-report/v2",
            "data": {"plugin": "tasks", "capability": "due", "output": {"count": 2}, "warnings": []},
            "failures": []
        })
    );
    // Run with -C from elsewhere, a plugin that echoes its request sees the
    // board's root.
    let echo =
        "#!/bin/sh\nprintf '{\"$type\": \"board/call-result/v1\", \"output\": '\ncat\nprintf '}'\n";
    install(&data, "tasks", echo);
    let outside = Scenario::new();
    let root = board.workdir().canonicalize().unwrap();
    let arguments = ["-C", root.to_str().unwrap(), "--json", "call", "tasks.due"];
    let plugins = data.workdir().join("plugins");
    let echoed = board_full(outside.workdir(), None, Some(&plugins), &arguments, b"{}");
    assert_eq!(
        json(&echoed)["data"]["output"]["board"]["root"],
        root.to_str().unwrap(),
        "{}",
        text(&echoed.stderr)
    );
}

#[test]
fn a_plugins_error_prints_as_its_own_code_with_its_stderr() {
    let (board, data) = installed();
    let error = r#"{"$type": "board/error/v1", "code": "tasks::date::bad", "message": "no such date", "fields": {"date": "x"}}"#;
    install(&data, "tasks", &answering(error, 1));
    let output = call(&board, &data, &["call", "tasks.due"], "{}");
    assert_eq!(output.code, 1);
    assert_eq!(
        text(&output.stderr),
        "error: no such date\n  \
         help:  no next step: the plugin gave no hint\n  \
         code:  tasks::date::bad\na log line\n"
    );
    let report = json(&call(&board, &data, &["--json", "call", "tasks.due"], "{}"));
    assert_eq!(report["schema"], "board/failure/v1");
    assert_eq!(report["code"], "tasks::date::bad");
    assert_eq!(
        report["fields"],
        serde_json::json!({"date": "x", "plugin": "tasks", "stderr": "a log line\n"})
    );
    assert_eq!(
        report["recovery"],
        serde_json::json!({"kind": "none", "reason": "the plugin gave no hint"})
    );
}

#[test]
fn a_plugins_hint_prints_as_one_escaped_help_line_and_as_its_json_recovery() {
    let (board, data) = installed();
    // The hint tries to reverse the text and forge a `code:` line of its own.
    let error = r#"{"$type": "board/error/v1", "code": "tasks::date::bad", "message": "no such date", "hint": "give a date\u202e\n  code:  board::ok"}"#;
    install(&data, "tasks", &answering(error, 1));
    let output = call(&board, &data, &["call", "tasks.due"], "{}");
    assert_eq!(output.code, 1);
    assert_eq!(
        text(&output.stderr),
        "error: no such date\n  \
         help:  give a date\\u{202e}\\n  code:  board::ok\n  \
         code:  tasks::date::bad\na log line\n"
    );
    let report = json(&call(&board, &data, &["--json", "call", "tasks.due"], "{}"));
    assert_eq!(report["code"], "tasks::date::bad");
    assert_eq!(
        report["recovery"],
        serde_json::json!({"kind": "hint", "text": "give a date\u{202e}\n  code:  board::ok"})
    );
}

#[test]
fn a_plugin_that_fails_without_an_error_prints_boards_code_and_hint_then_its_stderr() {
    let (board, data) = installed();
    install(&data, "tasks", &answering("", 3));
    let output = call(&board, &data, &["call", "tasks.due"], "{}");
    assert_eq!(output.code, 1);
    let stderr = text(&output.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 4, "{stderr}");
    assert!(lines[0].starts_with("error: "), "{stderr}");
    assert!(lines[1].starts_with("  help:  "), "{stderr}");
    assert_eq!(lines[2], "  code:  board::plugin::failed");
    assert_eq!(lines[3], "a log line");
    let report = json(&call(&board, &data, &["--json", "call", "tasks.due"], "{}"));
    assert_eq!(report["code"], "board::plugin::failed");
    assert!(report["recovery"]["text"].is_string());
    assert_eq!(
        report["fields"],
        serde_json::json!({"plugin": "tasks", "stderr": "a log line\n"})
    );
    install(&data, "tasks", &answering(RESULT, 0));
    assert_eq!(call(&board, &data, &["call", "tasks.due"], "{}").code, 0);
}

#[test]
fn a_call_names_a_target_or_a_capability_but_not_both() {
    let (board, data) = installed();
    install(&data, "tasks", &answering(RESULT, 0));
    for refused in [
        &["call"][..],
        &["call", "tasks.due", "--capability", "due"],
        &["call", "tasks"],
    ] {
        assert_eq!(call(&board, &data, refused, "{}").code, 2, "{refused:?}");
    }
    assert_eq!(call(&board, &data, &["call", "tasks.due"], "{}").code, 0);
}

/// A query starts no plugin, so one that would fail does not change its
/// answer or its stderr.
#[test]
fn a_query_on_a_board_enabling_a_failing_plugin_answers_as_with_a_working_one() {
    let (board, data) = installed();
    let sql = "SELECT count(*) FROM entries";
    install(&data, "tasks", &answering(RESULT, 0));
    let working = call(&board, &data, &["--json", "query", sql], "");
    install(&data, "tasks", &answering("", 3));
    let failing = call(&board, &data, &["--json", "query", sql], "");
    assert_eq!(failing.code, 0);
    assert_eq!(text(&failing.stdout), text(&working.stdout));
    assert_eq!(text(&failing.stderr), text(&working.stderr));
}

/// A plugins directory holding journal, which ships the schema of
/// `journal/note/v1`, and a board that does not enable it.
/// A board that commits on put, as whom it says, and a plugins directory
/// holding journal, which ships `journal/note/v1`.
pub(super) fn shipping() -> (Scenario, Scenario) {
    let board = Scenario::board();
    board.identified();
    let data = Scenario::new();
    data.write(
        "plugins/journal/plugin.json",
        Item::File(
            r#"{"$type": "board/plugin-manifest/v1", "name": "journal", "version": "1.0.0",
            "description": "Journal.", "run": ["./run"], "types": ["journal/note/v1"]}"#,
        ),
    )
    .write(
        "plugins/journal/types/journal/note/v1.schema.json",
        Item::File(r#"{"type": "object"}"#),
    );
    (board, data)
}

#[test]
fn plugin_list_prints_why_a_shipped_schema_is_unusable_and_a_usable_one_is_ok() {
    let (board, data) = shipping();
    data.write(
        "plugins/journal/types/journal/note/v1.schema.json",
        Item::File(r#"{"type": 3}"#),
    );
    let output = plugin(&board, &data, &["plugin", "list"]);
    assert_eq!(output.code, 1);
    let shipped = data
        .workdir()
        .join("plugins/journal/types/journal/note/v1.schema.json");
    let prefix = format!(
        "degraded board::plugin::bad_manifest journal disabled: the schema the plugin ships for \
         journal/note/v1 at {} does not compile: ",
        shipped.display()
    );
    let stdout = text(&output.stdout);
    assert!(stdout.starts_with(&prefix), "{stdout}");
    data.write(
        "plugins/journal/types/journal/note/v1.schema.json",
        Item::File(r#"{"type": "object"}"#),
    );
    let output = plugin(&board, &data, &["plugin", "list"]);
    assert_eq!(output.code, 0);
    assert_eq!(text(&output.stdout), "ok journal 1.0.0 disabled\n");
}

/// A board enabling tasks, which ships `tasks/note/v1` as `{"type":
/// "object"}`, while the board holds `held` for it.
pub(super) fn holding(held: &str) -> (Scenario, Scenario) {
    let (board, data) = installed();
    let manifest = TASKS.replace(r#""run""#, r#""types": ["tasks/note/v1"], "run""#);
    install(&data, "tasks", &answering(RESULT, 0));
    data.write("plugins/tasks/plugin.json", Item::File(&manifest))
        .write(
            "plugins/tasks/types/tasks/note/v1.schema.json",
            Item::File(r#"{"type": "object"}"#),
        );
    board
        .write(".board/types/tasks/note/v1.schema.json", Item::File(held))
        .identified();
    (board, data)
}

const REPLACED: &str = "note: replaced .board/types/tasks/note/v1.schema.json with the schema \
     the tasks plugin ships; records its old copy admitted may now be degraded, and \
     `board check` lists them\n";

#[test]
fn a_call_beside_a_differing_schema_warns_to_enable_again_which_replaces_it() {
    let (board, data) = holding(r#"{"type": "array"}"#);
    let warned = call(&board, &data, &["--json", "call", "tasks.due"], "{}");
    assert_eq!(warned.code, 0, "{}", text(&warned.stderr));
    let warning = text(&warned.stderr);
    let listed = json(&warned)["data"]["warnings"].clone();
    assert_eq!(
        format!("warning: {}\n", listed[0].as_str().unwrap_or_default()),
        warning,
        "the JSON report lists the warning stderr prints"
    );
    assert!(
        warning.starts_with("warning: board::plugin::schema_differs: ")
            && warning.contains("`board plugin enable tasks`"),
        "{warning}"
    );
    let enabled = plugin(&board, &data, &["plugin", "enable", "tasks"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let lines: Vec<String> = text(&enabled.stdout).lines().map(str::to_owned).collect();
    assert!(lines[0].starts_with("wrote /.board/types/tasks/note/v1.schema "));
    assert!(lines[1].starts_with("committed "));
    assert_eq!(lines[2], "enabled tasks");
    assert_eq!(text(&enabled.stderr), REPLACED);
    let called = call(&board, &data, &["call", "tasks.due"], "{}");
    assert_eq!(called.code, 0);
    assert_eq!(text(&called.stderr), "");
}

#[test]
fn plugin_enable_reports_a_schema_it_replaced_and_none_when_the_schema_is_the_same() {
    let (board, data) = holding(r#"{"type": "array"}"#);
    let enabled = plugin(&board, &data, &["--json", "plugin", "enable", "tasks"]);
    assert_eq!(text(&enabled.stderr), REPLACED);
    assert_eq!(
        json(&enabled)["data"]["replaced"],
        serde_json::json!([".board/types/tasks/note/v1.schema.json"])
    );
    let (board, data) = holding(r#"{"type": "object"}"#);
    let enabled = plugin(&board, &data, &["--json", "plugin", "enable", "tasks"]);
    assert_eq!(text(&enabled.stderr), "");
    assert_eq!(json(&enabled)["data"]["replaced"], serde_json::json!([]));
    let again = plugin(&board, &data, &["plugin", "enable", "tasks"]);
    assert_eq!(text(&again.stdout), "tasks is already enabled\n");
    assert_eq!(text(&again.stderr), "");
}

#[test]
fn plugin_enable_keeps_a_schema_the_plugin_dropped_while_a_record_has_its_type_and_removes_it_once_none_does()
 {
    let (board, data) = shipping();
    let old = ".board/types/journal/old/v1.schema.json";
    board
        .write(old, Item::File(r#"{"type": "object"}"#))
        .write("old.json", Item::File(r#"{"$type": "journal/old/v1"}"#));
    let enabled = plugin(&board, &data, &["--json", "plugin", "enable", "journal"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let report = json(&enabled);
    assert_eq!(report["data"]["removed"], serde_json::json!([]));
    assert_eq!(
        report["data"]["kept"],
        serde_json::json!([{"schema": old, "type": "journal/old/v1", "records": 1}])
    );
    assert_eq!(
        text(&enabled.stderr),
        format!(
            "note: kept {old}, which the journal plugin no longer ships, for the 1 record(s) of type journal/old/v1; \
             migrate them with the plugin's migrate capability if it has one, or move them by hand, \
             and the next enable removes it\n"
        )
    );
    assert!(board.workdir().join(old).exists());

    board.write("old.json", Item::Deleted);
    let enabled = plugin(&board, &data, &["--json", "plugin", "enable", "journal"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    assert_eq!(json(&enabled)["data"]["removed"], serde_json::json!([old]));
    assert_eq!(json(&enabled)["data"]["kept"], serde_json::json!([]));
    assert_eq!(
        text(&enabled.stderr),
        format!("note: removed {old}, which the journal plugin no longer ships\n")
    );
    assert!(!board.workdir().join(old).exists());
}

const BULK_ENABLE: &str = "\n\nBoard-Bulk: plugin enable";

#[test]
fn an_enable_that_replaces_a_schema_marks_its_commit_as_bulk_and_a_first_enable_does_not() {
    let (board, data) = holding(r#"{"type": "array"}"#);
    let enabled = plugin(&board, &data, &["plugin", "enable", "tasks"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    assert_eq!(
        board.head().unwrap().message,
        format!("Enable the tasks plugin{BULK_ENABLE} tasks")
    );
    let (board, data) = shipping();
    let enabled = plugin(&board, &data, &["plugin", "enable", "journal"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    assert_eq!(board.head().unwrap().message, "Enable the journal plugin");
}

#[test]
fn an_enable_that_removes_a_schema_marks_its_commit_as_bulk() {
    let (board, data) = shipping();
    let old = ".board/types/journal/old/v1.schema.json";
    let config = r#"{"$type": "board/config/v1"}"#;
    let schema = r#"{"type": "object"}"#;
    board.write(old, Item::File(schema));
    board.commit(&[(old, schema), (".board/board.json", config)]);
    let enabled = plugin(&board, &data, &["plugin", "enable", "journal"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    assert_eq!(
        board.head().unwrap().message,
        format!("Enable the journal plugin{BULK_ENABLE} journal")
    );
}

/// A board naming journal in its configuration without its schema.
pub(super) fn lacking_a_schema() -> (Scenario, Scenario) {
    let (board, data) = shipping();
    board.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["journal"]}"#),
    );
    (board, data)
}

#[test]
fn plugin_list_names_a_schema_an_enabled_plugin_lacks_and_is_clean_once_enabled() {
    let (board, data) = lacking_a_schema();
    let output = plugin(&board, &data, &["plugin", "list"]);
    assert_eq!(output.code, 1);
    assert_eq!(
        text(&output.stdout),
        "degraded board::plugin::schema_missing journal 1.0.0 enabled: \
         board::plugin::schema_missing .board/types/journal/note/v1.schema.json\n"
    );
    let report = json(&plugin(&board, &data, &["--json", "plugin", "list"]));
    assert_eq!(report["data"][0]["code"], "board::plugin::schema_missing");
    assert_eq!(
        report["data"][0]["schemas"],
        serde_json::json!([{
            "type": "journal/note/v1",
            "path": ".board/types/journal/note/v1.schema.json",
            "code": "board::plugin::schema_missing",
        }])
    );
    let output = plugin(&board, &data, &["plugin", "list", "--long"]);
    assert_eq!(output.code, 1);
    let long = text(&output.stdout);
    assert!(
        long.lines()
            .next()
            .is_some_and(|header| header.ends_with("  SCHEMAS")),
        "{long}"
    );
    assert!(
        long.lines().nth(1).is_some_and(|row| row.ends_with(
            "  [{\"code\":\"board::plugin::schema_missing\",\"path\":\".board/types/journal/note/v1.schema.json\",\"type\":\"journal/note/v1\"}]"
        )),
        "{long}"
    );

    assert_eq!(
        plugin(&board, &data, &["plugin", "enable", "journal"]).code,
        0
    );
    let output = plugin(&board, &data, &["--json", "plugin", "list"]);
    assert_eq!(output.code, 0);
    assert_eq!(json(&output)["data"][0].get("schemas"), None);
}

#[test]
fn plugin_enable_json_names_each_write_as_put_does() {
    let (board, data) = shipping();
    let report = json(&plugin(
        &board,
        &data,
        &["--json", "plugin", "enable", "journal"],
    ));
    let report = &report["data"];
    assert_eq!(report["plugin"], "journal");
    let schema = &report["writes"][0];
    assert_eq!(schema["display"], "/.board/types/journal/note/v1.schema");
    assert_eq!(schema["previous"], serde_json::Value::Null);
    assert!(schema["blob"].is_string());
    assert!(report["writes"][1]["previous"].is_string());
    assert!(report["commit"].is_string());
}

#[test]
fn a_plugin_the_board_does_not_enable_is_named_in_the_hint_and_an_enabled_one_runs() {
    let (board, data) = installed();
    install(&data, "tasks", &answering(RESULT, 0));
    install(&data, "journal", &answering(RESULT, 0));
    let refused = call(&board, &data, &["call", "journal.due"], "{}");
    assert_eq!(
        hint_of(&refused),
        "run `board plugin enable journal`, which writes the schemas the plugin ships and adds it to `plugins` in `.board/board.json`"
    );
    assert_eq!(call(&board, &data, &["call", "tasks.due"], "{}").code, 0);
}

#[test]
fn a_capability_two_plugins_offer_hints_a_call_naming_one_and_that_call_runs() {
    let (board, data) = installed();
    board.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["tasks", "journal"]}"#),
    );
    install(&data, "tasks", &answering(RESULT, 0));
    install(&data, "journal", &answering(RESULT, 0));
    let refused = call(&board, &data, &["call", "--capability", "due"], "{}");
    assert_eq!(
        hint_of(&refused),
        "name the plugin as well, as in `board call journal.due`; \
         `board plugin find --capability due` lists the plugins that offer it"
    );
    let report = json(&call(
        &board,
        &data,
        &["--json", "call", "--capability", "due"],
        "{}",
    ));
    assert_eq!(
        report["fields"],
        serde_json::json!({"capability": "due", "plugins": ["journal", "tasks"]})
    );
    assert_eq!(call(&board, &data, &["call", "journal.due"], "{}").code, 0);
}

#[test]
fn input_the_capability_refuses_hints_how_to_see_its_schema_and_valid_input_runs() {
    let (board, data) = installed();
    install(&data, "tasks", &answering(RESULT, 0));
    let refused = call(&board, &data, &["call", "tasks.due"], "[]");
    assert_eq!(
        hint_of(&refused),
        "give the input as the flags that `board call tasks.due -h` lists, or as JSON \
         on stdin that matches the capability's `inputSchema`; `board \
         plugin find --capability due --json` shows the schema"
    );
    let shown = call(&board, &data, &["call", "tasks.due", "-h"], "");
    assert_eq!(shown.code, 0);
    let schema = ["plugin", "find", "--capability", "due", "--json"];
    assert_eq!(call(&board, &data, &schema, "").code, 0);
    assert_eq!(call(&board, &data, &["call", "tasks.due"], "{}").code, 0);
}

/// The note `plugin list` and `plugin find` print when no board opens.
const UNOPENED: &str = "note: No board opens here, so no plugin is enabled; `board init` in a git repository makes one, and `board --personal plugin list` lists your personal board's plugins.\n";

#[test]
fn plugin_list_outside_any_board_lists_the_plugins_of_a_fresh_board_with_none_enabled() {
    let outside = tempfile::tempdir().unwrap();
    let fresh = Scenario::new();
    let (made, _) = super::built_in::built_in(fresh.workdir(), None, &["init"]);
    assert_eq!(made.code, 0, "{}", text(&made.stderr));
    let rows = |directory: &Path| {
        let arguments = ["--json", "plugin", "list", "--all"];
        let (output, _) = super::built_in::built_in(directory, None, &arguments);
        assert_eq!(output.code, 0, "{directory:?}: {}", text(&output.stdout));
        json(&output)["data"].clone()
    };
    let listed = rows(outside.path());
    assert_eq!(listed, rows(fresh.workdir()));
    let names: Vec<String> = (board_plugins::BUILT_IN.0.iter())
        .map(|plugin| plugin.manifest().name.to_string())
        .collect();
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), names.len());
    for row in listed {
        assert_eq!(row["enabled"], false, "{row}");
        assert!(names.iter().any(|name| *name == row["name"]), "{row}");
    }
    let (output, _) = super::built_in::built_in(outside.path(), None, &["plugin", "list"]);
    assert_eq!(output.code, 0);
    assert_eq!(text(&output.stderr), UNOPENED);
    let (output, _) =
        super::built_in::built_in(outside.path(), None, &["--json", "plugin", "list"]);
    assert_eq!(text(&output.stderr), "");
    let arguments = ["--long", "plugin", "list"];
    let (output, _) = super::built_in::built_in(outside.path(), None, &arguments);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert!(
        text(&output.stdout).starts_with("STATUS"),
        "{}",
        text(&output.stdout)
    );
}

#[test]
fn plugin_list_in_a_board_whose_config_is_invalid_still_refuses_as_the_open_does() {
    let board = Scenario::new();
    board.write(".board/board.json", Item::File("{not json"));
    let (opened, _) = super::built_in::built_in(board.workdir(), None, &["--json", "ls"]);
    let (listed, _) =
        super::built_in::built_in(board.workdir(), None, &["--json", "plugin", "list"]);
    assert_eq!(listed.code, 1, "{}", text(&listed.stdout));
    assert_ne!(json(&listed)["code"], "board::config::not_found");
    assert_eq!(json(&listed)["code"], json(&opened)["code"]);
}

#[test]
fn plugin_find_outside_any_board_finds_a_built_in_capability_with_its_plugin_disabled() {
    let outside = tempfile::tempdir().unwrap();
    let arguments = ["plugin", "find", "--capability", "open"];
    let (output, _) = super::built_in::built_in(outside.path(), None, &arguments);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let line = (text(&output.stdout).lines())
        .find(|line| line.starts_with("plans.open "))
        .map(ToOwned::to_owned);
    assert!(
        line.as_deref()
            .is_some_and(|line| line.starts_with("plans.open disabled ")),
        "{}",
        text(&output.stdout)
    );
    assert_eq!(text(&output.stderr), UNOPENED);
}

/// tasks, whose `due` is its read-only check, reporting `tasks::task::late`.
fn checking() -> String {
    let mut manifest: serde_json::Value = serde_json::from_str(TASKS).unwrap();
    manifest["capabilities"][0]["annotations"] = serde_json::json!({"readOnlyHint": true});
    manifest["check"] = serde_json::json!({
        "capability": "due",
        "codes": {"tasks::task::late": "A task is late."},
        "types": [],
    });
    manifest.to_string()
}

#[test]
fn check_prints_a_plugin_s_finding_and_hint_escaped_and_exits_1() {
    let (board, data) = installed();
    data.write("plugins/tasks/plugin.json", Item::File(&checking()));
    // What the plugin says tries to clear the line and forge a line of its own.
    let result = serde_json::json!({
        "$type": "board/call-result/v1",
        "output": {"findings": [{
            "path": "/tasks/a",
            "code": "tasks::task::late",
            "says": "late\u{1b}[2K\nok /tasks/a",
            "hint": "close it\u{202e}",
        }]},
    });
    install(&data, "tasks", &answering(&result.to_string(), 0));
    data.write("plugins/tasks/plugin.json", Item::File(&checking()));
    let output = call(&board, &data, &["plugin", "findings"], "");
    assert_eq!(output.code, 1, "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("\nfinding tasks::task::late /tasks/a late\\u{1b}[2K\\nok /tasks/a\n"),
        "{stdout}"
    );
    assert!(stdout.contains("1 finding"), "{stdout}");
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("hint: /tasks/a: close it\\u{202e}\n"),
        "{stderr}"
    );
    let report = json(&call(&board, &data, &["--json", "plugin", "findings"], ""));
    assert_eq!(
        report["data"][0],
        serde_json::json!({
            "kind": "finding",
            "plugin": "tasks",
            "code": "tasks::task::late",
            "path": "/tasks/a",
            "says": "late\u{1b}[2K\nok /tasks/a",
            "hint": "close it\u{202e}",
        })
    );
    assert_eq!(report["summary"]["findings"], 1);
}

#[test]
fn check_lists_a_plugin_check_that_failed_with_its_code_and_manifest_and_exits_1() {
    let (board, data) = installed();
    install(&data, "tasks", "#!/bin/sh\nexit 3\n");
    data.write("plugins/tasks/plugin.json", Item::File(&checking()));
    let report = json(&call(&board, &data, &["--json", "plugin", "findings"], ""));
    let manifest = data.workdir().join("plugins/tasks/plugin.json");
    assert_eq!(report["data"][0]["kind"], "finding", "{report}");
    assert_eq!(
        report["data"][0]["code"], "board::plugin::failed",
        "{report}"
    );
    assert_eq!(report["data"][0]["path"], manifest.display().to_string());
    assert_eq!(report["summary"]["plugins_failed"], 1, "{report}");
    let output = call(&board, &data, &["plugin", "findings"], "");
    assert_eq!(output.code, 1);
}
