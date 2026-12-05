//! The command line's own contract: bounded output, help that ends in
//! examples, and errors that say what to try next (STANDARDS.md 23 to 25).

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};

use super::*;
use crate::run::Cli;

/// Every command that runs, as the words that name it, such as `plugin find`.
fn leaves() -> Vec<(String, clap::Command)> {
    fn walk(prefix: &str, command: &clap::Command, found: &mut Vec<(String, clap::Command)>) {
        for sub in command
            .get_subcommands()
            .filter(|sub| sub.get_name() != "help")
        {
            let name = format!("{prefix}{}", sub.get_name()).trim().to_owned();
            if sub.has_subcommands() {
                walk(&format!("{name} "), sub, found);
            } else {
                found.push((name, sub.clone()));
            }
        }
    }
    let mut found = Vec::new();
    walk("", &Cli::command(), &mut found);
    found
}

/// The arguments of a shell command line: words split on spaces, with
/// single or double quotes holding a word together.
pub(super) fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut started = false;
    for character in line.chars() {
        match (quote, character) {
            (None, '\'' | '"') => {
                quote = Some(character);
                started = true;
            }
            (Some(open), _) if character == open => quote = None,
            (None, ' ') => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                word.push(character);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// How clap takes a command line written in help or a hint: `Ok` when it
/// parses or asks for help or the version, and the error kind otherwise.
fn parses(line: &str) -> Result<(), ErrorKind> {
    match Cli::try_parse_from(words(line)) {
        Ok(_) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(error.kind()),
    }
}

/// Each `board` command an example line shows, without a redirect, a pipe
/// or the description after two spaces.
pub(super) fn examples(help: &str) -> Vec<String> {
    help.lines()
        .filter_map(|line| line.strip_prefix("  "))
        .filter(|line| line.starts_with("board "))
        .map(|line| line.split("  ").next().unwrap_or(line))
        .flat_map(|line| line.split(" | "))
        .map(|command| command.split(" < ").next().unwrap_or(command).to_owned())
        .collect()
}

#[test]
fn every_command_argument_and_option_has_help() {
    let mut missing = Vec::new();
    let mut commands = vec![("board".to_owned(), Cli::command())];
    while let Some((name, command)) = commands.pop() {
        if command.get_about().is_none() {
            missing.push(name.clone());
        }
        for argument in command.get_arguments() {
            if argument.get_help().is_none() && argument.get_id() != "help" {
                missing.push(format!("{name} {}", argument.get_id()));
            }
        }
        for sub in command
            .get_subcommands()
            .filter(|sub| sub.get_name() != "help")
        {
            commands.push((format!("{name} {}", sub.get_name()), sub.clone()));
        }
    }
    assert!(missing.is_empty(), "no help: {missing:?}");
}

#[test]
fn every_command_that_runs_ends_its_help_in_examples_that_parse() {
    for (name, command) in leaves() {
        let help = command.get_after_help().map_or_default(ToString::to_string);
        assert!(help.contains("Examples:\n"), "{name} has no examples");
        let shown = examples(&help);
        assert!(
            shown
                .iter()
                .any(|example| example.starts_with(&format!("board {name}"))),
            "{name}'s examples do not run it: {shown:?}"
        );
        for example in shown {
            assert_eq!(parses(&example), Ok(()), "{example}");
        }
    }
    let root = Cli::command().get_after_help().unwrap().to_string();
    assert!(examples(&root).len() >= 3, "{root}");
    for example in examples(&root) {
        assert_eq!(parses(&example), Ok(()), "{example}");
    }
}

#[test]
fn every_command_group_ends_its_help_in_examples_of_its_commands_that_parse() {
    for group in Cli::command()
        .get_subcommands()
        .filter(|command| command.has_subcommands())
    {
        let name = group.get_name();
        let help = group.get_after_help().map_or_default(ToString::to_string);
        assert!(help.contains("Examples:\n"), "{name} has no examples");
        let shown = examples(&help);
        for sub in group
            .get_subcommands()
            .filter(|sub| sub.get_name() != "help")
        {
            let words = format!("board {name} {}", sub.get_name());
            assert!(
                shown.iter().any(|example| example.starts_with(&words)),
                "{name}'s examples do not run {words}: {shown:?}"
            );
        }
        for example in shown {
            assert_eq!(parses(&example), Ok(()), "{example}");
        }
    }
}

/// No built-in plugin ships starlark code yet, so `plugin copy` refuses
/// every name; its help and the plugin group's copy example say so, and
/// `plugin check`'s help, whose example runs, does not.
#[test]
fn copys_help_says_no_built_in_plugin_ships_code_yet_and_checks_help_does_not() {
    const NOTE: &str = "no built-in plugin ships starlark code yet";
    let plugin = Cli::command().find_subcommand("plugin").unwrap().clone();
    let after =
        |command: &clap::Command| command.get_after_help().map_or_default(ToString::to_string);
    let help = |name: &str| after(plugin.find_subcommand(name).unwrap());
    assert!(help("copy").contains(NOTE), "{}", help("copy"));
    assert!(!help("check").contains(NOTE), "{}", help("check"));
    let group = after(&plugin);
    let copy = group
        .lines()
        .find(|line| line.contains("board plugin copy"));
    assert!(copy.is_some_and(|line| line.contains(NOTE)), "{group}");
}

#[test]
fn the_start_here_block_says_that_put_writes_and_commits() {
    let root = Cli::command().get_after_help().unwrap().to_string();
    let put = root
        .lines()
        .find(|line| line.trim_start().starts_with("board put "))
        .unwrap_or_else(|| panic!("no put in {root}"));
    assert!(put.contains("commit"), "{put}");
}

#[test]
fn an_example_that_names_a_missing_command_does_not_parse_and_a_real_one_does() {
    assert_eq!(parses("board chek"), Err(ErrorKind::InvalidSubcommand));
    assert_eq!(parses("board check"), Ok(()));
    assert_eq!(
        examples("  board get /a | board put /b < x.json  print"),
        ["board get /a", "board put /b"]
    );
    assert_eq!(
        words(r#"board query "SELECT 'a b'""#),
        ["board", "query", "SELECT 'a b'"]
    );
}

/// Every hint, generic and with every value it can name filled in, names
/// only commands that parse; a generic hint parses once its placeholders
/// are filled, and a filled one parses as it is.
#[test]
fn every_command_a_hint_names_parses() {
    let placeholders = |command: &str| {
        command
            .replace("<plugin>.<capability>", "tasks.due")
            .replace("<command>", "get")
            .replace("<path>", "/a")
            .replace("<mount>", "/a")
            .replace("<name>", "due")
    };
    let known = Fields {
        path: Some("/tasks/a".parse().unwrap()),
        ancestor: Some("/tasks".parse().unwrap()),
        nearest: Vec::new(),
        blob: Some(ObjectId::Sha1([1; 20])),
        pointer: Some("/title".to_owned()),
        record_type: Some("lr/task/v1".parse().unwrap()),
        schema: Some(".board/types/lr/task/v1.schema.json".to_owned()),
        plugin: Some("tasks".parse().unwrap()),
        capability: Some("due".parse().unwrap()),
        directory: Some("tasks".to_owned()),
        known: Some(board_model::Known::Columns(
            std::collections::BTreeMap::new(),
        )),
        found: Some(board_model::Found::Blob(ObjectId::Sha1([1; 20]))),
        target: Some("../x.json".to_owned()),
        effect: Some("0123456789abcdef".to_owned()),
        offset: Some(2),
        var: Some("project".to_owned()),
        refusals: Vec::new(),
    };
    let no_blob = Fields {
        blob: None,
        found: Some(board_model::Found::Nothing),
        ..known.clone()
    };
    let tables = Fields {
        known: Some(board_model::Known::Tables(vec!["entries".to_owned()])),
        ..Fields::default()
    };
    let nearest = Fields {
        nearest: vec!["b".to_owned()],
        ..known.clone()
    };
    let mut filled = 0;
    for fields in [Fields::default(), known, no_blob, tables, nearest] {
        for code in Code::ALL {
            let generic = code.hint(&Fields::default());
            let hint = code.hint(&fields);
            assert!(!hint.is_empty() && !hint.ends_with('.'), "{code}: {hint}");
            filled += usize::from(hint != generic);
            for (index, quoted) in hint.split('`').enumerate() {
                if index % 2 == 1 && quoted.starts_with("board ") {
                    let command = if hint == generic {
                        placeholders(quoted)
                    } else {
                        assert!(!quoted.contains('<'), "{code}: {quoted}");
                        quoted.to_owned()
                    };
                    // A hint may name a command without its arguments.
                    let parsed = parses(&command);
                    assert!(
                        matches!(parsed, Ok(()) | Err(ErrorKind::MissingRequiredArgument)),
                        "{code}: {command}: {parsed:?}"
                    );
                }
            }
        }
    }
    assert!(filled >= 20, "only {filled} hints were filled in");
}

/// The commands that list entries take `--limit` and `--all`; every other
/// command is named here as not listing, so a new one has to be placed.
#[test]
fn every_listing_command_takes_limit_and_all() {
    let listing = [
        "check",
        "ls",
        "log",
        "refs",
        "plugin list",
        "plugin find",
        "query",
        "search",
        "about",
        "ui kinds",
        "commands list",
        "schemas list",
        "skills install",
        "skills list",
    ];
    let other = [
        "init",
        "get",
        "where",
        "put",
        "rm",
        "mount add",
        "mount update",
        "repo add",
        "id find",
        "id show",
        "plugin enable",
        "plugin copy",
        "plugin check",
        "plugin run",
        "upgrade check",
        "upgrade apply",
        "type add",
        "call",
        "sync",
        "decide",
        "answer",
        "serve",
        "ui template",
        "ui open",
        "schemas show",
        "uri",
        "completion check",
        "completion print",
        "completion install",
        "timing check",
    ];
    for (name, command) in leaves() {
        let takes = |flag: &str| {
            command
                .get_arguments()
                .any(|argument| argument.get_long() == Some(flag))
        };
        if listing.contains(&name.as_str()) {
            assert!(takes("limit") && takes("all"), "{name}");
        } else {
            assert!(other.contains(&name.as_str()), "{name} is not placed");
        }
    }
}

#[test]
fn a_misspelt_command_is_a_coded_error_with_a_suggestion_and_the_right_one_runs() {
    let scenario = board();
    let refused = board_in(scenario.workdir(), &["chek"]);
    assert_eq!(refused.code, 2);
    assert_eq!(refused.stdout, b"");
    assert_eq!(
        text(&refused.stderr),
        "error: unrecognized subcommand 'chek'; some similar subcommands exist: 'schemas', 'check'\n\
         \x20 usage: board [OPTIONS] <COMMAND>\n\
         \x20 help:  run `board -h`\n\
         \x20 code:  board::cli::usage\n"
    );
    assert_eq!(board_in(scenario.workdir(), &["check"]).code, 0);
}

#[test]
fn a_group_without_its_command_prints_its_help_page_and_with_one_runs() {
    let scenario = board();
    let bare = board_in(scenario.workdir(), &["plugin"]);
    assert_eq!(bare.code, 0);
    assert_eq!(bare.stderr, b"");
    let page = board_in(scenario.workdir(), &["plugin", "-h"]);
    assert_eq!(text(&bare.stdout), text(&page.stdout));
    assert_eq!(board_in(scenario.workdir(), &["plugin", "list"]).code, 0);
}

#[test]
fn check_help_says_a_value_in_the_code_column_marks_a_problem() {
    let scenario = board();
    let help = board_in(scenario.workdir(), &["check", "-h"]);
    assert_eq!(help.code, 0);
    assert!(
        text(&help.stdout).contains(
            "Problems: a value in the code column marks a row with a problem, \
             and the command then exits with 1."
        ),
        "{}",
        text(&help.stdout)
    );
}

#[test]
fn board_help_prints_the_root_help_as_dash_dash_help_does() {
    let scenario = board();
    let helped = board_in(scenario.workdir(), &["--help"]);
    assert_eq!(helped.code, 0);
    assert!(text(&helped.stdout).contains("Topics: exit-codes."));
    for line in [&["help"][..], &["help", "--json"]] {
        let asked = board_in(scenario.workdir(), line);
        assert_eq!((asked.code, &asked.stdout), (0, &helped.stdout), "{line:?}");
    }
}

#[test]
fn a_bare_group_in_json_prints_its_help_page_and_with_one_runs() {
    let scenario = board();
    let bare = board_in(scenario.workdir(), &["plugin", "--json"]);
    assert_eq!(bare.code, 0);
    let page = board_in(scenario.workdir(), &["plugin", "-h"]);
    assert_eq!(text(&bare.stdout), text(&page.stdout));
    let admitted = board_in(scenario.workdir(), &["plugin", "list", "--json"]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

/// A zero-width space or a right-to-left override in a name would hide
/// what the name is, so the file has no logical path, and `check` text
/// escapes the name while JSON keeps it. A plain name beside them is ok.
#[test]
fn check_degrades_a_name_with_a_format_character_and_text_escapes_it() {
    let scenario = board();
    scenario.write("a\u{200b}b.md", Item::File("x"));
    scenario.write("c\u{202e}d.md", Item::File("y"));
    scenario.write("d\u{2028}ir/f.md", Item::File("w"));
    scenario.write("café.md", Item::File("z"));
    let checked = board_in(scenario.workdir(), &["check"]);
    assert_eq!(checked.code, 1);
    let (out, err) = (text(&checked.stdout), text(&checked.stderr));
    for printed in [&out, &err] {
        let raw = ['\u{200b}', '\u{202e}', '\u{2028}'];
        assert!(!printed.contains(raw), "{printed}");
        assert!(printed.contains("a\\u{200b}b.md"), "{printed}");
        assert!(printed.contains("c\\u{202e}d.md"), "{printed}");
        assert!(printed.contains("d\\u{2028}ir/f.md"), "{printed}");
    }
    assert!(err.contains("hint: c\\u{202e}d.md: "), "{err}");
    assert!(!err.contains("café"), "{err}");
    let checked = json(&board_in(
        scenario.workdir(),
        &["check", "--json", "--healthy"],
    ));
    let codes: Vec<(&str, &str)> = (checked["data"].as_array().unwrap().iter())
        .filter_map(|entry| {
            Some((
                entry["path"].as_str()?,
                entry["code"].as_str().unwrap_or("ok"),
            ))
        })
        .collect();
    assert!(
        codes.contains(&("a\u{200b}b.md", "board::path::malformed")),
        "{codes:?}"
    );
    assert!(
        codes.contains(&("c\u{202e}d.md", "board::path::malformed")),
        "{codes:?}"
    );
    assert!(codes.contains(&("café.md", "ok")), "{codes:?}");
}

/// A directory whose name is not a valid segment is listed as degraded
/// with its name escaped, beside a directory with a plain name.
#[test]
fn ls_lists_a_directory_with_a_format_character_as_degraded_and_escaped() {
    let scenario = board();
    scenario.write("d\u{202e}ir/f.md", Item::File("x"));
    scenario.write("café/f.md", Item::File("y"));
    let listed = board_in(scenario.workdir(), &["ls", "/"]);
    assert_eq!(listed.code, 0);
    let out = text(&listed.stdout);
    assert!(!out.contains('\u{202e}'), "{out}");
    assert!(
        out.contains("directory degraded board::path::malformed d\\u{202e}ir/\n"),
        "{out}"
    );
    assert!(out.contains("directory /café/\n"), "{out}");
    let listed = json(&board_in(scenario.workdir(), &["ls", "/", "--json"]));
    let rows = listed["data"].as_array().unwrap();
    let row = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap().clone();
    assert_eq!(row("d\u{202e}ir")["code"], "board::path::malformed");
    assert_eq!(row("d\u{202e}ir")["logical"], serde_json::Value::Null);
    assert_eq!(row("café")["logical"], "/café");
    assert_eq!(row("café").get("code"), None);
}

#[test]
fn a_refused_command_line_is_an_error_document_when_json_is_asked_for() {
    let scenario = board();
    let refused = board_in(scenario.workdir(), &["get", "--json"]);
    assert_eq!(refused.code, 2);
    assert_eq!(refused.stderr, b"");
    let error = json(&refused);
    assert_eq!(error["schema"], "board/failure/v1");
    assert_eq!(error["code"], "board::cli::usage");
    assert_eq!(
        error["message"],
        "the following required arguments were not provided: <PATH>..."
    );
    assert_eq!(error["recovery"]["call"], "board get -h");
    let admitted = board_in(scenario.workdir(), &["get", "/projects/p", "--json"]);
    assert_eq!(admitted.code, 0);
    assert_eq!(json(&admitted)["schema"], "board/get-report/v2");
}

#[test]
fn an_op_whose_plugin_or_capability_is_not_a_name_is_refused_and_a_plugins_op_is_admitted() {
    let scenario = board();
    let decide = |op: &str| {
        let arguments = [
            "--json",
            "decide",
            "--capability",
            op,
            "--path",
            "/projects/p",
        ];
        board_in(scenario.workdir(), &arguments)
    };
    for refused in ["Review.comment", "a_b.c", "a.b.c"] {
        let output = decide(refused);
        assert_eq!(output.code, 2, "{refused}");
        assert_eq!(json(&output)["code"], "board::cli::usage", "{refused}");
    }
    let admitted = decide("review.comment");
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
    assert_eq!(json(&admitted)["data"]["capability"], "review.comment");
}

#[test]
fn a_misspelt_command_in_json_suggests_the_right_one_and_the_right_one_runs() {
    let scenario = board();
    let refused = board_in(scenario.workdir(), &["--json", "chek"]);
    assert_eq!(refused.code, 2);
    let refused = json(&refused);
    assert_eq!(refused["code"], "board::cli::usage");
    assert_eq!(
        refused["message"],
        "unrecognized subcommand 'chek'; some similar subcommands exist: 'schemas', 'check'"
    );
    assert_eq!(refused["recovery"]["call"], "board -h");
    let admitted = board_in(scenario.workdir(), &["--json", "check"]);
    assert_eq!(admitted.code, 0);
    assert_eq!(json(&admitted)["schema"], "board/check-report/v2");
}

/// A refused command line, the start of its message, clap's usage line when
/// clap prints one, and a corrected twin that runs.
type Refusal<'a> = (&'a [&'a str], &'a str, Option<&'a str>, &'a [&'a str]);

/// Each refused command line names the value at fault, and a corrected
/// twin of it runs.
#[test]
fn a_refused_command_line_names_the_value_at_fault_and_its_corrected_twin_runs() {
    let scenario = board();
    let cases: [Refusal; 6] = [
        (
            &["put", "--batch", "--wait", "5"],
            "invalid value '5' for '--wait <DURATION>': must be a whole number with a unit: 500ms, 30s, 2m or 1h",
            None,
            &["put", "--batch", "--wait", "5s"],
        ),
        (
            &["ls", "--limt", "5"],
            "unexpected argument '--limt' found; a similar argument exists: '--limit'",
            Some("board ls --limit <N> [PATH]..."),
            &["ls", "--limit", "5"],
        ),
        (
            &["ls", "--limit", "0"],
            "invalid value '0' for '--limit <N>': --limit takes a whole number from 1 to 10000",
            None,
            &["ls", "--limit", "1"],
        ),
        (
            &["ls", "--limit", "5", "--all"],
            "the argument '--limit <N>' cannot be used with '--all'",
            Some("board ls --limit <N> [PATH]..."),
            &["ls", "--all"],
        ),
        (
            &["ls", "--limit"],
            "a value is required for '--limit <N>' but none was supplied",
            None,
            &["ls", "--limit", "1"],
        ),
        (
            &["ls", "-x"],
            "unexpected argument '-x' found; to pass '-x' as a value, use '-- -x'",
            Some("board ls [OPTIONS] [PATH]..."),
            &["ls"],
        ),
    ];
    for (refused, message, usage, admitted) in cases {
        let output = board_in(scenario.workdir(), &[&["--json"], refused].concat());
        assert_eq!(output.code, 2, "{refused:?}");
        let error = json(&output);
        assert_eq!(error["code"], "board::cli::usage", "{refused:?}");
        let said = error["message"].as_str().unwrap();
        assert!(said.starts_with(message), "{refused:?}: {said}");
        let call = format!("board {} -h", refused[0]);
        assert_eq!(error["recovery"]["call"], call.as_str(), "{refused:?}");
        let text_form = text(&board_in(scenario.workdir(), refused).stderr);
        let usage = usage.map_or_default(|usage| format!("  usage: {usage}\n"));
        assert_eq!(
            text_form,
            format!("error: {said}\n{usage}  help:  run `{call}`\n  code:  board::cli::usage\n")
        );
        assert_eq!(
            board_in(scenario.workdir(), admitted).code,
            0,
            "{admitted:?}"
        );
    }
}

/// A board with `count` records under /notes.
fn notes(count: usize) -> Scenario {
    let scenario = board();
    for index in 0..count {
        scenario.write(
            &format!("notes/n{index:03}.json"),
            Item::File(r#"{"$type": "lr/project/v1"}"#),
        );
    }
    scenario
}

#[test]
fn a_listing_past_its_limit_says_what_it_left_out_and_one_within_it_says_nothing() {
    let scenario = notes(3);
    let cache = tempfile::tempdir().unwrap();
    let board_in =
        |directory, arguments: &[&str]| board_cached(directory, Some(cache.path()), arguments);
    let cut = board_in(scenario.workdir(), &["ls", "/notes", "--limit", "2"]);
    assert_eq!(cut.code, 0);
    // The first line names the directory.
    assert_eq!(text(&cut.stdout).lines().count(), 3);
    assert_eq!(
        text(&cut.stderr),
        "Showing 2 of 3 entries. --limit takes up to 10000, and --all shows every one.\n"
    );
    let whole = board_in(scenario.workdir(), &["ls", "/notes", "--limit", "3"]);
    assert_eq!(text(&whole.stdout).lines().count(), 4);
    assert_eq!(text(&whole.stderr), "");
    let report = json(&board_in(
        scenario.workdir(),
        &["ls", "/notes", "--limit", "2", "--json"],
    ));
    assert_eq!(report["data"].as_array().unwrap().len(), 2);
    assert_eq!(
        (report["total"].clone(), report["truncated"].clone()),
        (3.into(), true.into())
    );
}

#[test]
fn a_listing_shows_one_hundred_entries_unless_asked_for_all() {
    let scenario = notes(101);
    let cache = tempfile::tempdir().unwrap();
    let board_in =
        |directory, arguments: &[&str]| board_cached(directory, Some(cache.path()), arguments);
    let limited = board_in(scenario.workdir(), &["ls", "/notes"]);
    // The first line names the directory.
    assert_eq!(text(&limited.stdout).lines().count(), 101);
    let all = board_in(scenario.workdir(), &["ls", "/notes", "--all"]);
    assert_eq!(text(&all.stdout).lines().count(), 102);
    assert_eq!(text(&all.stderr), "");
}

#[test]
fn limit_and_all_together_are_refused_and_each_alone_is_admitted() {
    let scenario = board();
    let run = |arguments: &[&str]| board_in(scenario.workdir(), arguments).code;
    assert_eq!(run(&["ls", "--limit", "5", "--all"]), 2);
    let refused = json(&board_in(
        scenario.workdir(),
        &["ls", "--limit", "5", "--all", "--json"],
    ));
    assert_eq!(refused["code"], "board::cli::usage");
    assert_eq!(run(&["ls", "--limit", "5"]), 0);
    assert_eq!(run(&["ls", "--all"]), 0);
}

/// A limit counts degraded entries, the only ones a check lists, and the
/// summary still counts every entry checked.
#[test]
fn a_limited_check_lists_degraded_entries_and_counts_every_entry_checked() {
    let scenario = notes(3);
    scenario
        .write("zz/bad.json", Item::File("{"))
        .write("zz/worse.json", Item::File("["));
    let output = board_in(scenario.workdir(), &["check", "--limit", "1"]);
    assert_eq!(output.code, 1);
    assert_eq!(
        text(&output.stdout),
        "9 entries checked, 2 degraded\ndegraded board::json::parse /zz/bad \
         is invalid: json does not parse: EOF while parsing an object at line 1 column 1\n"
    );
    let stderr = text(&output.stderr);
    assert!(stderr.starts_with("Showing 1 of 2 entries. "), "{stderr}");
    let report = json(&board_in(
        scenario.workdir(),
        &["check", "--limit", "1", "--json"],
    ));
    assert_eq!(report["summary"], json!({"checked": 9, "degraded": 2}));
    assert_eq!(report["total"], 2);
    assert_eq!(report["data"].as_array().unwrap().len(), 1);
    assert_eq!(report["data"][0]["path"], "zz/bad.json");
    assert_eq!(report["data"][0]["status"], "degraded");
}

/// A limited check prints, as text and as JSON, exactly the first entries
/// of the unlimited default listing, which holds only degraded entries,
/// and the same total, summary and exit code. `--healthy` has the same summary.
#[test]
fn a_limited_check_prints_the_first_entries_of_the_whole_listing() {
    let scenario = notes(3);
    scenario
        .write("zz/bad.json", Item::File("{"))
        .write("notes/m.json", Item::File(r#"{"$type": "lr/note/v1"}"#));
    let cache = tempfile::tempdir().unwrap();
    let check = |arguments: &[&str]| {
        let mut all = vec!["check"];
        all.extend_from_slice(arguments);
        board_cached(scenario.workdir(), Some(cache.path()), &all)
    };
    let whole = check(&[]);
    assert_eq!(whole.code, 1);
    let lines: Vec<String> = text(&whole.stdout).lines().map(str::to_owned).collect();
    let (summary, entries) = lines.split_first().unwrap();
    let whole_json = json(&check(&["--json"]));
    let data = whole_json["data"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    let every = json(&check(&["--healthy", "--json"]));
    assert_eq!(every["summary"], whole_json["summary"]);
    assert_eq!(every["total"], 9);
    for shown in 1..=entries.len() {
        let limit = shown.to_string();
        let cut = check(&["--limit", &limit]);
        assert_eq!(cut.code, 1, "--limit {limit}");
        let mut expected = vec![summary.clone()];
        expected.extend_from_slice(&entries[..shown]);
        let printed: Vec<String> = text(&cut.stdout).lines().map(str::to_owned).collect();
        assert_eq!(printed, expected, "--limit {limit}");
        let cut_json = json(&check(&["--limit", &limit, "--json"]));
        assert_eq!(cut_json["data"].as_array().unwrap(), &data[..shown]);
        assert_eq!(cut_json["total"], whole_json["total"]);
        assert_eq!(cut_json["summary"], whole_json["summary"]);
    }
}

#[test]
fn an_empty_listing_says_so_and_a_full_one_does_not() {
    let scenario = board();
    let cache = tempfile::tempdir().unwrap();
    let refs = || {
        board_cached(
            scenario.workdir(),
            Some(cache.path()),
            &["refs", "/projects/p"],
        )
    };
    let empty = refs();
    assert_eq!(empty.code, 0);
    assert_eq!(
        text(&empty.stderr),
        "note: the record makes no references, and none reach it\n"
    );
    scenario.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a", "project": "/projects/p"}"#),
    );
    let full = refs();
    assert_eq!(text(&full.stdout), "to /tasks/a /project\n");
    assert_eq!(text(&full.stderr), "");
}

#[test]
fn refs_counts_a_line_per_pointer_so_a_limit_cuts_within_a_record() {
    let scenario = board();
    scenario
        .write(
            ".board/types/lr/pair/v1.schema.json",
            Item::File(
                r#"{"type": "object", "properties": {
                    "a": {"type": "string", "format": "board-ref"},
                    "b": {"type": "string", "format": "board-ref"}}}"#,
            ),
        )
        .write(
            "pairs/x.json",
            Item::File(r#"{"$type": "lr/pair/v1", "a": "/projects/p", "b": "/projects/p"}"#),
        );
    let cache = tempfile::tempdir().unwrap();
    let refs = |arguments: &[&str]| board_cached(scenario.workdir(), Some(cache.path()), arguments);
    let cut = refs(&["refs", "/projects/p", "--limit", "1"]);
    assert_eq!(text(&cut.stdout), "to /pairs/x /a\n");
    assert_eq!(
        text(&cut.stderr),
        "note: showing 1 of 2 references from and to the record; \
         --limit <n> (at most 10000) or --all shows more\n"
    );
    let report = answer(&refs(&["refs", "/projects/p", "--limit", "1", "--json"]));
    assert_eq!(report["to"][0]["pointers"], serde_json::json!(["/a"]));
    assert_eq!(
        (report["total"].clone(), report["truncated"].clone()),
        (2.into(), true.into())
    );
    let whole = refs(&["refs", "/projects/p", "--limit", "2"]);
    assert_eq!(text(&whole.stdout), "to /pairs/x /a\nto /pairs/x /b\n");
    assert_eq!(text(&whole.stderr), "");
}

/// A hub that references one record and is reached by two: x with one
/// pointer, y with two. Its listing has four lines in this order.
fn hub() -> Scenario {
    let scenario = board();
    let pair = |path: &str, record: &str| {
        scenario.write(path, Item::File(record));
    };
    pair(
        ".board/types/lr/pair/v1.schema.json",
        r#"{"type": "object", "properties": {
            "a": {"type": "string", "format": "board-ref"},
            "b": {"type": "string", "format": "board-ref"}}}"#,
    );
    pair("hub.json", r#"{"$type": "lr/pair/v1", "a": "/projects/p"}"#);
    pair("x.json", r#"{"$type": "lr/pair/v1", "a": "/hub"}"#);
    pair(
        "y.json",
        r#"{"$type": "lr/pair/v1", "a": "/hub", "b": "/hub"}"#,
    );
    scenario
}

#[test]
fn refs_spends_its_limit_on_references_made_then_on_each_reaching_pointer_in_turn() {
    let scenario = hub();
    let cache = tempfile::tempdir().unwrap();
    let refs = |limit: &str| {
        board_cached(
            scenario.workdir(),
            Some(cache.path()),
            &["refs", "/hub", "--limit", limit],
        )
    };
    let lines = [
        "from /a /projects/p ok\n",
        "to /x /a\n",
        "to /y /a\n",
        "to /y /b\n",
    ];
    for limit in 1..=4 {
        let output = refs(&limit.to_string());
        assert_eq!(text(&output.stdout), lines[..limit].concat(), "{limit}");
        let note = if limit < 4 {
            format!(
                "note: showing {limit} of 4 references from and to the record; \
                 --limit <n> (at most 10000) or --all shows more\n"
            )
        } else {
            String::new()
        };
        assert_eq!(text(&output.stderr), note, "{limit}");
    }
}

#[test]
fn a_refs_limit_that_ends_with_one_record_leaves_the_next_out_of_the_json() {
    let scenario = hub();
    let cache = tempfile::tempdir().unwrap();
    let refs = |limit: &str| {
        answer(&board_cached(
            scenario.workdir(),
            Some(cache.path()),
            &["refs", "/hub", "--limit", limit, "--json"],
        ))
    };
    let cut = refs("2");
    assert_eq!(cut["to"].as_array().unwrap().len(), 1);
    assert_eq!(cut["to"][0]["path"], "x.json");
    let whole = refs("4");
    assert_eq!(whole["to"].as_array().unwrap().len(), 2);
    assert_eq!(whole["truncated"], false);
}

/// A query cut short says so in text, where only stderr can carry it, and
/// not in JSON, which carries `truncated`; a whole one says nothing.
#[test]
fn a_query_cut_short_notes_it_on_stderr_only_in_text_and_a_whole_one_does_not() {
    let scenario = notes(3);
    let cache = tempfile::tempdir().unwrap();
    let query = |arguments: &[&str]| {
        let sql = "SELECT path FROM entries WHERE path LIKE 'notes/%'";
        board_cached(
            scenario.workdir(),
            Some(cache.path()),
            &[&["query", sql], arguments].concat(),
        )
    };
    assert_eq!(
        text(&query(&["--limit", "2"]).stderr),
        "Showing 2 rows, and more match. --limit takes up to 10000, and --all shows every one.\n"
    );
    assert_eq!(text(&query(&["--limit", "2", "--json"]).stderr), "");
    assert_eq!(text(&query(&["--limit", "3"]).stderr), "");
}

#[test]
fn a_json_path_gets_the_hint_without_json_only_when_that_path_names_an_entry() {
    let scenario = board();
    scenario.write(
        "notes.json/a.json",
        Item::File(r#"{"$type": "lr/project/v1"}"#),
    );
    let directory = board_in(scenario.workdir(), &["get", "/notes.json", "/projects/p"]);
    assert_eq!(directory.code, 1);
    assert_eq!(
        text(&directory.stderr).lines().next().unwrap(),
        "error: /notes.json is not a record"
    );
    assert!(!text(&directory.stderr).contains("leaves out .json"));
    let named = board_in(scenario.workdir(), &["get", "/projects/p.json"]);
    assert!(text(&named.stderr).contains("help:  a logical path leaves out .json"));
    let missing = board_in(scenario.workdir(), &["get", "/other.json"]);
    assert_eq!(
        hint_of(&missing),
        "run `board ls /` to see what is there; paths leave out `.json`"
    );
}

#[test]
fn a_path_given_with_json_is_not_found_with_a_hint_and_without_it_is_found() {
    let scenario = board();
    let refused = board_in(scenario.workdir(), &["get", "/projects/p.json"]);
    assert_eq!(refused.code, 1);
    assert_eq!(
        text(&refused.stderr),
        "error: nothing is at /projects/p.json\n\
         \x20 key:   /projects/p.json (index 0)\n\
         \x20 help:  a logical path leaves out .json: try `board get /projects/p`\n\
         \x20 code:  board::path::not_found\n"
    );
    assert_eq!(
        board_in(scenario.workdir(), &["get", "/projects/p"]).code,
        0
    );
}

#[test]
fn a_record_whose_logical_path_ends_in_json_round_trips_through_get_and_put() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    scenario.write(
        "tasks/a.json.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a"}"#),
    );
    let got = board_in(scenario.workdir(), &["get", "/tasks/a.json"]);
    assert_eq!(got.code, 0, "{}", text(&got.stderr));
    let changed = text(&got.stdout).replace("\"a\"", "\"b\"");
    let put = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a.json"],
        changed.as_bytes(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    assert!(!scenario.workdir().join("tasks/a.json").exists());
    let again = board_in(scenario.workdir(), &["get", "/tasks/a.json", "--json"]);
    assert_eq!(super::get::got(&again)["record"]["title"], "b");
}

#[test]
fn a_record_its_schema_refuses_names_the_field_and_why_and_a_valid_one_is_written() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let put = |record: &str| {
        board_with(
            scenario.workdir(),
            None,
            &["put", "/tasks/a"],
            record.as_bytes(),
        )
    };
    let refused = put(r#"{"$type": "lr/task/v1", "title": 5}"#);
    assert_eq!(refused.code, 1);
    assert!(
        text(&refused.stderr).starts_with(
            "error: the record for /tasks/a \
             fails its schema at \"/title\": 5 is not of type \"string\"\n  help:  "
        ),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(put(r#"{"$type": "lr/task/v1", "title": "a"}"#).code, 0);
}

#[test]
fn check_names_an_entry_by_its_logical_path_and_one_without_or_sharing_it_by_its_file() {
    let scenario = board();
    scenario
        .write("zz/bad.json", Item::File("{"))
        .write(".json", Item::File("{}"))
        .write("x.json", Item::File(r#"{"$type": "lr/project/v1"}"#))
        .write("x", Item::File(""));
    let output = board_in(scenario.workdir(), &["check", "--healthy"]);
    let stdout = text(&output.stdout);
    for line in [
        "degraded board::json::parse /zz/bad \
         is invalid: json does not parse: EOF while parsing an object at line 1 column 1",
        "degraded board::path::malformed .json",
        "degraded board::path::shadowed x",
        "degraded board::path::shadowed x.json",
        "ok /projects/p",
        "ok /.board/board",
    ] {
        assert!(
            stdout.lines().any(|shown| shown == line),
            "{line}: {stdout}"
        );
    }
    let report = json(&board_in(scenario.workdir(), &["check", "--json"]));
    let bad = report["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["logical"] == "/zz/bad")
        .unwrap();
    assert_eq!(bad["path"], "zz/bad.json");
}

/// `mount update` still takes only an absolute path, so a relative one is
/// refused with the line corrected to its leading `/` and without `.json`,
/// quoted where the shell needs it, and the corrected line parses.
#[test]
fn a_mount_path_refused_by_its_form_recovers_with_the_corrected_line_and_that_line_parses() {
    let scenario = board();
    let recovery = |given: &str| {
        let refused = board_in(scenario.workdir(), &["mount", "update", given, "--json"]);
        assert_eq!(refused.code, 2);
        let refused = json(&refused);
        assert_eq!(refused["code"], "board::cli::usage");
        assert_eq!(
            refused["alternatives"],
            json!([{"kind": "run", "call": "board mount update -h"}])
        );
        refused["recovery"]["call"].clone()
    };
    assert_eq!(
        recovery("projects/p.json"),
        "board mount update /projects/p --json"
    );
    assert_eq!(recovery("a b"), "board mount update '/a b' --json");
    let parsed = board_in(scenario.workdir(), &["mount", "update", "/projects/p"]);
    assert_eq!(parsed.code, 1, "{}", text(&parsed.stderr));
}

/// A malformed path offers only crumbkit's recovery, and a path that parses
/// runs.
#[test]
fn a_malformed_path_hints_the_help_and_a_well_formed_one_runs() {
    let scenario = board();
    let refused = board_in(scenario.workdir(), &["get", "projects//p"]);
    assert_eq!(refused.code, 2);
    assert_eq!(hint_of(&refused), "run `board get -h`");
    assert_eq!(text(&refused.stderr).matches("help:").count(), 1);
    let refused = json(&board_in(
        scenario.workdir(),
        &["get", "projects//p", "--json"],
    ));
    assert_eq!(refused["code"], "board::cli::usage");
    assert!(refused.get("alternatives").is_none(), "{refused}");
    assert_eq!(
        board_in(scenario.workdir(), &["get", "/projects/p"]).code,
        0
    );
}

/// A refused `--field` pointer that would parse with a leading `/` gets no
/// corrected line, so help is its recovery and it has no alternatives. The
/// pointer with its `/` runs.
#[test]
fn a_refused_pointer_recovers_with_help_and_the_pointer_with_its_slash_runs() {
    let scenario = board();
    let pointer = json(&board_in(
        scenario.workdir(),
        &["refs", "/projects/p", "--field", "status", "--json"],
    ));
    assert_eq!(pointer["code"], "board::cli::usage");
    assert_eq!(
        pointer["recovery"],
        json!({"kind": "run", "call": "board refs -h"})
    );
    assert!(pointer.get("alternatives").is_none(), "{pointer}");
    let pointer = board_in(
        scenario.workdir(),
        &["refs", "/projects/p", "--field", "status"],
    );
    assert_eq!(pointer.code, 2);
    assert_eq!(hint_of(&pointer), "run `board refs -h`");
    let corrected = board_in(
        scenario.workdir(),
        &["refs", "/projects/p", "--field", "/status"],
    );
    assert_eq!(corrected.code, 0, "{}", text(&corrected.stderr));
}

#[test]
fn a_refused_value_that_is_not_a_path_keeps_the_help_hint_and_a_valid_one_runs() {
    let scenario = board();
    let refused = board_in(scenario.workdir(), &["ls", "--limit", "0"]);
    assert_eq!(refused.code, 2);
    assert_eq!(hint_of(&refused), "run `board ls -h`");
    assert_eq!(
        board_in(scenario.workdir(), &["ls", "--limit", "1"]).code,
        0
    );
}

#[test]
fn a_query_naming_a_missing_table_hints_the_tables_there_are_and_a_real_one_runs() {
    let scenario = board();
    let refused = board_in(scenario.workdir(), &["query", "SELECT * FROM entires"]);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(
        stderr.starts_with(
            "error: the query cannot run: no such table: entires\n\
             \x20 help:  the tables and views are "
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains(" entries, ") && stderr.contains(" records, "),
        "{stderr}"
    );
    let refused = json(&board_in(
        scenario.workdir(),
        &["query", "SELECT * FROM entires", "--json"],
    ));
    assert_eq!(refused["code"], "board::query::invalid");
    assert!(refused["fields"]["tables"].is_array());
    let admitted = board_in(scenario.workdir(), &["query", "SELECT * FROM entries"]);
    assert_eq!(admitted.code, 0);
}

#[test]
fn a_query_naming_a_missing_column_hints_the_columns_of_its_tables_and_a_real_one_runs() {
    let scenario = board();
    let refused = json(&board_in(
        scenario.workdir(),
        &["query", "SELECT logcal FROM entries", "--json"],
    ));
    assert_eq!(refused["code"], "board::query::invalid");
    assert!(refused["fields"]["columns"]["entries"].is_array());
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.starts_with("the columns are entries: source, path, logical, "),
        "{hint}"
    );
    let unnamed = json(&board_in(
        scenario.workdir(),
        &["query", "SELECT logcal", "--json"],
    ));
    assert_eq!(unnamed["fields"], json!({ "columns": {} }));
    assert_eq!(
        unnamed["recovery"]["text"],
        "run `board query \"SELECT name, sql FROM sqlite_master\"` for every table and its columns"
    );
    let admitted = board_in(
        scenario.workdir(),
        &["query", "SELECT logical FROM entries"],
    );
    assert_eq!(admitted.code, 0);
}

#[test]
fn a_query_with_a_syntax_error_has_a_hint_that_says_to_fix_it_and_a_valid_one_runs() {
    let scenario = board();
    let refused = json(&board_in(
        scenario.workdir(),
        &["query", "SELEC 1", "--json"],
    ));
    assert_eq!(refused["code"], "board::query::invalid");
    let hint = Code::QueryInvalid.hint(&Fields::default());
    assert_eq!(refused["recovery"]["text"], hint);
    assert!(hint.starts_with("fix the statement"), "{hint}");
    assert_eq!(board_in(scenario.workdir(), &["query", "SELECT 1"]).code, 0);
}

#[test]
fn version_prints_the_binary_name_and_the_build_the_timing_log_records() {
    let output = board_in(Path::new("."), &["--version"]);
    assert_eq!(output.code, 0);
    assert_eq!(
        text(&output.stdout),
        format!("{BINARY_NAME} {}\n", crate::timing::VERSION)
    );
    // A build in a git checkout names its commit after a `+`, and the hash of
    // its changes after `.dirty.`; one outside a checkout, such as a mutants
    // copy without `.git`, prints the version alone.
    let hex = |text: &str, len: usize| {
        text.len() == len
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    let build = crate::timing::BUILD.strip_prefix(env!("CARGO_PKG_VERSION"));
    if let Some(build) = build.unwrap().strip_prefix('+') {
        let (commit, changes) = build
            .split_once(".dirty.")
            .map_or((build, None), |(commit, changes)| (commit, Some(changes)));
        assert!(hex(commit, 12), "{build}");
        assert!(changes.is_none_or(|changes| hex(changes, 16)), "{build}");
    } else {
        let git = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.git");
        assert!(
            !Path::new(git).exists(),
            "{git} exists, but the build names no commit"
        );
    }
}

#[test]
fn help_says_what_a_record_is_and_that_put_validates_and_commits() {
    let root = text(&board_in(Path::new("."), &["--help"]).stdout);
    assert!(root.contains("`$type`"), "{root}");
    assert!(root.contains(".board/types/"), "{root}");
    let put = text(&board_in(Path::new("."), &["put", "--help"]).stdout);
    assert!(
        put.contains(".board/types/<namespace>/<kind>/v<n>.schema.json"),
        "{put}"
    );
    assert!(put.contains("commit_on_put"), "{put}");
}

/// Each `board` command line in a code span of the documents that describe
/// what exists. PLAN.md describes commands not yet built, so it is left out.
fn documented() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<_> = ["AGENTS.md", "README.md", "DOCS.md"]
        .into_iter()
        .map(|name| root.join(name))
        .collect();
    for entry in std::fs::read_dir(root.join("docs")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        }
    }
    let mut found = Vec::new();
    for file in files {
        let markdown = std::fs::read_to_string(&file).unwrap();
        for (index, span) in markdown.split('`').enumerate() {
            if index % 2 == 1 && span.starts_with("board ") {
                found.push((file.display().to_string(), span.to_owned()));
            }
        }
    }
    found
}

/// A documented command line with each placeholder filled and each
/// optional `[...]` part left out.
fn filled(line: &str) -> String {
    let mut kept = String::new();
    let mut depth = 0;
    for character in line.chars() {
        match character {
            '[' => depth += 1,
            ']' => depth -= 1,
            '…' => {}
            _ if depth == 0 => kept.push(character),
            _ => {}
        }
    }
    kept.replace("<plugin>.<capability>", "tasks.due")
        .replace("<key>=<value>", "k=v")
        .replace("<path>", "/a")
        .replace("<name>", "due")
        .replace("<type>", "notes/note/v1")
        .replace("<sql>", "x")
        .replace("<id>", "0123456789abcdef")
        .replace("<answer>", "approve")
}

/// `line` with a built-in plugin's command, `board <plugin> <capability>`,
/// read as the `board call <plugin>.<capability>` it runs, which Board's
/// own grammar parses. The capability's flags come from its schema, which
/// the grammar does not hold, so they are left out. `<plugin> -h` reads as
/// help on its first capability. Any other line, an unknown capability's
/// included, is left as it is.
fn called(line: &str) -> String {
    let mut words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    let mut at = 1;
    while let Some(word) = words.get(at) {
        match word.as_str() {
            "-C" => at += 2,
            "--personal" | "--json" | "--checkout" => at += 1,
            _ => break,
        }
    }
    let plugin = words.get(at).and_then(|word| {
        (board_plugins::BUILT_IN.0.iter())
            .map(|plugin| plugin.manifest())
            .find(|manifest| manifest.name.as_str() == word.as_str())
    });
    let (Some(plugin), Some(next)) = (plugin, words.get(at + 1)) else {
        return line.to_owned();
    };
    let capability = (plugin.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .find(|capability| capability == next || next == "-h");
    let Some(capability) = capability else {
        return line.to_owned();
    };
    let target = format!("{}.{capability}", plugin.name);
    let help = (next == "-h").then(|| next.clone());
    words.truncate(at);
    words.extend(["call".to_owned(), target].into_iter().chain(help));
    words.join(" ")
}

#[test]
fn a_built_in_plugins_command_reads_as_board_call_and_an_unknown_capability_does_not() {
    assert_eq!(
        called("board -C ~/b tasks add --title x"),
        "board -C ~/b call tasks.add"
    );
    assert_eq!(called("board tasks nothing"), "board tasks nothing");
    assert!(parses(&called("board tasks add --title x")).is_ok());
    assert!(parses(&called("board tasks nothing")).is_err());
}

#[test]
fn every_command_line_the_docs_show_parses() {
    let shown = documented();
    assert!(shown.len() >= 10, "{shown:?}");
    for (file, line) in shown {
        // A doc may name a command without its arguments.
        let parsed = parses(&called(&filled(&line)));
        assert!(
            matches!(parsed, Ok(()) | Err(ErrorKind::MissingRequiredArgument)),
            "{file}: {line}: {parsed:?}"
        );
    }
}

#[test]
fn a_documented_command_that_does_not_exist_does_not_parse_and_one_that_does_parses() {
    assert_eq!(
        parses(&filled("board watch")),
        Err(ErrorKind::InvalidSubcommand)
    );
    assert_eq!(parses(&filled("board check [path]")), Ok(()));
    assert_eq!(
        filled("board plugin find [--capability <name>] [--meta <key>=<value>]…"),
        "board plugin find  "
    );
}

/// `--wait` reads each unit at its scale.
#[test]
fn wait_reads_milliseconds_seconds_minutes_and_hours() {
    for (given, read) in [
        ("500ms", "500ms"),
        ("30s", "30s"),
        ("2m", "120s"),
        ("1h", "3600s"),
    ] {
        let cli = Cli::try_parse_from(["board", "put", "--batch", "--wait", given]).unwrap();
        assert!(
            format!("{cli:?}").contains(&format!("wait: {read}")),
            "--wait {given}: {cli:?}"
        );
    }
}

/// The commands in backticks in the hint of `output`, without their redirect.
fn hinted(output: &Output) -> Vec<(String, Option<String>)> {
    let hint = hint_of(output);
    let quoted = hint.split('`').skip(1).step_by(2);
    quoted
        .map(|command| match command.split_once(" < ") {
            Some((command, input)) => (command.to_owned(), Some(input.to_owned())),
            None => (command.to_owned(), None),
        })
        .collect()
}

/// Runs a hinted `command`, with `stdin` as its input, in `directory`.
fn run_hinted(directory: &Path, command: &str, stdin: &[u8]) -> Output {
    let words = words(command);
    let words: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
    board_with(directory, None, &words, stdin)
}

/// A board whose puts are not committed, so they need no git identity.
fn uncommitted() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    scenario
}

#[test]
fn put_given_its_input_as_an_argument_hints_stdin_and_the_hinted_puts_write() {
    let scenario = uncommitted();
    let refused = board_in(scenario.workdir(), &["put", "/notes/a.md", "a.md"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert!(
        text(&refused.stderr).starts_with(
            "error: put was given a.md after its path, but reads what it writes from stdin\n"
        ),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(
        hint_of(&refused),
        "pipe a.md to put: run `board put /notes/a.md < a.md`"
    );
    let hints = hinted(&refused);
    assert_eq!(hints.len(), 1);
    let file = run_hinted(scenario.workdir(), &hints[0].0, b"plan");
    assert_eq!(file.code, 0, "{}", text(&file.stderr));
    let got = board_in(scenario.workdir(), &["get", "/notes/a.md"]);
    assert_eq!(text(&got.stdout), "plan");

    let refused = board_in(scenario.workdir(), &["put", "/projects/q", "q.json"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    let hints = hinted(&refused);
    assert_eq!(
        hints[1],
        (
            "board put /projects/q".to_owned(),
            Some("q.json".to_owned())
        )
    );
    let record = run_hinted(
        scenario.workdir(),
        &hints[1].0,
        br#"{"$type": "lr/project/v1"}"#,
    );
    assert_eq!(record.code, 0, "{}", text(&record.stderr));

    let refused = board_in(
        scenario.workdir(),
        &["put", "/notes/b.md", "--file", "b.md"],
    );
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert_eq!(
        hint_of(&refused),
        "pipe b.md to put: run `board put /notes/b.md --file < b.md`"
    );
    let hints = hinted(&refused);
    let file = run_hinted(scenario.workdir(), &hints[0].0, b"b");
    assert_eq!(file.code, 0, "{}", text(&file.stderr));
    let document = json(&board_in(
        scenario.workdir(),
        &["--json", "put", "/notes/b.md", "b.md"],
    ));
    assert_eq!(document["code"], "board::cli::usage");
    assert_eq!(document["fields"]["value"], "b.md");
}

#[test]
fn an_unknown_flag_on_put_keeps_claps_refusal_and_the_flag_it_suggests_runs() {
    let scenario = uncommitted();
    let refused = board_in(scenario.workdir(), &["put", "/notes/a.md", "--fil"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert!(
        text(&refused.stderr).starts_with("error: unexpected argument '--fil' found"),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(hint_of(&refused), "run `board put -h`");
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "/notes/a.md", "--file"],
        b"plan",
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

/// The code, stdout and stderr of `output`, to compare two runs.
fn printed(output: &Output) -> (u8, String, String) {
    (output.code, text(&output.stdout), text(&output.stderr))
}

#[test]
fn a_guessed_first_word_runs_the_command_it_means_and_an_unknown_word_is_refused() {
    let scenario = board();
    let directory = scenario.workdir();
    for (guessed, meant) in [
        (&["cat", "/projects/p"][..], &["get", "/projects/p"][..]),
        (
            &["--json", "show", "/projects/p"],
            &["--json", "get", "/projects/p"],
        ),
        (&["list", "/projects"], &["ls", "/projects"]),
        (&["schema", "list"], &["schemas", "list"]),
    ] {
        let ran = board_in(directory, meant);
        assert_eq!(ran.code, 0, "{meant:?}: {}", text(&ran.stderr));
        assert_eq!(
            printed(&board_in(directory, guessed)),
            printed(&ran),
            "{guessed:?}"
        );
    }
    let refused = board_in(directory, &["--json", "kat", "/projects/p"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
}

#[test]
fn a_path_flag_given_to_a_read_command_is_read_as_its_path_and_one_given_to_a_write_is_refused() {
    let scenario = board();
    let directory = scenario.workdir();
    for (flagged, positional) in [
        (
            &["get", "--path", "/projects/p"][..],
            &["get", "/projects/p"][..],
        ),
        (&["get", "--path=/projects/p"], &["get", "/projects/p"]),
        (&["ls", "--path", "/projects"], &["ls", "/projects"]),
        (&["check", "--path", "/projects"], &["check", "/projects"]),
        (&["log", "--path", "/projects/p"], &["log", "/projects/p"]),
        (&["refs", "--path", "/projects/p"], &["refs", "/projects/p"]),
        (&["uri", "--path", "/projects/p"], &["uri", "/projects/p"]),
        (
            &["mount", "update", "--path", "/projects/zz"],
            &["mount", "update", "/projects/zz"],
        ),
    ] {
        let ran = board_in(directory, positional);
        assert_ne!(ran.code, 2, "{positional:?}: {}", text(&ran.stderr));
        assert_eq!(
            printed(&board_in(directory, flagged)),
            printed(&ran),
            "{flagged:?}"
        );
    }
    let repository = directory.display().to_string();
    for refused in [
        &["--json", "query", "--path", "/projects"][..],
        &["--json", "rm", "--path", "/projects/zz", "--ignore-unmatch"],
        &["--json", "put", "--path", "/projects/q"],
        &["--json", "mount", "add", &repository, "--path", "/team"],
    ] {
        let refused = board_in(directory, refused);
        assert_eq!(
            (refused.code, refused.error.as_deref()),
            (2, Some("board::cli::usage")),
            "{}",
            text(&refused.stderr)
        );
    }
    let removed = board_in(directory, &["rm", "/projects/zz", "--ignore-unmatch"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
}

#[test]
fn a_built_in_flag_spelled_with_underscores_runs_and_one_with_no_such_flag_is_refused() {
    let scenario = board();
    let directory = scenario.workdir();
    for (guessed, meant) in [
        (
            &["--no_input", "ls", "/projects"][..],
            &["--no-input", "ls", "/projects"][..],
        ),
        (
            &["rm", "/projects/zz", "--ignore_unmatch"],
            &["rm", "/projects/zz", "--ignore-unmatch"],
        ),
    ] {
        let ran = board_in(directory, meant);
        assert_eq!(ran.code, 0, "{meant:?}: {}", text(&ran.stderr));
        assert_eq!(
            printed(&board_in(directory, guessed)),
            printed(&ran),
            "{guessed:?}"
        );
    }
    let refused = board_in(directory, &["--json", "ls", "/projects", "--no_such"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
}

#[test]
fn ls_of_several_paths_lists_each_in_turn_and_stops_at_one_it_cannot_list() {
    let scenario = board();
    let run = |arguments: &[&str]| board_in(scenario.workdir(), arguments);
    let both = run(&["ls", "/projects", "/"]);
    assert_eq!(both.code, 0, "{}", text(&both.stderr));
    let (projects, root) = (run(&["ls", "/projects"]), run(&["ls", "/"]));
    assert_eq!(
        text(&both.stdout),
        text(&projects.stdout) + &text(&root.stdout)
    );
    let documents = run(&["--json", "ls", "/projects", "/", "--limit", "1"]);
    assert_eq!(documents.code, 0, "{}", text(&documents.stderr));
    let lines: Vec<Value> = text(&documents.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    for (document, location) in lines.iter().zip(["/projects", "/"]) {
        assert_eq!(document["schema"], "board/ls-report/v2");
        assert_eq!(document["summary"]["location"]["display"], location);
        assert_eq!(document["data"].as_array().map(Vec::len), Some(1));
    }
    let refused = run(&["ls", "/projects", "/missing", "/"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (1, Some("board::path::not_found"))
    );
    assert_eq!(text(&refused.stdout), text(&projects.stdout));
    let refused = run(&["--json", "ls", "/projects", "/missing", "/"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (1, Some("board::path::not_found"))
    );
    let lines: Vec<Value> = text(&refused.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 2, "{}", text(&refused.stdout));
    assert_eq!(lines[0]["schema"], "board/ls-report/v2");
    assert_eq!(lines[0]["summary"]["location"]["display"], "/projects");
    assert_eq!(lines[1]["schema"], "board/failure/v1");
    assert_eq!(lines[1]["code"], "board::path::not_found");
    let flag = run(&["ls", "/projects", "--nope"]);
    assert_eq!(hint_of(&flag), "run `board ls -h`");
}

#[test]
fn put_hints_quote_each_word_and_a_second_stray_word_keeps_claps_refusal() {
    let scenario = uncommitted();
    let refused = board_in(
        scenario.workdir(),
        &["put", "/notes/my plan.txt", "my plan.txt"],
    );
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    let hints = hinted(&refused);
    assert_eq!(
        hints[0],
        (
            "board put '/notes/my plan.txt' --file".to_owned(),
            Some("'my plan.txt'".to_owned())
        )
    );
    let file = run_hinted(scenario.workdir(), &hints[0].0, b"plan");
    assert_eq!(file.code, 0, "{}", text(&file.stderr));

    let refused = board_in(scenario.workdir(), &["put", "/notes/c.md", "c.md", "d.md"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert!(
        text(&refused.stderr).starts_with("error: unexpected argument 'c.md' found"),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(hint_of(&refused), "run `board put -h`");
}

#[test]
fn cat_after_a_directory_named_cat_runs_get_and_bare_cat_is_refused_as_bare_get_is() {
    let scenario = board();
    scenario.write("cat/README.md", Item::File("a directory named cat"));
    let directory = scenario.workdir();
    let ran = board_in(directory, &["-C", "cat", "get", "/projects/p"]);
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    let cat = board_in(directory, &["-C", "cat", "cat", "/projects/p"]);
    assert_eq!(printed(&cat), printed(&ran));
    let bare = board_in(directory, &["get"]);
    assert_eq!(
        (bare.code, bare.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert_eq!(printed(&board_in(directory, &["cat"])), printed(&bare));
}

#[test]
fn put_new_refuses_a_folder_ending_in_two_slashes_and_admits_one() {
    let scenario = uncommitted();
    let record = br#"{"$type": "lr/project/v1"}"#;
    for (folder, said) in [("/projects//", "/projects//"), ("projects//", "projects//")] {
        let refused = board_with(scenario.workdir(), None, &["put", "--new", folder], record);
        assert_eq!(
            (refused.code, refused.error.as_deref()),
            (2, Some("board::cli::usage")),
            "{folder}"
        );
        let reason = format!("path {said:?}, read from /, is refused: it has an empty segment");
        assert!(
            text(&refused.stderr).contains(&reason),
            "{}",
            text(&refused.stderr)
        );
        let once = &folder[..folder.len() - 1];
        let admitted = board_with(scenario.workdir(), None, &["put", "--new", once], record);
        assert_eq!(admitted.code, 0, "{once}: {}", text(&admitted.stderr));
    }
}

#[test]
fn a_put_hint_names_file_before_a_double_dash_and_the_hinted_put_writes() {
    let scenario = uncommitted();
    let refused = board_in(scenario.workdir(), &["put", "/notes/b.txt", "--", "b.txt"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    let hints = hinted(&refused);
    assert_eq!(
        hints[0],
        (
            "board put /notes/b.txt --file --".to_owned(),
            Some("b.txt".to_owned())
        )
    );
    let file = run_hinted(scenario.workdir(), &hints[0].0, b"b");
    assert_eq!(file.code, 0, "{}", text(&file.stderr));
}

#[test]
fn a_stray_word_beside_new_and_a_path_keeps_claps_refusal_and_one_beside_file_is_hinted() {
    let scenario = uncommitted();
    let refused = board_in(scenario.workdir(), &["put", "/notes/a.md", "a.md", "--new"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert_eq!(hint_of(&refused), "run `board put -h`");
    let hinted_line = board_in(
        scenario.workdir(),
        &["put", "/notes/a.md", "a.md", "--file"],
    );
    assert_eq!(
        hint_of(&hinted_line),
        "pipe a.md to put: run `board put /notes/a.md --file < a.md`"
    );
}

#[test]
fn put_and_rm_refuse_a_path_ending_in_a_slash_and_admit_it_without_the_slash() {
    let scenario = uncommitted();
    let refused = board_with(
        scenario.workdir(),
        None,
        &["put", "/newdir/", "--file"],
        b"hello",
    );
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert_eq!(
        text(&refused.stderr),
        "error: put's path /newdir/ ends in /, which names a folder\n\
         \x20 help:  use `--new /newdir/` to add a record in it, or leave out the slash to write a file\n\
         \x20 code:  board::cli::usage\n"
    );
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "/newdir", "--file"],
        b"hello",
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));

    let refused = board_in(scenario.workdir(), &["rm", "/newdir/"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage"))
    );
    assert_eq!(
        text(&refused.stderr),
        "error: rm's path /newdir/ ends in /, which names a folder\n\
         \x20 help:  leave out the slash to remove a file, or run `board rm -r /newdir` to remove a folder\n\
         \x20 code:  board::cli::usage\n"
    );
    let admitted = board_in(scenario.workdir(), &["rm", "/newdir"]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn rm_r_removes_a_folder_named_with_a_trailing_slash_and_rm_alone_refuses_it() {
    for folder in ["/projects/", "projects/"] {
        let scenario = uncommitted();
        let refused = board_in(scenario.workdir(), &["rm", folder]);
        assert_eq!(
            (refused.code, refused.error.as_deref()),
            (2, Some("board::cli::usage")),
            "{folder}"
        );
        let removed = board_in(scenario.workdir(), &["rm", "-r", folder]);
        assert_eq!(removed.code, 0, "{folder}: {}", text(&removed.stderr));
        let gone = board_in(scenario.workdir(), &["get", "/projects/p"]);
        assert_eq!(
            gone.error.as_deref(),
            Some("board::path::not_found"),
            "{folder}"
        );
    }
}

#[test]
fn put_of_a_markdown_path_writes_stdin_as_that_file_and_any_other_path_reads_a_record() {
    let scenario = board();
    scenario.identified();
    let task = "---\n$type: lr/task/v1\ntitle: a\n---\n# A\n";
    let wrote = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a.md"],
        task.as_bytes(),
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    let head = scenario.head().unwrap();
    assert_eq!(
        text(&wrote.stdout),
        format!(
            "wrote /tasks/a.md {}\ncommitted {}\n",
            scenario.blob(task),
            head.id
        )
    );
    assert_eq!(
        text(&board_in(scenario.workdir(), &["get", "/tasks/a.md"]).stdout),
        task
    );
    let record = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/b"],
        task.as_bytes(),
    );
    assert_eq!(
        (record.code, record.error.as_deref()),
        (1, Some("board::json::parse"))
    );
    assert!(!scenario.workdir().join("tasks/b.json").exists());
}

#[test]
fn put_of_a_markdown_path_checks_its_frontmatter_as_put_file_does() {
    let scenario = board();
    scenario.identified();
    let unparsed = "---\n$type: [lr/task/v1\n---\n# A\n";
    let untitled = "---\n$type: lr/task/v1\n---\n# A\n";
    for (bad, code) in [
        (unparsed, "board::frontmatter::parse"),
        (untitled, "board::record::invalid"),
    ] {
        let file = board_with(
            scenario.workdir(),
            None,
            &["put", "/tasks/a.md", "--file"],
            bad.as_bytes(),
        );
        assert_eq!(file.code, 1, "{}", text(&file.stderr));
        let refused = board_with(
            scenario.workdir(),
            None,
            &["put", "/tasks/a.md"],
            bad.as_bytes(),
        );
        assert_eq!(refused.code, 1, "{}", text(&refused.stderr));
        assert_eq!(refused.error.as_deref(), Some(code), "{bad}");
        assert_eq!(refused.error, file.error, "{bad}");
        assert!(!scenario.workdir().join("tasks/a.md").exists());
    }
    let titled = "---\n$type: lr/task/v1\ntitle: a\n---\n# A\n";
    let admitted = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a.md"],
        titled.as_bytes(),
    );
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn put_of_a_markdown_path_expecting_a_blob_another_write_replaced_is_stale() {
    let scenario = board();
    scenario.identified();
    let first = board_with(scenario.workdir(), None, &["put", "/notes/a.md"], b"one\n");
    assert_eq!(first.code, 0, "{}", text(&first.stderr));
    let old = scenario.blob("one\n").to_string();
    let second = board_with(
        scenario.workdir(),
        None,
        &["put", "/notes/a.md", "--expect", &old],
        b"two\n",
    );
    assert_eq!(second.code, 0, "{}", text(&second.stderr));
    let stale = board_with(
        scenario.workdir(),
        None,
        &["put", "/notes/a.md", "--expect", &old],
        b"three\n",
    );
    assert_eq!(
        (stale.code, stale.error.as_deref()),
        (1, Some("board::put::stale"))
    );
    assert_eq!(
        text(&board_in(scenario.workdir(), &["get", "/notes/a.md"]).stdout),
        "two\n"
    );
}

#[test]
fn put_of_a_json_object_at_a_markdown_path_writes_a_record_and_markdown_there_writes_the_file() {
    let scenario = board();
    scenario.identified();
    let record = r#"{"$type": "lr/task/v1", "title": "a"}"#;
    let wrote = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a.md"],
        format!("  \n{record}\n").as_bytes(),
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    assert!(scenario.workdir().join("tasks/a.md.json").exists());
    assert!(!scenario.workdir().join("tasks/a.md").exists());
    let got = board_in(scenario.workdir(), &["get", "/tasks/a.md"]);
    assert_eq!(got.code, 0, "{}", text(&got.stderr));
    let again = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/a.md"],
        &got.stdout,
    );
    assert_eq!(again.code, 0, "{}", text(&again.stderr));
    assert_eq!(
        board_in(scenario.workdir(), &["get", "/tasks/a.md"]).stdout,
        got.stdout
    );
    assert!(!scenario.workdir().join("tasks/a.md").exists());
    let markdown = board_with(
        scenario.workdir(),
        None,
        &["put", "/tasks/b.md"],
        b"{not a record}\n",
    );
    assert_eq!(markdown.code, 0, "{}", text(&markdown.stderr));
    assert_eq!(
        std::fs::read_to_string(scenario.workdir().join("tasks/b.md")).unwrap(),
        "{not a record}\n"
    );
    assert!(!scenario.workdir().join("tasks/b.md.json").exists());
}
