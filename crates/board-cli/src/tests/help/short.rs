//! `-h` of a plugin's command: the usage, the required flags, one example
//! and a line that sends the reader to `--help`, built only for `-h`, while
//! `--help` prints what it printed before.

use std::fmt::Write as _;

use super::super::built_in::built_in;
use super::*;

/// What `board <arguments>` printed on stdout, run with the built-in
/// plugins in an empty directory, after it exited 0.
fn page(arguments: &[&str]) -> String {
    let board = Scenario::new();
    let (output, _) = built_in(board.workdir(), None, arguments);
    assert_eq!(output.code, 0, "{arguments:?}: {}", text(&output.stderr));
    text(&output.stdout)
}

#[test]
fn h_of_plans_ask_tasks_add_and_tasks_available_prints_its_golden_page() {
    let goldens = [
        (
            "plans.ask",
            include_str!("examples/plugins/board-call-plans.ask-h.txt"),
        ),
        (
            "tasks.add",
            include_str!("examples/plugins/board-call-tasks.add-h.txt"),
        ),
        (
            "tasks.available",
            include_str!("examples/board-call-tasks.available-h.txt"),
        ),
    ];
    for (name, golden) in goldens {
        assert_eq!(page(&["call", name, "-h"]), golden, "{name}");
    }
}

#[test]
fn the_help_of_call_and_of_a_plugin_word_says_what_prints_at_a_terminal_a_pipe_and_with_json() {
    let pages = [
        &["call", "-h"][..],
        &["call", "--help"],
        &["call", "tasks.available", "-h"],
        &["call", "tasks.available", "--help"],
        &["call", "plans.ask", "--help"],
    ];
    for arguments in pages {
        let page = page(arguments);
        let said = [
            "At a terminal",
            "text",
            "through a pipe",
            "canonical JSON",
            "with --json",
        ];
        let missing: Vec<&str> = said
            .into_iter()
            .filter(|words| !page.contains(words))
            .collect();
        assert!(
            missing.is_empty(),
            "{arguments:?} lacks {missing:?}:\n{page}"
        );
    }
}

#[test]
fn h_of_a_command_that_takes_stdin_pipes_its_smallest_input_with_printf() {
    let page = page(&["call", "artifacts.import", "-h"]);
    let line = (page.lines()).find(|line| line.trim_start().starts_with("printf '%s' '"));
    let line = line.unwrap_or_else(|| panic!("{page}"));
    assert!(line.ends_with("' | board call artifacts.import"), "{page}");
    assert!(page.contains("Give the input as JSON on stdin."), "{page}");
}

/// A 64-bit FNV-1a hash of `bytes`, which stays the same on every build.
fn fnv(bytes: &[u8]) -> u64 {
    (bytes.iter()).fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The `--help` page of every built-in plugin command hashes as its golden
/// says, so that a change to any of them shows in review.
#[test]
fn long_help_of_every_built_in_plugin_command_is_unchanged() {
    let mut hashes = String::new();
    let mut read = 0;
    for plugin in board_plugins::BUILT_IN.0 {
        let manifest = plugin.manifest();
        for capability in &manifest.capabilities {
            let name = format!("{}.{}", manifest.name.as_str(), capability.name);
            let page = page(&["call", &name, "--help"]);
            let _ = writeln!(hashes, "{name} {:016x}", fnv(page.as_bytes()));
            read += 1;
        }
    }
    assert!(read >= 59, "{read}");
    let golden = include_str!("examples/plugins/long-help-hashes.txt");
    assert_eq!(hashes, golden);
}

#[test]
fn a_call_that_runs_builds_no_short_page_and_h_builds_one() {
    let board = Scenario::new();
    let config = json!({"$type": "board/config/v1", "plugins": ["plans"]});
    board.write(".board/board.json", Item::File(&config.to_string()));
    let built = |arguments: &[&str]| {
        let (output, ran) = built_in(board.workdir(), None, arguments);
        let built = ran.trace.work.get("short.built").copied().unwrap_or(0);
        (output, built)
    };
    let (ran, built_by_call) = built(&["call", "plans.open"]);
    assert_ne!(
        ran.error.as_deref(),
        Some("board::cli::usage"),
        "{}",
        text(&ran.stderr)
    );
    assert_eq!(built_by_call, 0);
    // A flag whose value is the word help or -h asks for no help.
    assert_eq!(built(&["call", "plans.ask", "--question", "help"]).1, 0);
    assert_eq!(built(&["call", "plans.ask", "--question", "-h"]).1, 0);
    assert_eq!(built(&["call", "plans.ask", "--help"]).1, 0);
    assert_eq!(built(&["call", "plans.ask", "-h"]).1, 1);
}

/// A manifest whose capability `due` requires `--before` and whose
/// description holds its own `Examples:` section.
const OWN_EXAMPLES: &str = r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "tasks",
  "version": "0.1.0",
  "description": "Open tasks.",
  "run": ["./run"],
  "capabilities": [{
    "name": "due",
    "description": "Open tasks due before a date.\n\nExamples:\n  due before the first of May\n  due before today\n\nThe tasks come oldest first.",
    "inputSchema": {"type": "object", "required": ["before"], "properties": {
      "before": {"type": "string", "description": "The date the tasks are due before."}
    }},
    "outputSchema": {"type": "object"}
  }]
}"#;

#[test]
fn h_keeps_an_examples_section_of_the_plugins_own_description() {
    let board = Scenario::new();
    board.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["tasks"]}"#),
    );
    let plugins = built_in_plugins(vec![stub_plugin(OWN_EXAMPLES, &[], |_, _, _| {
        Ok(json!({}))
    })]);
    let output = board_with_plugins(board.workdir(), plugins, &["call", "tasks.due", "-h"], b"");
    let page = text(&output.stdout);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert!(
        page.contains("Examples:\n  due before the first of May\n  due before today\n"),
        "{page}"
    );
    assert!(page.contains("The tasks come oldest first."), "{page}");
    assert!(
        page.contains("Example:\n  board call tasks.due --before <before>\n"),
        "{page}"
    );
    assert_eq!(page.matches("Examples:").count(), 1, "{page}");
}

#[test]
fn h_keeps_the_descriptions_examples_when_it_holds_the_help_line_too() {
    let board = Scenario::new();
    board.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "plugins": ["tasks"]}"#),
    );
    let manifest = OWN_EXAMPLES.replace(
        "Open tasks due before a date.\\n\\n",
        "Open tasks due before a date.\\n\\n`board call tasks.due --help` lists every flag.\\n\\n",
    );
    let plugins = built_in_plugins(vec![stub_plugin(&manifest, &[], |_, _, _| Ok(json!({})))]);
    let output = board_with_plugins(board.workdir(), plugins, &["call", "tasks.due", "-h"], b"");
    let page = text(&output.stdout);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert!(
        page.contains("Examples:\n  due before the first of May\n  due before today\n"),
        "{page}"
    );
    assert!(page.contains("The tasks come oldest first."), "{page}");
    assert!(
        page.contains("Example:\n  board call tasks.due --before <before>\n"),
        "{page}"
    );
    assert_eq!(page.matches("Examples:").count(), 1, "{page}");
}
