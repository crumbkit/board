//! `board <plugin> <capability>`, and `board <alias> <capability>`, run
//! what `board call <plugin>.<capability>` runs (docs/plugins.md, Plugin
//! commands).

use std::ffi::OsString;
use std::path::Path;

use board_model::BINARY_NAME;
use board_scenario::seed::mount_of;

use super::plugins::RESULT;
use super::*;

/// A manifest of `name` with the alias `alias`, or none when it is empty,
/// whose capability `due` takes the flag `--before`.
fn manifest(name: &str, alias: &str) -> String {
    let mut manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "version": "0.1.0",
        "description": "Open tasks.",
        "alias": alias,
        "run": ["./run"],
        "capabilities": [{
            "name": "due",
            "description": "Open tasks due before a date.",
            "inputSchema": {"type": "object", "properties": {
                "before": {"type": "string"}
            }, "additionalProperties": false},
            "outputSchema": {"type": "object"}
        }]
    });
    if alias.is_empty() {
        manifest.as_object_mut().unwrap().remove("alias");
    }
    manifest.to_string()
}

/// A board enabling `enabled`, and a plugins directory holding tasks with
/// the alias `alias`. The plugin saves its request and `BOARD_PLUGIN`
/// beside its manifest.
fn aliased(enabled: &[&str], alias: &str) -> (Scenario, Scenario) {
    let board = Scenario::new();
    let config = json!({"$type": "board/config/v1", "plugins": enabled});
    board.write(".board/board.json", Item::File(&config.to_string()));
    let data = Scenario::new();
    install(&data, "tasks", alias);
    (board, data)
}

fn install(data: &Scenario, name: &str, alias: &str) {
    let directory = data.workdir().join("plugins").join(name);
    let script = format!(
        "#!/bin/sh\ncat > '{0}/request'\nprintf '%s' \"$BOARD_PLUGIN\" > '{0}/plugin'\nprintf '%s' '{RESULT}'\n",
        directory.display()
    );
    data.write(
        &format!("plugins/{name}/plugin.json"),
        Item::File(&manifest(name, alias)),
    )
    .write(&format!("plugins/{name}/run"), Item::Executable(&script));
}

fn run_in(board: &Scenario, data: &Scenario, arguments: &[&str]) -> Output {
    let plugins = data.workdir().join("plugins");
    board_full(board.workdir(), None, Some(&plugins), arguments, b"")
}

/// The request the plugin was sent and the `BOARD_PLUGIN` it saw, which
/// the read removes, so the next call writes them afresh.
fn taken(data: &Scenario) -> Option<(Value, String)> {
    taken_by(data, "tasks")
}

/// [`taken`] for the plugin `name`.
fn taken_by(data: &Scenario, name: &str) -> Option<(Value, String)> {
    let directory = data.workdir().join("plugins").join(name);
    let request = std::fs::read(directory.join("request")).ok()?;
    let plugin = std::fs::read_to_string(directory.join("plugin")).ok()?;
    data.write(&format!("plugins/{name}/request"), Item::Deleted);
    Some((serde_json::from_slice(&request).unwrap(), plugin))
}

fn code(output: &Output) -> Value {
    json(output)["code"].clone()
}

#[test]
fn an_alias_runs_what_board_call_runs_with_the_same_input_output_and_exit_code() {
    let (board, data) = aliased(&["tasks"], "tk");
    let lines: [(&[&str], &[&str]); 3] = [
        (
            &["tk", "due", "--before", "2026-10-05"],
            &["call", "tasks.due", "--before", "2026-10-05"],
        ),
        (
            &["--json", "tk", "due", "--before", "x"],
            &["--json", "call", "tasks.due", "--before", "x"],
        ),
        (
            &["tk", "due", "--after", "x"],
            &["call", "tasks.due", "--after", "x"],
        ),
    ];
    for (alias, call) in lines {
        let through_alias = run_in(&board, &data, alias);
        let sent_through_alias = taken(&data);
        let through_call = run_in(&board, &data, call);
        assert_eq!(
            text(&through_alias.stdout),
            text(&through_call.stdout),
            "{alias:?}"
        );
        assert_eq!(
            text(&through_alias.stderr),
            text(&through_call.stderr),
            "{alias:?}"
        );
        assert_eq!(through_alias.code, through_call.code, "{alias:?}");
        assert_eq!(sent_through_alias, taken(&data), "{alias:?}");
    }
    let output = run_in(&board, &data, &["tk", "due", "--before", "2026-10-05"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let (request, plugin) = taken(&data).unwrap();
    assert_eq!(request["input"], json!({"before": "2026-10-05"}));
    assert_eq!(plugin, "tasks");
}

#[test]
fn an_alias_of_a_plugin_the_board_does_not_enable_is_refused_and_one_it_enables_runs() {
    for (enabled, expected) in [(&[][..], 2), (&["tasks"][..], 0)] {
        let (board, data) = aliased(enabled, "tk");
        let output = run_in(&board, &data, &["--json", "tk", "due"]);
        assert_eq!(output.code, expected, "{enabled:?}");
        if expected == 2 {
            assert_eq!(code(&output), "board::cli::usage");
            assert_eq!(taken(&data), None);
        }
    }
}

#[test]
fn a_built_in_command_wins_over_an_alias_of_the_same_word() {
    for (alias, word) in [("ls", "ls"), ("tk", "tk")] {
        let (board, data) = aliased(&["tasks"], alias);
        let output = run_in(&board, &data, &[word, "due"]);
        assert_eq!(taken(&data).is_some(), alias == "tk", "{alias}");
        if alias == "ls" {
            assert_eq!(output.code, 1, "ls of /due finds nothing");
        }
    }
}

#[test]
fn an_alias_named_cat_runs_its_plugin_and_without_it_cat_runs_get() {
    for enabled in [&["tasks"][..], &[][..]] {
        let (board, data) = aliased(enabled, "cat");
        let output = run_in(&board, &data, &["--json", "cat", "due"]);
        assert_eq!(taken(&data).is_some(), !enabled.is_empty(), "{enabled:?}");
        if enabled.is_empty() {
            let got = run_in(&board, &data, &["--json", "get", "due"]);
            assert_ne!(got.code, 2, "{}", text(&got.stderr));
            assert_eq!(
                (output.code, text(&output.stdout)),
                (got.code, text(&got.stdout))
            );
        } else {
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
        }
    }
}

#[test]
fn an_alias_two_enabled_plugins_share_is_refused_and_one_alone_runs() {
    for (enabled, shared) in [(&["tasks", "todo"][..], true), (&["tasks"][..], false)] {
        let (board, data) = aliased(enabled, "tk");
        install(&data, "todo", "tk");
        let output = run_in(&board, &data, &["--json", "tk", "due"]);
        if !shared {
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            continue;
        }
        assert_eq!(output.code, 1);
        assert_eq!(code(&output), "board::plugin::alias_conflict");
        assert_eq!(
            json(&output)["message"],
            "the alias tk is declared by both the tasks and todo plugins, which the board enables"
        );
        let hint = json(&output)["recovery"]["text"].clone();
        let hint = hint
            .as_str()
            .map_or_else(|| json(&output)["hint"].to_string(), str::to_owned);
        assert!(hint.contains("run `board call tasks.due`"), "{hint}");
        assert_eq!(taken(&data), None);
        let call = run_in(&board, &data, &["--json", "call", "tasks.due"]);
        assert_eq!(
            call.code,
            0,
            "board call still runs: {}",
            text(&call.stderr)
        );
    }
}

#[test]
fn a_flag_before_the_capability_is_refused_saying_where_the_capability_goes_and_after_it_runs() {
    let (board, data) = aliased(&["tasks"], "tk");
    let output = run_in(&board, &data, &["tk", "--json", "due"]);
    assert_eq!(output.code, 2);
    assert_eq!(
        json(&output)["message"],
        "board tk takes the capability right after tk, as in board tk <capability> [flags], and was given --json in its place"
    );
    assert_eq!(taken(&data), None);
    let twin = run_in(&board, &data, &["tk", "due", "--json"]);
    assert_eq!(twin.code, 0, "{}", text(&twin.stderr));
    let bare = run_in(&board, &data, &["--json", "tk"]);
    assert_eq!(bare.code, 2);
    assert_eq!(code(&bare), "board::cli::usage");
}

#[test]
fn a_mounted_boards_plugins_provide_no_alias_and_the_board_board_runs_as_does() {
    for (enabled, runs) in [(&[][..], false), (&["tasks"][..], true)] {
        let mounted = Scenario::new();
        let config = json!({"$type": "board/config/v1", "plugins": ["tasks"]}).to_string();
        let pinned = mounted.commit(&[(".board/board.json", config.as_str())]);
        let (board, data) = aliased(enabled, "tk");
        let repo = mounted.workdir().to_str().unwrap();
        board.write("vendor/m.json", Item::File(&mount_of(repo, pinned)));
        let mounted_config = board_full(
            board.workdir(),
            None,
            None,
            &["get", "/vendor/m/.board/board"],
            b"",
        );
        assert!(
            text(&mounted_config.stdout).contains("tasks"),
            "the mount holds a board enabling tasks"
        );
        let output = run_in(&board, &data, &["--json", "tk", "due"]);
        assert_eq!(output.code, if runs { 0 } else { 2 }, "{enabled:?}");
        assert_eq!(taken(&data).is_some(), runs, "{enabled:?}");
    }
}

/// Runs `board` in `start` with plugins from `data` and `xdg`'s known
/// boards file.
fn run_known(start: &Path, data: &Scenario, xdg: &Scenario, arguments: &[&str]) -> Output {
    let context = Context {
        start: start.to_path_buf(),
        home: None,
        cache: None,
        plugins: Some(data.workdir().join("plugins")),
        boards: Some(xdg.workdir().join("board/config.json")),
        signer: None,
        allowed_signers: None,
        attention_allowed_signers: None,
        signed_rounds: None,
        environment: board_plugin::Environment {
            path: Some("/usr/bin:/bin".into()),
            ..board_plugin::Environment::default()
        },
        complete: None,
        terminal: false,
        browser: None,
        binary: None,
        cursor: None,
        built_in: board_ops::BuiltIn::default(),
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &b""[..], &mut Ran::default())
}

#[test]
fn dash_c_and_personal_lead_an_alias_to_the_board_that_enables_it() {
    let (board, data) = aliased(&["tasks"], "tk");
    let xdg = Scenario::new();
    let known = json!({"personal": board.path()}).to_string();
    xdg.write("board/config.json", Item::File(&known));
    let outside = tempfile::tempdir().unwrap();
    let path = board.path();
    let lines: [&[&str]; 3] = [
        &["-C", &path, "tk", "due"],
        &["--personal", "tk", "due"],
        &["tk", "due"],
    ];
    for line in lines {
        let output = run_known(outside.path(), &data, &xdg, line);
        let led = line.len() > 2;
        assert_eq!(
            output.code,
            if led { 0 } else { 2 },
            "{line:?}: {}",
            text(&output.stderr)
        );
        assert_eq!(taken(&data).is_some(), led, "{line:?}");
    }
}

#[test]
fn help_names_an_enabled_plugin_and_its_words_help_lists_its_capabilities() {
    let line = "Plugins: tasks; `board <plugin> -h` lists one's capabilities.";
    for (enabled, listed) in [(&[][..], false), (&["tasks"][..], true)] {
        let (board, data) = aliased(enabled, "tk");
        let output = run_in(&board, &data, &["-h"]);
        assert_eq!(output.code, 0);
        assert_eq!(text(&output.stdout).contains(line), listed, "{enabled:?}");
        let bare = run_in(&board, &data, &[]);
        let printed = format!("{}{}", text(&bare.stdout), text(&bare.stderr));
        assert_eq!(
            printed.contains(line),
            listed,
            "bare board, {enabled:?}: {printed}"
        );
    }
    let (board, data) = aliased(&["tasks"], "tk");
    let output = run_in(&board, &data, &["tk", "-h"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let help = text(&output.stdout);
    assert!(
        help.contains("due  Open tasks due before a date."),
        "{help}"
    );
}

#[test]
fn help_names_six_plugins_and_counts_the_rest() {
    let names = ["a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8"];
    for (enabled, line) in [
        (&names[..], "Plugins: a1, a2, a3, a4, a5, a6 and 2 more;"),
        (&names[..6], "Plugins: a1, a2, a3, a4, a5, a6;"),
    ] {
        let (board, data) = aliased(enabled, "");
        for name in names {
            install(&data, name, "");
        }
        let help = text(&run_in(&board, &data, &["-h"]).stdout);
        assert!(help.contains(line), "{enabled:?}: {help}");
        assert!(
            !help.contains("  a1 "),
            "the plugins are not listed one per line: {help}"
        );
    }
}

#[test]
fn enable_refuses_an_alias_that_is_a_built_in_command_and_admits_another_word() {
    for (alias, refused) in [("get", true), ("tk", false)] {
        let (board, data) = aliased(&[], alias);
        board.write(
            ".git/config",
            Item::Appended("[user]\n\tname = T\n\temail = t@example.com\n"),
        );
        let output = run_in(&board, &data, &["--json", "plugin", "enable", "tasks"]);
        if refused {
            assert_eq!(output.code, 1);
            assert_eq!(code(&output), "board::plugin::alias_conflict");
            let message = json(&output)["message"].to_string();
            assert!(
                message.starts_with("\"the tasks plugin's alias get, set in "),
                "{message}"
            );
            assert!(
                message.ends_with(", is also Board's built-in command get\""),
                "{message}"
            );
        } else {
            assert_eq!(output.code, 0, "{}", text(&output.stdout));
        }
    }
}

#[test]
fn a_plugins_name_runs_what_board_call_runs_and_a_plugin_the_board_does_not_enable_is_refused() {
    for (enabled, expected) in [(&["tasks"][..], 0), (&[][..], 2)] {
        let (board, data) = aliased(enabled, "");
        let output = run_in(&board, &data, &["--json", "tasks", "due", "--before", "x"]);
        assert_eq!(
            output.code,
            expected,
            "{enabled:?}: {}",
            text(&output.stderr)
        );
        if expected == 2 {
            assert_eq!(code(&output), "board::cli::usage");
            assert_eq!(taken(&data), None);
            continue;
        }
        let through_name = taken(&data);
        let call = run_in(
            &board,
            &data,
            &["--json", "call", "tasks.due", "--before", "x"],
        );
        assert_eq!(text(&output.stdout), text(&call.stdout));
        assert_eq!(through_name, taken(&data));
        assert_eq!(through_name.unwrap().0["input"], json!({"before": "x"}));
    }
}

#[test]
fn a_plugin_runs_by_its_name_when_a_built_in_command_follows_it() {
    let (board, data) = aliased(&["tasks"], "");
    for word in ["check", "get", "mount"] {
        let output = run_in(&board, &data, &["--json", "tasks", word]);
        let call = run_in(&board, &data, &["--json", "call", &format!("tasks.{word}")]);
        assert_eq!(output.code, call.code, "{word}");
        assert_eq!(text(&output.stdout), text(&call.stdout), "{word}");
        assert_eq!(code(&output), "board::plugin::no_capability", "{word}");
    }
    let output = run_in(&board, &data, &["tasks", "due"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
}

#[test]
fn a_plugin_named_like_a_built_in_command_runs_only_through_board_call() {
    for (name, built_in) in [("ls", true), ("todo", false)] {
        let (board, data) = aliased(&[name], "");
        install(&data, name, "");
        let output = run_in(&board, &data, &[name, "due"]);
        assert_eq!(taken_by(&data, name).is_some(), !built_in, "{name}");
        if built_in {
            let listed = run_in(&board, &data, &["--json", name, "due"]);
            assert_eq!(output.code, 1, "ls of /due finds nothing");
            assert_eq!(code(&listed), "board::path::not_found");
        }
        let call = run_in(&board, &data, &["call", &format!("{name}.due")]);
        assert_eq!(call.code, 0, "{name}: {}", text(&call.stderr));
        assert!(taken_by(&data, name).is_some(), "{name}");
    }
}

#[test]
fn a_plugins_name_wins_over_another_plugins_alias_of_the_same_word() {
    for (enabled, runs) in [(&["tasks", "tk"][..], "tk"), (&["tasks"][..], "tasks")] {
        let (board, data) = aliased(enabled, "tk");
        install(&data, "tk", "");
        let output = run_in(&board, &data, &["tk", "due"]);
        assert_eq!(output.code, 0, "{enabled:?}: {}", text(&output.stderr));
        let (_, plugin) = taken_by(&data, runs).unwrap();
        assert_eq!(plugin, runs, "{enabled:?}");
    }
}

#[test]
fn a_plugin_with_an_alias_runs_by_both_words_and_one_whose_alias_is_its_name_has_help() {
    for alias in ["tk", "tasks"] {
        let (board, data) = aliased(&["tasks"], alias);
        for word in ["tasks", alias] {
            let output = run_in(&board, &data, &[word, "due"]);
            assert_eq!(output.code, 0, "{word}: {}", text(&output.stderr));
            assert!(taken(&data).is_some(), "{word}");
            let help = run_in(&board, &data, &[word, "-h"]);
            assert_eq!(help.code, 0, "{word}: {}", text(&help.stderr));
            assert!(text(&help.stdout).contains("due  Open tasks due before a date."));
        }
        let help = run_in(&board, &data, &["-h"]);
        assert_eq!(help.code, 0, "{alias}: {}", text(&help.stderr));
        assert!(text(&help.stdout).contains("Plugins: tasks;"), "{alias}");
    }
}

#[test]
fn a_plugin_named_help_never_takes_board_help() {
    for (name, runs) in [("help", false), ("todo", true)] {
        let (board, data) = aliased(&[name], "");
        install(&data, name, "");
        let output = run_in(&board, &data, &[name, "due"]);
        assert_eq!(taken_by(&data, name).is_some(), runs, "{name}");
        if !runs {
            let refused = run_in(&board, &data, &["--json", name, "due"]);
            assert_eq!(output.code, 2, "board help due asks for a topic");
            assert_eq!(code(&refused), "board::cli::usage");
        }
    }
}

#[test]
fn enable_refuses_an_alias_that_is_another_enabled_plugins_name_and_admits_another_word() {
    for (alias, refused) in [("todo", true), ("tk", false)] {
        let (board, data) = aliased(&["todo"], alias);
        install(&data, "todo", "");
        board.write(
            ".git/config",
            Item::Appended("[user]\n\tname = T\n\temail = t@example.com\n"),
        );
        let output = run_in(&board, &data, &["--json", "plugin", "enable", "tasks"]);
        if refused {
            assert_eq!(output.code, 1);
            assert_eq!(code(&output), "board::plugin::alias_conflict");
            let message = json(&output)["message"].to_string();
            assert!(
                message
                    .ends_with(", is also the name of the todo plugin, which the board enables\""),
                "{message}"
            );
        } else {
            assert_eq!(output.code, 0, "{}", text(&output.stdout));
        }
    }
}

/// A board enabling `enabled`, and a plugins directory holding tasks,
/// formerly chores.
fn renamed(enabled: &[&str]) -> (Scenario, Scenario) {
    let (board, data) = aliased(enabled, "");
    let mut manifest: Value = serde_json::from_str(&manifest("tasks", "")).unwrap();
    manifest["former_names"] = json!(["chores"]);
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&manifest.to_string()),
    );
    (board, data)
}

/// The `board::plugin::former_name` warnings `output` printed.
fn former(output: &Output) -> Vec<String> {
    (text(&output.stderr).lines())
        .filter_map(|line| line.strip_prefix("warning: board::plugin::former_name: "))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_former_name_runs_the_renamed_plugin_through_call_and_its_word_and_warns() {
    let (board, data) = renamed(&["tasks"]);
    let called = "chores is the former name of the tasks plugin; call it as `board call tasks.due`";
    for words in [&["call", "chores.due"][..], &["chores", "due"]] {
        let output = run_in(&board, &data, words);
        assert_eq!(output.code, 0, "{words:?}: {}", text(&output.stderr));
        assert_eq!(former(&output), [called], "{words:?}");
        assert!(taken(&data).is_some(), "{words:?}");
    }
    let output = run_in(&board, &data, &["tasks", "due"]);
    assert_eq!((output.code, former(&output)), (0, Vec::new()));
}

#[test]
fn a_board_enabling_a_former_name_runs_the_renamed_plugin_and_warns_and_one_enabling_its_name_does_not()
 {
    let enabled_by = "the board's .board/board.json enables chores, the former name of the tasks plugin; `board plugin enable tasks` writes its name in place of chores";
    let (board, data) = renamed(&["chores"]);
    let output = run_in(&board, &data, &["tasks", "due"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(former(&output), [enabled_by]);
    let listed = run_in(&board, &data, &["--json", "plugin", "list"]);
    assert_eq!(listed.code, 0, "{}", text(&listed.stdout));
    let (board, data) = renamed(&["tasks"]);
    let output = run_in(&board, &data, &["tasks", "due"]);
    assert_eq!((output.code, former(&output)), (0, Vec::new()));
}

/// A manifest of `name` offering each of `capabilities`, each of which
/// takes the flag `--path`.
fn offering(name: &str, capabilities: &[&str]) -> String {
    let capabilities: Vec<Value> = (capabilities.iter())
        .map(|capability| {
            json!({
                "name": capability,
                "description": "Read one change.",
                "inputSchema": {"type": "object", "properties": {
                    "path": {"type": "string"}
                }, "additionalProperties": false},
                "outputSchema": {"type": "object"}
            })
        })
        .collect();
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "version": "0.1.0",
        "description": "A plugin a guessed word reaches.",
        "run": ["./run"],
        "capabilities": capabilities
    })
    .to_string()
}

/// A board enabling each of `plugins`, and a plugins directory holding
/// each, offering its capabilities.
fn offered(plugins: &[(&str, &[&str])]) -> (Scenario, Scenario) {
    let names: Vec<&str> = plugins.iter().map(|(name, _)| *name).collect();
    let (board, data) = aliased(&names, "");
    for (name, capabilities) in plugins {
        install(&data, name, "");
        data.write(
            &format!("plugins/{name}/plugin.json"),
            Item::File(&offering(name, capabilities)),
        );
    }
    (board, data)
}

#[test]
fn a_guessed_plugin_word_runs_the_capability_it_means_and_notes_what_ran() {
    let (board, data) = offered(&[
        ("changes", &["next", "open"]),
        ("tasks", &["available"]),
        ("plans", &["open"]),
        ("evals", &["open"]),
    ]);
    for &(plugin, word, target) in crate::guessed::CAPABILITIES {
        let lines: [(&[&str], &[&str], String); 2] = [
            (
                &["--json", plugin, word, "--path", "/changes/x"],
                &["--json", plugin, target, "--path", "/changes/x"],
                format!("note: board {plugin} {word} is board {plugin} {target}\n"),
            ),
            (
                &[
                    "--json",
                    "call",
                    &format!("{plugin}.{word}"),
                    "--path",
                    "/changes/x",
                ],
                &[
                    "--json",
                    "call",
                    &format!("{plugin}.{target}"),
                    "--path",
                    "/changes/x",
                ],
                format!("note: board call {plugin}.{word} is board call {plugin}.{target}\n"),
            ),
        ];
        for (guessed, meant, note) in lines {
            let through_guess = run_in(&board, &data, guessed);
            let sent = taken_by(&data, plugin);
            let through_meant = run_in(&board, &data, meant);
            assert_eq!(
                through_guess.code,
                0,
                "{guessed:?}: {}",
                text(&through_guess.stderr)
            );
            assert_eq!(through_guess.code, through_meant.code, "{guessed:?}");
            assert_eq!(
                text(&through_guess.stdout),
                text(&through_meant.stdout),
                "{guessed:?}"
            );
            assert_eq!(
                text(&through_guess.stderr),
                format!("{note}{}", text(&through_meant.stderr)),
                "{guessed:?}"
            );
            let (request, _) = sent.clone().unwrap();
            assert_eq!(request["capability"], target, "{guessed:?}");
            assert_eq!(
                request["input"],
                json!({"path": "/changes/x"}),
                "{guessed:?}"
            );
            assert_eq!(sent, taken_by(&data, plugin), "{guessed:?}");
        }
    }
}

#[test]
fn a_plugin_that_offers_a_guessed_word_runs_its_own_and_one_lacking_the_target_is_refused() {
    let (board, data) = offered(&[("changes", &["show", "next"]), ("tasks", &["due"])]);
    for words in [&["changes", "show"][..], &["call", "changes.show"]] {
        let output = run_in(&board, &data, words);
        assert_eq!(output.code, 0, "{words:?}: {}", text(&output.stderr));
        assert!(!text(&output.stderr).contains("note:"), "{words:?}");
        let (request, _) = taken_by(&data, "changes").unwrap();
        assert_eq!(request["capability"], "show", "{words:?}");
    }
    for words in [
        &["--json", "tasks", "list"][..],
        &["--json", "call", "tasks.list"],
    ] {
        let output = run_in(&board, &data, words);
        assert_eq!(code(&output), "board::plugin::no_capability", "{words:?}");
        assert!(!text(&output.stderr).contains("note:"), "{words:?}");
        assert_eq!(taken_by(&data, "tasks"), None, "{words:?}");
    }
}

#[test]
fn runs_run_and_runs_record_are_refused_with_a_hint_that_names_board_put_new() {
    let (board, data) = offered(&[("runs", &["latest"])]);
    for word in ["run", "record"] {
        for words in [
            vec!["--json", "runs", word],
            vec!["--json", "call", &*format!("runs.{word}")],
        ] {
            let output = run_in(&board, &data, &words);
            assert_eq!(code(&output), "board::plugin::no_capability", "{words:?}");
            let hint = json(&output)["recovery"]["text"].to_string();
            assert!(
                hint.contains("board put --new --var suite=<name>"),
                "{hint}"
            );
            assert!(hint.contains("board changes attach"), "{hint}");
        }
    }
}

#[test]
fn a_mapped_word_that_is_no_call_target_is_sent_as_given() {
    let (board, data) = offered(&[("plans", &["open"])]);
    install(&data, "jot", "");
    let jot = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "jot",
        "version": "0.1.0",
        "description": "Notes.",
        "run": ["./run"],
        "capabilities": [{
            "name": "add",
            "description": "Add a note.",
            "inputSchema": {"type": "object", "properties": {
                "title": {"type": "string"},
                "text": {"type": "string"}
            }, "additionalProperties": false},
            "outputSchema": {"type": "object"}
        }]
    });
    data.write("plugins/jot/plugin.json", Item::File(&jot.to_string()));
    let config = json!({"$type": "board/config/v1", "plugins": ["plans", "jot"]});
    board.write(".board/board.json", Item::File(&config.to_string()));
    let words = [
        "--json",
        "jot",
        "add",
        "--title",
        "call",
        "--text",
        "plans.list",
    ];
    let output = run_in(&board, &data, &words);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert!(
        !text(&output.stderr).contains("note:"),
        "{}",
        text(&output.stderr)
    );
    let (request, _) = taken_by(&data, "jot").unwrap();
    assert_eq!(
        request["input"],
        json!({"title": "call", "text": "plans.list"})
    );
    let words = [
        "--json",
        "call",
        "jot.add",
        "--title",
        "t",
        "--",
        "call",
        "plans.list",
    ];
    let output = run_in(&board, &data, &words);
    assert!(
        !text(&output.stderr).contains("note:"),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(taken_by(&data, "plans"), None);
}

#[cfg(all(
    feature = "changes",
    feature = "tasks",
    feature = "plans",
    feature = "evals"
))]
#[test]
fn each_mapped_word_reaches_a_capability_the_shipped_plugin_offers_and_the_word_is_none() {
    let built_in = board_plugins::BUILT_IN;
    for &(plugin, word, target) in crate::guessed::CAPABILITIES {
        let manifest = (built_in.0.iter().map(|built| built.manifest()))
            .find(|manifest| manifest.name.as_str() == plugin)
            .unwrap_or_else(|| panic!("{plugin} is built in"));
        let offers = |name: &str| {
            (manifest.capabilities.iter()).any(|offered| offered.name.as_str() == name)
        };
        assert!(offers(target), "{plugin} offers {target}");
        assert!(!offers(word), "{plugin} does not offer {word}");
        let line: Vec<OsString> = [BINARY_NAME, "call", &format!("{plugin}.{word}")]
            .map(OsString::from)
            .to_vec();
        let called = crate::guessed::called(&line, built_in, None).unwrap();
        let meant: Vec<OsString> = [BINARY_NAME, "call", &format!("{plugin}.{target}")]
            .map(OsString::from)
            .to_vec();
        assert_eq!(called.line, meant, "{plugin} {word}");
    }
}
