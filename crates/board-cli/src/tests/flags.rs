//! `board call <plugin>.<capability>` takes the capability's top-level
//! string, integer, number and boolean input properties as flags, and each
//! array of strings as a flag that may be repeated.

use super::plugins::{RESULT, installed};
use super::*;

/// A manifest whose capability takes six flag properties, two of them
/// boolean, and one that cannot be a flag.
const FLAGGED: &str = r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "tasks",
  "version": "0.1.0",
  "description": "Open tasks.",
  "run": ["./run"],
  "capabilities": [{
    "name": "due",
    "description": "Open tasks due before a date.",
    "inputSchema": {"type": "object", "properties": {
      "before": {"type": "string", "description": "The date the tasks are due before."},
      "limit": {"type": "integer"},
      "ratio": {"type": "number"},
      "open": {"type": "boolean"},
      "keep-late": {"type": "boolean", "default": true, "description": "Keep the late tasks."},
      "tags": {"type": "array"}
    }},
    "outputSchema": {"type": "object"}
  }]
}"#;

/// A board enabling tasks, with tasks installed offering `due` with
/// `FLAGGED`'s input. The plugin saves its request beside its manifest.
fn flagged() -> (Scenario, Scenario) {
    let (board, data) = installed();
    let saved = data.workdir().join("plugins/tasks/request");
    let script = format!(
        "#!/bin/sh\ncat > '{}'\nprintf '%s' '{RESULT}'\n",
        saved.display()
    );
    data.write("plugins/tasks/plugin.json", Item::File(FLAGGED))
        .write("plugins/tasks/run", Item::Executable(&script));
    (board, data)
}

fn call(board: &Scenario, data: &Scenario, arguments: &[&str], stdin: &str) -> Output {
    let plugins = data.workdir().join("plugins");
    board_full(
        board.workdir(),
        None,
        Some(&plugins),
        arguments,
        stdin.as_bytes(),
    )
}

/// The input the plugin was sent.
fn sent(data: &Scenario) -> Value {
    let request = std::fs::read(data.workdir().join("plugins/tasks/request")).unwrap();
    serde_json::from_slice::<Value>(&request).unwrap()["input"].clone()
}

fn code(output: &Output) -> Value {
    json(output)["code"].clone()
}

#[test]
fn flags_send_the_same_input_as_json_on_stdin() {
    let (board, data) = flagged();
    let flags = [
        "call",
        "tasks.due",
        "--before",
        "2026-10-05",
        "--limit",
        "3",
        "--ratio",
        "0.5",
        "--open",
        "true",
    ];
    assert_eq!(call(&board, &data, &flags, "").code, 0);
    let expected = json!({"before": "2026-10-05", "limit": 3, "ratio": 0.5, "open": true});
    assert_eq!(sent(&data), expected);
    let stdin = expected.to_string();
    assert_eq!(call(&board, &data, &["call", "tasks.due"], &stdin).code, 0);
    assert_eq!(sent(&data), expected);
}

#[test]
fn no_flags_and_nothing_on_stdin_send_an_empty_object() {
    let (board, data) = flagged();
    assert_eq!(call(&board, &data, &["call", "tasks.due"], "").code, 0);
    assert_eq!(sent(&data), json!({}));
    assert_eq!(
        call(&board, &data, &["call", "--capability", "due"], "").code,
        0
    );
    assert_eq!(sent(&data), json!({}));
}

#[test]
fn with_a_flag_and_no_stdin_flag_stdin_is_not_read() {
    let (board, data) = flagged();
    let arguments = ["call", "tasks.due", "--limit", "3"];
    let flags = call(&board, &data, &arguments, r#"{"before": "2026-10-05"}"#);
    assert_eq!(flags.code, 0, "{}", text(&flags.stderr));
    assert_eq!(sent(&data), json!({"limit": 3}));
    assert!(
        !text(&flags.stderr).contains("merged"),
        "{}",
        text(&flags.stderr)
    );
    let refused = call(&board, &data, &["--json", "call", "tasks.due"], "[]");
    assert_eq!(refused.code, 1);
    assert_eq!(code(&refused), "board::plugin::bad_input");
}

#[test]
fn a_flag_beside_stdin_given_with_the_stdin_flag_merges_with_it_and_the_flag_wins() {
    let (board, data) = flagged();
    let stdin = r#"{"before": "2026-10-05", "limit": 9, "tags": ["a"]}"#;
    for read in ["--stdin", "-"] {
        let arguments = ["call", "tasks.due", "--limit", "3", read];
        let merged = call(&board, &data, &arguments, stdin);
        assert_eq!(merged.code, 0, "{read}: {}", text(&merged.stderr));
        assert_eq!(
            sent(&data),
            json!({"before": "2026-10-05", "limit": 3, "tags": ["a"]}),
            "{read}"
        );
        assert!(
            text(&merged.stderr).contains(
                "note: Board merged stdin's fields before, limit and tags with the flag \
                 --limit; --limit replaced stdin's limit\n"
            ),
            "{read}: {}",
            text(&merged.stderr)
        );
    }
    let beside = call(
        &board,
        &data,
        &["call", "tasks.due", "--stdin", "--limit", "3", "--open"],
        r#"{"before": "2026-10-05"}"#,
    );
    assert_eq!(beside.code, 0, "{}", text(&beside.stderr));
    assert_eq!(
        sent(&data),
        json!({"before": "2026-10-05", "limit": 3, "open": true})
    );
    assert!(
        text(&beside.stderr).contains(
            "note: Board merged stdin's field before with the flags --limit and --open\n"
        ),
        "{}",
        text(&beside.stderr)
    );
    let empty = call(
        &board,
        &data,
        &["call", "tasks.due", "--limit", "3", "-"],
        "",
    );
    assert_eq!(empty.code, 0, "{}", text(&empty.stderr));
    assert_eq!(sent(&data), json!({"limit": 3}));
}

#[test]
fn a_capability_whose_every_property_is_a_flag_merges_stdin_given_with_the_stdin_flag() {
    let (board, data) = required(true);
    let flagged = call(
        &board,
        &data,
        &["call", "tasks.due", "--limit", "3", "--stdin"],
        r#"{"before": "2026-10-05"}"#,
    );
    assert_eq!(flagged.code, 0, "{}", text(&flagged.stderr));
    assert_eq!(sent(&data), json!({"before": "2026-10-05", "limit": 3}));
    let bare = call(
        &board,
        &data,
        &["call", "tasks.due", "--stdin"],
        r#"{"before": "2026-10-05", "limit": 4}"#,
    );
    assert_eq!(bare.code, 0, "{}", text(&bare.stderr));
    assert_eq!(sent(&data), json!({"before": "2026-10-05", "limit": 4}));
}

#[test]
fn stdin_given_with_the_stdin_flag_that_is_torn_or_not_an_object_is_bad_input_and_its_whole_twin_merges()
 {
    let (board, data) = flagged();
    let arguments = ["--json", "call", "tasks.due", "--limit", "3", "--stdin"];
    for stdin in [r#"{"before": "#, r#"["2026-10-05"]"#, "x"] {
        let refused = call(&board, &data, &arguments, stdin);
        assert_eq!(refused.code, 1, "{stdin}: {}", text(&refused.stderr));
        assert_eq!(code(&refused), "board::plugin::bad_input", "{stdin}");
        assert!(
            json(&refused)["message"]
                .as_str()
                .unwrap()
                .contains("--stdin"),
            "{stdin}: {}",
            json(&refused)
        );
    }
    let merged = call(&board, &data, &arguments, r#"{"before": "2026-10-05"}"#);
    assert_eq!(merged.code, 0, "{}", text(&merged.stderr));
    assert_eq!(sent(&data), json!({"before": "2026-10-05", "limit": 3}));
}

#[test]
fn a_flag_validation_refusal_hints_at_the_stdin_flag_when_stdin_is_no_terminal_and_reads_nothing() {
    let (board, data) = required(false);
    let arguments = || ["board", "call", "tasks.due", "--limit", "3"].map(OsString::from);
    let refused = run(
        arguments(),
        &context(&board, &data, false),
        &mut Unreadable,
        &mut Ran::default(),
    );
    assert_eq!(refused.error.as_deref(), Some("board::plugin::bad_input"));
    let hint = hint_of(&refused);
    let note = "Board did not read stdin, because a call given flags reads stdin only with \
                --stdin or -; add --stdin to merge a JSON object on stdin with the flags";
    assert!(starts(&hint, note), "{hint}");
    let terminal = run(
        arguments(),
        &context(&board, &data, true),
        &mut Unreadable,
        &mut Ran::default(),
    );
    assert_eq!(terminal.error.as_deref(), Some("board::plugin::bad_input"));
    assert!(
        !hint_of(&terminal).contains("--stdin"),
        "{}",
        hint_of(&terminal)
    );
}

#[test]
fn a_flag_whose_value_is_not_its_type_is_a_refused_command_line() {
    let (board, data) = flagged();
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--limit", "x"],
        "",
    );
    assert_eq!(refused.code, 2);
    assert_eq!(code(&refused), "board::cli::usage");
    let admitted = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--limit", "3"],
        "",
    );
    assert_eq!(admitted.code, 0);
}

#[test]
fn a_property_that_is_not_a_scalar_is_no_flag() {
    let (board, data) = flagged();
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--tags", "a"],
        "",
    );
    assert_eq!(refused.code, 2);
    assert_eq!(code(&refused), "board::cli::usage");
    let stdin = r#"{"tags": ["a"]}"#;
    assert_eq!(call(&board, &data, &["call", "tasks.due"], stdin).code, 0);
    assert_eq!(sent(&data), json!({"tags": ["a"]}));
}

#[test]
fn a_target_that_names_nothing_installed_keeps_boards_refusal() {
    let (board, data) = flagged();
    let nope = call(
        &board,
        &data,
        &["--json", "call", "nope.due", "--limit", "3"],
        "",
    );
    assert_eq!(code(&nope), "board::plugin::not_installed");
    let dew = call(&board, &data, &["call", "tasks.dew"], "{}");
    let stderr = String::from_utf8(dew.stderr).unwrap();
    assert!(
        stderr.contains("plugin tasks has no capability dew; it offers due"),
        "{stderr}"
    );
    let due = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--limit", "3"],
        "",
    );
    assert_eq!(due.code, 0);
}

#[test]
fn help_lists_the_flags_of_an_installed_capability_and_refuses_a_target_like_a_run() {
    let (board, data) = flagged();
    let help = call(&board, &data, &["call", "tasks.due", "-h"], "");
    assert_eq!(help.code, 0);
    let text = String::from_utf8(help.stdout).unwrap();
    for flag in ["--before", "--limit", "--ratio", "--open"] {
        assert!(text.contains(flag), "{flag} in {text}");
    }
    assert!(
        text.contains("The date the tasks are due before."),
        "{text}"
    );
    assert!(!text.contains("--tags"), "{text}");
    assert!(
        text.contains("Board reads stdin only when --stdin or - is given"),
        "{text}"
    );
    assert!(text.contains("--stdin"), "{text}");
    assert!(text.contains("go on stdin:\n  tags\n"), "{text}");
    let nope = call(&board, &data, &["--json", "call", "nope.due", "-h"], "");
    assert_eq!(code(&nope), "board::plugin::not_installed");
}

#[test]
fn a_bare_boolean_flag_sends_true_and_its_given_value_is_kept() {
    let (board, data) = flagged();
    let given = |arguments: &[&str]| {
        let output = call(
            &board,
            &data,
            &[&["call", "tasks.due"], arguments].concat(),
            "",
        );
        assert_eq!(output.code, 0, "{arguments:?}: {}", text(&output.stderr));
        sent(&data)
    };
    assert_eq!(given(&["--open"]), json!({"open": true}));
    assert_eq!(given(&["--open", "true"]), json!({"open": true}));
    assert_eq!(given(&["--open", "false"]), json!({"open": false}));
    assert_eq!(given(&["--open=true"]), json!({"open": true}));
    assert_eq!(given(&["--open=false"]), json!({"open": false}));
    assert_eq!(given(&["--keep-late"]), json!({"keep-late": true}));
    assert_eq!(
        given(&["--keep-late", "false"]),
        json!({"keep-late": false})
    );
    assert_eq!(
        given(&["--open", "--limit", "3"]),
        json!({"open": true, "limit": 3})
    );
    assert_eq!(
        given(&["--keep-late", "--open"]),
        json!({"keep-late": true, "open": true})
    );
}

#[test]
fn a_word_after_a_boolean_flag_that_is_no_boolean_is_a_refused_command_line() {
    let (board, data) = flagged();
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--open", "maybe"],
        "",
    );
    assert_eq!(refused.code, 2);
    assert_eq!(code(&refused), "board::cli::usage");
    let admitted = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--open", "false"],
        "",
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn a_bare_string_flag_is_still_a_refused_command_line() {
    let (board, data) = flagged();
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--before"],
        "",
    );
    assert_eq!(refused.code, 2);
    assert_eq!(code(&refused), "board::cli::usage");
    let admitted = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--before", "2026-10-05"],
        "",
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn help_shows_a_boolean_flags_value_as_optional_and_says_bare_means_true() {
    let (board, data) = flagged();
    let help = call(&board, &data, &["call", "tasks.due", "-h"], "");
    assert_eq!(help.code, 0);
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("--open [<true|false>]"), "{text}");
    assert!(
        text.contains("boolean; given bare, it means true."),
        "{text}"
    );
    assert!(text.contains("--keep-late [<true|false>]"), "{text}");
    assert!(
        text.contains(
            "Keep the late tasks; given bare, it means true, which is already the default; \
             give --keep-late false to turn it off."
        ),
        "{text}"
    );
    assert!(text.contains("--before <before>"), "{text}");
}

/// The context of a run in `board` with the plugins in `data`, and stdin a
/// terminal when `terminal` is true.
fn context(board: &Scenario, data: &Scenario, terminal: bool) -> Context {
    Context {
        start: board.workdir().to_path_buf(),
        home: None,
        cache: None,
        plugins: Some(data.workdir().join("plugins")),
        boards: None,
        signer: None,
        allowed_signers: None,
        attention_allowed_signers: None,
        signed_rounds: None,
        environment: board_plugin::Environment {
            path: Some("/usr/bin:/bin".into()),
            ..board_plugin::Environment::default()
        },
        complete: None,
        terminal,
        browser: None,
        binary: None,
        cursor: None,
        built_in: board_ops::BuiltIn::default(),
    }
}

#[test]
fn a_terminal_on_stdin_is_not_read() {
    let (board, data) = flagged();
    let context = |terminal| context(&board, &data, terminal);
    let arguments = || ["board", "call", "tasks.due"].map(OsString::from);
    let mut torn: &[u8] = b"{";
    let read = run(arguments(), &context(false), &mut torn, &mut Ran::default());
    assert_eq!(read.error.as_deref(), Some("board::plugin::bad_input"));
    let mut torn: &[u8] = b"{";
    let unread = run(arguments(), &context(true), &mut torn, &mut Ran::default());
    assert_eq!(unread.code, 0);
    assert_eq!(sent(&data), json!({}));
    let flagged = ["board", "call", "tasks.due", "--limit", "3"].map(OsString::from);
    let ran = run(
        flagged,
        &context(false),
        &mut Unreadable,
        &mut Ran::default(),
    );
    assert_eq!(ran.code, 0);
    assert_eq!(sent(&data), json!({"limit": 3}));
    let nope = ["board", "call", "nope.due", "--limit", "3"].map(OsString::from);
    let ran = run(nope, &context(false), &mut Unreadable, &mut Ran::default());
    assert_eq!(ran.error.as_deref(), Some("board::plugin::not_installed"));
}

/// A stdin that fails every read, as a pipe nobody closes cannot be read.
struct Unreadable;

impl std::io::Read for Unreadable {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("stdin was read"))
    }
}

#[test]
fn the_reserved_flags_are_the_long_flags_of_a_grafted_call() {
    let (_, data) = flagged();
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&FLAGGED.replace(r#""properties""#, r#""unused""#)),
    );
    let arguments = ["board", "call", "tasks.due"].map(OsString::from);
    let plugins = data.workdir().join("plugins");
    let grafted = crate::graft::find(&arguments, board_ops::BuiltIn::default(), Some(&plugins));
    assert!(grafted.is_some());
    let mut command = crate::graft::command(
        grafted.as_slice(),
        <crate::run::Cli as clap::CommandFactory>::command(),
    );
    command.build();
    let call = command.find_subcommand("call").unwrap();
    let leaf = call.find_subcommand("tasks.due").unwrap();
    let mut longs: Vec<&str> = call
        .get_arguments()
        .chain(leaf.get_arguments())
        .filter_map(clap::Arg::get_long)
        .collect();
    longs.sort_unstable();
    longs.dedup();
    let mut reserved = crate::graft::RESERVED_FLAGS.to_vec();
    reserved.sort_unstable();
    assert_eq!(longs, reserved);
}

#[test]
fn a_property_named_like_a_flag_of_call_goes_on_stdin() {
    let (board, data) = flagged();
    let manifest = FLAGGED.replace(r#""limit""#, r#""json""#);
    data.write("plugins/tasks/plugin.json", Item::File(&manifest));
    let flag = call(&board, &data, &["call", "tasks.due", "--json"], "");
    assert_eq!(flag.code, 0);
    assert_eq!(json(&flag)["data"]["output"], json!({"count": 2}));
    assert_eq!(sent(&data), json!({}));
    let stdin = r#"{"json": 3}"#;
    assert_eq!(call(&board, &data, &["call", "tasks.due"], stdin).code, 0);
    assert_eq!(sent(&data), json!({"json": 3}));
}

#[test]
fn a_property_whose_name_is_no_flag_name_goes_on_stdin() {
    let (board, data) = flagged();
    let manifest = FLAGGED
        .replace(r#""limit""#, r#""-x""#)
        .replace(r#""before""#, r#""by_2-a""#);
    data.write("plugins/tasks/plugin.json", Item::File(&manifest));
    let help = call(&board, &data, &["call", "tasks.due", "-h"], "");
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(!text.contains("---x"), "{text}");
    assert!(text.contains("--by_2-a"), "{text}");
    let stdin = r#"{"-x": 3}"#;
    assert_eq!(call(&board, &data, &["call", "tasks.due"], stdin).code, 0);
    assert_eq!(sent(&data), json!({"-x": 3}));
}

#[test]
fn a_number_flag_keeps_its_spelling_and_refuses_what_json_cannot_hold() {
    let (board, data) = flagged();
    let whole = ["call", "tasks.due", "--ratio", "3"];
    assert_eq!(call(&board, &data, &whole, "").code, 0);
    assert_eq!(sent(&data).to_string(), r#"{"ratio":3}"#);
    let nan = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--ratio", "nan"],
        "",
    );
    assert_eq!(nan.code, 2);
    assert_eq!(code(&nan), "board::cli::usage");
}

#[test]
fn a_negative_number_is_a_flag_value_and_a_hyphened_word_is_not() {
    let (board, data) = flagged();
    let negative = ["call", "tasks.due", "--limit", "-3", "--ratio", "-0.5"];
    assert_eq!(call(&board, &data, &negative, "").code, 0);
    assert_eq!(sent(&data), json!({"limit": -3, "ratio": -0.5}));
    let word = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--limit", "-x"],
        "",
    );
    assert_eq!(word.code, 2);
    assert_eq!(code(&word), "board::cli::usage");
}

#[test]
fn a_string_flag_takes_a_value_that_starts_with_a_hyphen() {
    let (board, data) = flagged();
    let item = ["call", "tasks.due", "--before", "- a line"];
    let ran = call(&board, &data, &item, "");
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    assert_eq!(sent(&data), json!({"before": "- a line"}));
    let word = ["call", "tasks.due", "--before", "-x", "--open"];
    let ran = call(&board, &data, &word, "");
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    assert_eq!(sent(&data), json!({"before": "-x", "open": true}));
}

/// The refusal of a command line whose `--before` has no value, after its
/// fields are checked: clap's own, which names the flag.
fn valueless(board: &Scenario, data: &Scenario, after: &[&str]) -> Value {
    let arguments = [&["--json", "call", "tasks.due"], after].concat();
    let refused = call(board, data, &arguments, "");
    let document = json(&refused);
    assert_eq!(refused.code, 2, "{after:?}: {document}");
    assert_eq!(
        document["code"], "board::cli::usage",
        "{after:?}: {document}"
    );
    assert_eq!(
        document["fields"]["argument"], "--before",
        "{after:?}: {document}"
    );
    document
}

#[test]
fn a_string_flag_followed_by_a_flag_or_the_separator_is_refused_naming_the_flag_without_a_value() {
    let (board, data) = flagged();
    for given in [
        &["--before", "--json"][..],
        &["--before", "--open"],
        &["--before", "-h"],
        &["--before", "--open=false"],
        &["--before", "--"],
        &["--before", "--", "--open"],
    ] {
        let document = valueless(&board, &data, given);
        let message = document["message"].as_str().unwrap();
        assert!(message.contains("--before"), "{given:?}: {message}");
    }
    // clap refuses `--json=true` itself, since --json takes no value, but
    // it is not sent as the value of --before.
    let given = ["--json", "call", "tasks.due", "--before", "--json=true"];
    let refused = call(&board, &data, &given, "");
    assert_eq!(refused.code, 2);
    assert_eq!(code(&refused), "board::cli::usage");
    // A word that only looks like a flag is a value.
    let tilted = ["call", "tasks.due", "--before", "--tilte"];
    assert_eq!(call(&board, &data, &tilted, "").code, 0);
    assert_eq!(sent(&data), json!({"before": "--tilte"}));
}

#[test]
fn a_value_attached_with_an_equals_sign_is_sent_even_when_it_spells_a_flag() {
    let (board, data) = flagged();
    let attached = ["call", "tasks.due", "--before=--json", "--open"];
    let ran = call(&board, &data, &attached, "");
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    assert_eq!(sent(&data), json!({"before": "--json", "open": true}));
}

#[test]
fn an_empty_string_flag_is_sent() {
    let (board, data) = flagged();
    let empty = ["call", "tasks.due", "--before", ""];
    assert_eq!(call(&board, &data, &empty, "").code, 0);
    assert_eq!(sent(&data), json!({"before": ""}));
}

#[test]
fn whitespace_on_stdin_is_no_input() {
    let (board, data) = flagged();
    assert_eq!(call(&board, &data, &["call", "tasks.due"], "\n").code, 0);
    assert_eq!(sent(&data), json!({}));
}

#[test]
fn the_target_is_the_first_word_after_call_that_names_one() {
    let (board, data) = flagged();
    // `count` is the value of `--fields`, so `tasks.due` is the target, and
    // `--limit` parses as its flag. The run then refuses `--fields`, which
    // `call` does not take, where a missed graft would refuse `--limit`.
    let arguments = [
        "--json",
        "call",
        "--fields",
        "count",
        "tasks.due",
        "--limit",
        "3",
    ];
    let output = call(&board, &data, &arguments, "");
    assert_eq!(json(&output)["fields"]["argument"], "--fields");
}

#[test]
fn a_flag_without_a_description_has_its_type_as_help_and_call_help_names_flags() {
    let (board, data) = flagged();
    let help = call(&board, &data, &["call", "tasks.due", "-h"], "");
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("integer"), "{text}");
    let group = call(&board, &data, &["call", "-h"], "");
    let text = String::from_utf8(group.stdout).unwrap();
    assert!(text.contains("board call tasks.available -h"), "{text}");
}

#[test]
fn updating_a_parsed_command_line_replaces_its_graft() {
    use clap::FromArgMatches as _;
    let (_, data) = flagged();
    let plugins = data.workdir().join("plugins");
    let matches = |words: &[&str]| {
        let arguments: Vec<OsString> = words.iter().map(OsString::from).collect();
        let grafted = crate::graft::find(&arguments, board_ops::BuiltIn::default(), Some(&plugins));
        crate::graft::command(
            grafted.as_slice(),
            <crate::run::Cli as clap::CommandFactory>::command(),
        )
        .get_matches_from(arguments)
    };
    let mut parsed = crate::graft::Parsed::from_arg_matches(&matches(&[
        "board",
        "call",
        "tasks.due",
        "--limit",
        "3",
    ]))
    .unwrap();
    assert!(parsed.grafted.is_some());
    parsed
        .update_from_arg_matches(&matches(&["board", "ls"]))
        .unwrap();
    assert!(parsed.grafted.is_none());
}

#[test]
fn a_target_like_word_before_call_is_not_the_target() {
    let (board, data) = flagged();
    let arguments = [
        "--json",
        "--fields",
        "a.b",
        "call",
        "tasks.due",
        "--limit",
        "3",
    ];
    let output = call(&board, &data, &arguments, "");
    assert_eq!(json(&output)["fields"]["argument"], "--fields");
}

/// The help of `tasks.due` when its input schema is `input`.
fn help_with(input: &Value) -> String {
    let (board, data) = flagged();
    let mut manifest: Value = serde_json::from_str(FLAGGED).unwrap();
    manifest["capabilities"][0]["inputSchema"] = input.clone();
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&manifest.to_string()),
    );
    let help = call(&board, &data, &["call", "tasks.due", "-h"], "");
    assert_eq!(help.code, 0, "{}", text(&help.stderr));
    text(&help.stdout)
}

#[test]
fn help_says_stdin_is_the_whole_input_only_when_the_schema_admits_properties_beyond_its_flags() {
    let before = json!({"before": {"type": "string"}});
    let open = help_with(&json!({"type": "object", "properties": before}));
    assert!(
        open.contains("Without a flag, Board reads the input as JSON on stdin"),
        "{open}"
    );
    assert!(!open.contains("Every input property is a flag"), "{open}");
    let closed = help_with(&json!({"type": "object", "properties": before,
        "additionalProperties": false}));
    assert!(
        closed.contains(
            "Every input property is a flag. Board reads stdin only when --stdin or - is \
             given, and then each flag replaces the field of the same name in the JSON object \
             on stdin."
        ),
        "{closed}"
    );
}

/// A board whose `tasks.due` requires `before` and `limit`, both flags, and
/// admits no other property when `closed`, so that Board never reads its
/// stdin.
fn required(closed: bool) -> (Scenario, Scenario) {
    let (board, data) = flagged();
    let mut manifest: Value = serde_json::from_str(FLAGGED).unwrap();
    let mut input = json!({"type": "object", "required": ["before", "limit"], "properties": {
        "before": {"type": "string"},
        "limit": {"type": "integer"}
    }});
    if closed {
        input["additionalProperties"] = json!(false);
    }
    manifest["capabilities"][0]["inputSchema"] = input;
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&manifest.to_string()),
    );
    (board, data)
}

/// Whether `hint` starts with `note`, which Board puts before its own hint
/// for bad input.
fn starts(hint: &str, note: &str) -> bool {
    hint.strip_prefix(note)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with("; "))
}

#[test]
fn bad_input_after_a_flag_says_board_did_not_read_stdin_and_its_twin_with_the_stdin_flag_reads_it()
{
    let (board, data) = required(false);
    let flagged = ["call", "tasks.due", "--limit", "3"];
    let refused = call(&board, &data, &flagged, r#"{"before": "2026-10-05"}"#);
    assert_eq!(refused.code, 1, "{}", text(&refused.stderr));
    assert_eq!(refused.error.as_deref(), Some("board::plugin::bad_input"));
    let note = "Board did not read stdin, because a call given flags reads stdin only with \
                --stdin or -; add --stdin to merge a JSON object on stdin with the flags";
    assert!(starts(&hint_of(&refused), note), "{}", hint_of(&refused));
    let read = [&flagged[..], &["--stdin"]].concat();
    let merged = call(&board, &data, &read, r#"{"before": "2026-10-05"}"#);
    assert_eq!(merged.code, 0, "{}", text(&merged.stderr));
    assert_eq!(sent(&data), json!({"before": "2026-10-05", "limit": 3}));
    let whole = [
        "call",
        "tasks.due",
        "--before",
        "2026-10-05",
        "--limit",
        "3",
    ];
    let admitted = call(&board, &data, &whole, "");
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
    assert_eq!(sent(&data), json!({"before": "2026-10-05", "limit": 3}));
}

#[test]
fn bad_input_of_a_capability_that_takes_only_flags_names_its_flags_and_the_stdin_flag() {
    let (board, data) = required(true);
    let stdin = r#"{"before": "2026-10-05", "limit": 3}"#;
    for arguments in [
        &["call", "tasks.due", "--limit", "3"][..],
        &["call", "tasks.due"][..],
    ] {
        let refused = call(&board, &data, arguments, stdin);
        assert_eq!(
            refused.error.as_deref(),
            Some("board::plugin::bad_input"),
            "{arguments:?}"
        );
        let note = "Board did not read stdin, because tasks.due takes every input as a flag \
                    and reads stdin only with --stdin or -; give the input as --before and \
                    --limit, or add --stdin to merge a JSON object on stdin with the flags";
        let hint = hint_of(&refused);
        assert!(starts(&hint, note), "{arguments:?}: {hint}");
        let printed = call(&board, &data, &[&["--json"], arguments].concat(), stdin);
        assert!(
            json_hint(&printed).starts_with("Board did not read stdin"),
            "{}",
            text(&printed.stdout)
        );
    }
    let whole = [
        "call",
        "tasks.due",
        "--before",
        "2026-10-05",
        "--limit",
        "3",
    ];
    let admitted = call(&board, &data, &whole, stdin);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

/// The recovery text of a refusal printed under `--json`.
fn json_hint(output: &Output) -> String {
    json(output)["recovery"]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// A manifest whose `add` takes a title, four string arrays, the first of
/// board paths, and an array of objects.
const ORDERED: &str = r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "tasks",
  "version": "0.1.0",
  "description": "Open tasks.",
  "run": ["./run"],
  "capabilities": [{
    "name": "add",
    "description": "Add a task.",
    "inputSchema": {"type": "object", "properties": {
      "title": {"type": "string"},
      "after": {"type": "array", "description": "The tasks it waits on.",
        "items": {"type": "string", "format": "board-path"}},
      "contexts": {"type": "array",
        "items": {"type": "string", "pattern": "^[a-z0-9]+(-[a-z0-9]+)*$"}},
      "kinds": {"type": "array", "items": {"type": "string", "enum": ["task", "project"]}},
      "labels": {"type": "array", "items": {"type": "string"}},
      "owed": {"type": "array", "items": {"type": "object"},
        "description": "The obligations the task leaves owed,\nwith why."}
    }},
    "outputSchema": {"type": "object"}
  }]
}"#;

/// A board enabling tasks, with tasks installed offering `add` with
/// `ORDERED`'s input and a `tasks` directory to run from.
fn ordered() -> (Scenario, Scenario) {
    let (board, data) = flagged();
    data.write("plugins/tasks/plugin.json", Item::File(ORDERED));
    board.write("tasks/a.md", Item::File("a"));
    (board, data)
}

/// The input `arguments` after `call tasks.add` send, run in `directory`
/// below the board.
fn added(board: &Scenario, data: &Scenario, directory: &str, arguments: &[&str]) -> Value {
    let plugins = data.workdir().join("plugins");
    let arguments = [&["call", "tasks.add"], arguments].concat();
    let output = board_full(
        &board.workdir().join(directory),
        None,
        Some(&plugins),
        &arguments,
        b"",
    );
    assert_eq!(output.code, 0, "{arguments:?}: {}", text(&output.stderr));
    sent(data)
}

#[test]
fn a_string_array_flag_given_twice_sends_both_values_in_order() {
    let (board, data) = ordered();
    let flags = [
        "--title",
        "t",
        "--after",
        "/tasks/a.md",
        "--after",
        "/tasks/b.md",
    ];
    assert_eq!(
        added(&board, &data, "", &flags),
        json!({"title": "t", "after": ["/tasks/a.md", "/tasks/b.md"]})
    );
    let once = ["--contexts", "errands", "--kinds", "project"];
    assert_eq!(
        added(&board, &data, "", &once),
        json!({"contexts": ["errands"], "kinds": ["project"]})
    );
}

#[test]
fn a_string_array_flag_takes_an_item_that_starts_with_a_hyphen_and_refuses_a_flag() {
    let (board, data) = ordered();
    let flags = ["--labels", "-x", "--labels", "- y", "--title", "t"];
    assert_eq!(
        added(&board, &data, "", &flags),
        json!({"labels": ["-x", "- y"], "title": "t"})
    );
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.add", "--labels", "--title", "t"],
        "",
    );
    assert_eq!(refused.code, 2);
    let document = json(&refused);
    assert_eq!(document["code"], "board::cli::usage", "{document}");
    assert_eq!(document["fields"]["argument"], "--labels", "{document}");
}

#[test]
fn a_relative_path_in_a_path_array_flag_is_read_from_the_current_directory() {
    let (board, data) = ordered();
    let flags = ["--after", "a.md", "--after", "./none", "--labels", "x.md"];
    assert_eq!(
        added(&board, &data, "tasks", &flags),
        json!({"after": ["/tasks/a.md", "/tasks/none"], "labels": ["x.md"]})
    );
}

#[test]
fn an_item_that_fails_its_schema_is_refused_as_bad_input_as_on_stdin() {
    let (board, data) = ordered();
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.add", "--contexts", "a.md"],
        "",
    );
    assert_eq!(refused.code, 1);
    assert_eq!(code(&refused), "board::plugin::bad_input");
    let stdin = json!({"contexts": ["a.md"]}).to_string();
    let piped = call(&board, &data, &["--json", "call", "tasks.add"], &stdin);
    assert_eq!(code(&piped), "board::plugin::bad_input");
}

#[test]
fn none_alone_sends_an_empty_array_and_beside_another_value_is_refused() {
    let (board, data) = ordered();
    assert_eq!(
        added(&board, &data, "tasks", &["--after", "none"]),
        json!({"after": []})
    );
    assert_eq!(
        added(&board, &data, "", &["--contexts", "none"]),
        json!({"contexts": []})
    );
    for arguments in [
        ["--after", "none", "--after", "/tasks/a.md"],
        ["--after", "/tasks/a.md", "--after", "none"],
    ] {
        let refused = call(
            &board,
            &data,
            &[&["--json", "call", "tasks.add"], &arguments[..]].concat(),
            "",
        );
        assert_eq!(refused.code, 2, "{arguments:?}");
        assert_eq!(code(&refused), "board::cli::usage", "{arguments:?}");
    }
}

#[test]
fn a_comma_in_a_path_array_flag_is_refused_with_a_hint_to_repeat_the_flag() {
    let (board, data) = ordered();
    let refused = call(
        &board,
        &data,
        &["call", "tasks.add", "--after", "/tasks/a.md,/tasks/b.md"],
        "",
    );
    assert_eq!(refused.code, 2);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("repeat --after for each path"), "{stderr}");
    assert_eq!(
        added(&board, &data, "", &["--labels", "a,b"]),
        json!({"labels": ["a,b"]})
    );
}

#[test]
fn an_array_of_objects_stays_on_stdin_and_help_says_how_to_give_a_string_array() {
    let (board, data) = ordered();
    let help = call(&board, &data, &["call", "tasks.add", "-h"], "");
    assert_eq!(help.code, 0, "{}", text(&help.stderr));
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(
        text.contains(
            "These properties go on stdin:\n  owed: The obligations the task leaves owed, with why."
        ),
        "{text}"
    );
    assert!(text.contains("--kinds <kinds>"), "{text}");
    assert!(!text.contains("--owed"), "{text}");
    assert!(
        text.contains(
            "The tasks it waits on; repeat the flag for each path, or give none alone for an \
             empty list; a path without a leading / is read from the current directory, so \
             give ./none for a path named none."
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "array; repeat the flag for each value, or give none alone for an empty list."
        ),
        "{text}"
    );
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.add", "--owed", "x"],
        "",
    );
    assert_eq!(code(&refused), "board::cli::usage");
}

#[test]
fn a_closed_schema_with_a_list_flag_still_reads_its_input_on_stdin_without_a_flag() {
    let (board, data) = ordered();
    let mut manifest: Value = serde_json::from_str(ORDERED).unwrap();
    let input = &mut manifest["capabilities"][0]["inputSchema"];
    input["additionalProperties"] = json!(false);
    input["properties"].as_object_mut().unwrap().remove("owed");
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&manifest.to_string()),
    );
    let stdin = json!({"title": "t", "after": ["/tasks/a.md"]}).to_string();
    let piped = call(&board, &data, &["call", "tasks.add"], &stdin);
    assert_eq!(piped.code, 0, "{}", text(&piped.stderr));
    assert_eq!(sent(&data), json!({"title": "t", "after": ["/tasks/a.md"]}));
    let help = text(&call(&board, &data, &["call", "tasks.add", "-h"], "").stdout);
    assert!(
        help.contains("Without a flag, Board reads the input as JSON on stdin"),
        "{help}"
    );
}

#[test]
fn a_flag_spelled_with_the_other_separator_sends_its_property_and_no_such_flag_is_refused() {
    let (board, data) = flagged();
    let manifest = FLAGGED.replace(
        r#""limit": {"type": "integer"},"#,
        r#""limit": {"type": "integer"}, "by_date": {"type": "string"},"#,
    );
    data.write("plugins/tasks/plugin.json", Item::File(&manifest));
    for (flags, expected) in [
        (&["--by_date", "d"][..], json!({"by_date": "d"})),
        (&["--by-date", "d"], json!({"by_date": "d"})),
        (&["--by-date=d"], json!({"by_date": "d"})),
        (&["--keep-late", "false"], json!({"keep-late": false})),
        (&["--keep_late", "false"], json!({"keep-late": false})),
        (
            &["--by-date", "d", "--keep_late"],
            json!({"by_date": "d", "keep-late": true}),
        ),
    ] {
        for line in [&["call", "tasks.due"][..], &["tasks", "due"]] {
            let ran = call(&board, &data, &[line, flags].concat(), "");
            assert_eq!(ran.code, 0, "{line:?} {flags:?}: {}", text(&ran.stderr));
            assert_eq!(sent(&data), expected, "{line:?} {flags:?}");
        }
    }
    let refused = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--by-day", "d"],
        "",
    );
    assert_eq!(code(&refused), "board::cli::usage");
}

#[test]
fn a_flag_after_a_double_dash_is_never_respelled_and_before_it_is() {
    let (board, data) = flagged();
    let before = call(&board, &data, &["call", "tasks.due", "--keep_late"], "");
    assert_eq!(before.code, 0, "{}", text(&before.stderr));
    assert_eq!(sent(&data), json!({"keep-late": true}));
    let after = call(
        &board,
        &data,
        &["--json", "call", "tasks.due", "--", "--keep_late"],
        "",
    );
    assert_eq!(code(&after), "board::cli::usage");
}
